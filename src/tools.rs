//! The tools of the studios (Vector, Layout, Pixel) and the groups that share one button of the
//! tools column: what each is called, its icon and key, the options it keeps,
//! and the geometry helpers the canvas work uses (hit testing, resizing, snapping, cutting paths,
//! smoothing freehand lines). What the tools do on the canvas is in `interact.rs`.

use crate::app::{DocTab, Persona};
use crate::model::*;
use crate::raster::SelOp;
use eframe::egui::{self, Pos2, Rect, Vec2};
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
    /// Board's cells: chooses them (a drag, several) and types into them (a double click).
    Cell,
    /// Pack: a click makes a package of the chosen kind (or chooses one).
    Pack,
    /// Stitch: a click makes the object under it embroidery (a picture is digitized).
    Stitch,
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
    /// Trace: picks the picture to vectorize, its background colour and the preview's divider.
    Trace,
    /// Graph: makes diagrams and works on their nodes (choose, type, add, move, fold).
    Diagram,
    /// Graph: links two nodes of a diagram (flows, networks, cross links).
    GraphLink,
    /// Chart: makes charts (a click or a drag) and picks a chart's series and values.
    Chart,
    /// Rubs out parts of vector objects along a drag (TraceDraw's eraser), in the Cut group.
    VEraser,
    /// Silueta: concentric outlines inside or outside an object (TraceDraw's and CorelDRAW's
    /// contour), in the Cut group.
    Contour,
    /// Cotas: dimension lines that measure (and follow) what they measure.
    Dimension,
    /// Code: a barcode or 2D code where clicked (or the one clicked chosen).
    Code,
    /// Math: a formula where clicked (or the one clicked chosen).
    Formula,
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
        Tool::Move => i("Selección", "mouse-pointer-2", 'V'),
        // Not a button of its own: the Selection tool's node editing (a double click on a shape).
        Tool::Node => i("Selección · nodos", "spline-pointer", ' '),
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
        // One Text tool (Affinity's and CorelDRAW's): a click and typing make artistic text, a
        // drag makes a text frame for paragraphs.
        Tool::ArtText => i("Texto", "type", 'T'),
        Tool::FrameText => i("Marco de texto", "text-cursor-input", 'T'),
        Tool::Gradient => i("Relleno", "blend", 'G'),
        Tool::Fill => i("Aplicar relleno", "paint-bucket", 'K'),
        Tool::Knife => i("Cuchilla", "knife", 'C'),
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
        Tool::Cell => i("Celdas", "table-cells", 'J'),
        Tool::Pack => i("Envase", "pack-box", 'K'),
        Tool::Stitch => i("Puntadas", "stitch-needle", 'U'),
        Tool::Calligraphic => i("Línea caligráfica", "calligraphy", 'B'),
        Tool::Mesh => i("Relleno de malla", "mesh", ' '),
        Tool::Outline => i("Trazado", "outline-pen", 'Q'),
        Tool::Transparency => i("Transparencia", "transparency", ' '),
        Tool::Shadow => i("Sombra", "shadow", ' '),
        Tool::Extrude => i("Extrusión", "extrude", ' '),
        Tool::Envelope => i("Envoltura", "envelope-warp", ' '),
        Tool::Perspective => i("Perspectiva", "perspective", ' '),
        Tool::PageTool => i("Lienzo", "page-tool", ' '),
        Tool::Heal => i("Pincel corrector", "bandage", 'J'),
        Tool::Solarize => i("Solarizar", "sun", 'O'),
        Tool::Trace => i("Vectorizar imagen", "trace-image", 'Y'),
        Tool::Diagram => i("Diagrama", "graph-diagram", 'D'),
        Tool::GraphLink => i("Enlace", "graph-link", 'L'),
        Tool::Chart => i("Gráfico", "chart-column", 'X'),
        Tool::VEraser => i("Borrador", "eraser-vector", 'E'),
        Tool::Contour => i("Silueta", "contour", ' '),
        Tool::Dimension => i("Cotas", "dimension", ' '),
        Tool::Code => i("Código", "code-tool", 'Q'),
        Tool::Formula => i("Fórmula", "formula", 'F'),
    }
}

/// A button of the tools column: tools that do the same kind of work share it and open from it
/// in a flyout (the tool groups of Illustrator and Affinity).
pub struct Group {
    pub name: &'static str,
    pub tools: &'static [Tool],
}

// 1 — Selection.
// One tool selects and edits, as FreeHand's pointer: a click picks an object (its box, handles
// and centre point), a double click edits its nodes (Tool::Node, which has no button).
const MOVE: Group = Group { name: "Selección", tools: &[Tool::Move] };
// 2 — Artistic text (tables have their own mode, Board; any shape or text can hold a picture).
const ART_TEXT: Group = Group { name: "Texto", tools: &[Tool::ArtText] };
const CELLS: Group = Group { name: "Celdas", tools: &[Tool::Cell] };
const PACK: Group = Group { name: "Envase", tools: &[Tool::Pack] };
const STITCH: Group = Group { name: "Puntadas", tools: &[Tool::Stitch] };
// 3 — Shapes and lines: «Formas y figuras» (FORMS, by collection), drawing, artistic lines and
// connectors.
const DRAW: Group = Group { name: "Dibujo", tools: &[Tool::Pen, Tool::Pencil, Tool::Line] };
// Dimension lines (TraceDraw's and CorelDRAW's dimension tools, in one).
const DIMENSION: Group = Group { name: "Cotas", tools: &[Tool::Dimension] };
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
// 4 — Fill, outline and the eyedropper (each on its own button). Effects (transparency, shadow,
// extrusion, envelope) have no tool: they're set in the options and edited on the chosen object.
const FILLS: Group = Group { name: "Relleno", tools: &[Tool::Gradient, Tool::Fill] };
const OUTLINE: Group = Group { name: "Trazado", tools: &[Tool::Outline] };
const EYEDROPPER: Group = Group { name: "Cuentagotas", tools: &[Tool::Eyedropper] };
// 6 — Pages, and cutting: crop, knife, eraser and silhouette (contour).
const PAGES: Group = Group { name: "Lienzo", tools: &[Tool::PageTool] };
const CUT: Group = Group { name: "Cortar", tools: &[Tool::Crop, Tool::Knife, Tool::VEraser, Tool::Contour] };
// 7 — Pixels.
const MARQUEE: Group = Group { name: "Selección de píxeles", tools: &[Tool::MarqueeRect, Tool::MarqueeEllipse] };
const LASSO: Group = Group { name: "Lazo (mano alzada)", tools: &[Tool::Lasso, Tool::PolyLasso] };
const WAND: Group = Group { name: "Varita mágica", tools: &[Tool::Wand] };
const BRUSH: Group = Group { name: "Pincel", tools: &[Tool::Brush, Tool::PixelPencil, Tool::Eraser] };
const CLONE: Group = Group { name: "Clonar y corregir", tools: &[Tool::Clone, Tool::Heal] };
const RETOUCH: Group = Group { name: "Difuminar", tools: &[Tool::Blur, Tool::Smudge, Tool::Sharpen] };
const TONE: Group = Group { name: "Tono y solarizar", tools: &[Tool::Dodge, Tool::Burn, Tool::Sponge, Tool::Solarize] };
// The gradient and the eyedropper are in «Relleno interactivo», which every studio has.
const FILL_PIXEL: Group = Group { name: "Bote de pintura", tools: &[Tool::Bucket] };
// 8 — View.
const HAND: Group = Group { name: "Mano", tools: &[Tool::Hand] };
const ZOOM: Group = Group { name: "Zoom", tools: &[Tool::Zoom] };
// 9 — Trace.
const TRACE: Group = Group { name: "Vectorizar", tools: &[Tool::Trace] };
// 10 — Graph.
const DIAGRAM: Group = Group { name: "Diagrama", tools: &[Tool::Diagram] };
const LINK: Group = Group { name: "Enlace", tools: &[Tool::GraphLink] };
// 11 — Chart.
const CHART: Group = Group { name: "Gráfico", tools: &[Tool::Chart] };
// 12 — Code and Math.
const CODE: Group = Group { name: "Código", tools: &[Tool::Code] };
const FORMULA: Group = Group { name: "Fórmula", tools: &[Tool::Formula] };

/// A collection of «Formas y figuras», the way Pixelmator Pro groups its shapes and symbols,
/// with Affinity's range of shapes.
pub struct Collection {
    pub name: &'static str,
    pub tools: &'static [Tool],
}

use ShapeKind as K;
pub const COLLECTIONS: &[Collection] = &[
    Collection {
        name: "Básicas",
        tools: &[
            Tool::Rect,
            Tool::Rect3,
            Tool::Ellipse,
            Tool::Ellipse3,
            Tool::Shape(K::Triangle),
            Tool::Shape(K::RightTriangle),
            Tool::Shape(K::Diamond),
            Tool::Shape(K::Parallelogram),
            Tool::Shape(K::Trapezoid),
            Tool::Shape(K::Tear),
            Tool::Shape(K::Leaf),
            Tool::Shape(K::Cross),
            Tool::Shape(K::XMark),
            Tool::Shape(K::Frame),
            Tool::Shape(K::Corner),
            Tool::Shape(K::RoundCorner),
        ],
    },
    Collection {
        name: "Polígonos y estrellas",
        tools: &[Tool::Polygon, Tool::Star, Tool::Shape(K::DoubleStar), Tool::Shape(K::SquareStar), Tool::Shape(K::Burst), Tool::Shape(K::Seal), Tool::Shape(K::Sun), Tool::Shape(K::Flower), Tool::Shape(K::Cog), Tool::Shape(K::Gem), Tool::Shape(K::Spiral)],
    },
    Collection {
        name: "Arcos y círculos",
        tools: &[Tool::Shape(K::Semicircle), Tool::Shape(K::QuarterCircle), Tool::Shape(K::Segment), Tool::Shape(K::Pie), Tool::Shape(K::Arc), Tool::Shape(K::Donut), Tool::Shape(K::Crescent)],
    },
    Collection {
        name: "Flechas",
        tools: &[Tool::Shape(K::Arrow), Tool::Shape(K::DoubleArrow), Tool::Shape(K::Chevron), Tool::Shape(K::HomePlate), Tool::Shape(K::QuadArrow), Tool::Shape(K::CurvedArrow), Tool::Shape(K::UTurnArrow), Tool::Shape(K::CircularArrow)],
    },
    Collection { name: "Bocadillos", tools: &[Tool::Shape(K::Callout), Tool::Shape(K::CalloutRound), Tool::Shape(K::CalloutEllipse), Tool::Shape(K::CalloutCloud), Tool::Shape(K::Cloud)] },
    Collection {
        name: "Símbolos",
        tools: &[Tool::Shape(K::Heart), Tool::Shape(K::Lightning), Tool::Shape(K::Smiley), Tool::Shape(K::Check), Tool::Shape(K::Bookmark), Tool::Shape(K::Tag), Tool::Shape(K::Shield), Tool::Shape(K::Flag), Tool::Shape(K::Pin), Tool::Shape(K::House), Tool::Shape(K::Ribbon), Tool::Shape(K::Cat)],
    },
    Collection { name: "Volumen", tools: &[Tool::Shape(K::Cube), Tool::Shape(K::Cylinder)] },
    Collection { name: "Diagramas de flujo", tools: FLOW },
];

/// The «Formas y figuras» button: every shape of every collection, in order.
pub static FORMS: std::sync::LazyLock<Group> = std::sync::LazyLock::new(|| Group { name: "Formas y figuras", tools: Box::leak(COLLECTIONS.iter().flat_map(|c| c.tools.iter().copied()).collect::<Vec<_>>().into_boxed_slice()) });

/// The collections a button's list shows (only «Formas y figuras» has them).
pub fn collections_of(g: &Group) -> Option<&'static [Collection]> {
    (g.name == FORMS.name).then_some(COLLECTIONS)
}

/// A tool that draws a shape (the «Formas y figuras» tools).
pub fn is_form_tool(t: Tool) -> bool {
    matches!(t, Tool::Rect | Tool::Rect3 | Tool::Ellipse | Tool::Ellipse3 | Tool::Polygon | Tool::Star | Tool::Shape(_))
}

/// The collection a shape tool belongs to.
pub fn collection_of(t: Tool) -> Option<usize> {
    COLLECTIONS.iter().position(|c| c.tools.contains(&t))
}

/// The tool buttons each studio shows, section by section (None separates sections). Draw, Form
/// and Pixel share the same tools in the same places (selection; text and frames; shapes
/// and lines; fill and outline; effects; page and cutting; view); Pixel adds its own (pixel
/// selections, brushes, cloning, retouching, tone and the paint bucket) before the view tools.
pub fn groups_for(p: Persona) -> Vec<Option<&'static Group>> {
    let common = |_frames_first: bool| -> Vec<Option<&'static Group>> {
        vec![
            Some(&MOVE),
            None,
            Some(&ART_TEXT),
            None,
            Some(&*FORMS),
            Some(&DRAW),
            Some(&DIMENSION),
            None,
            Some(&FILLS),
            Some(&OUTLINE),
            Some(&EYEDROPPER),
            None,
            Some(&PAGES),
            Some(&CUT),
        ]
    };
    let view = [None, Some(&HAND), Some(&ZOOM)];
    match p {
        Persona::Vector => common(false).into_iter().chain(view).collect(),
        Persona::Layout => common(true).into_iter().chain(view).collect(),
        Persona::Pixel => common(false).into_iter().chain([None, Some(&MARQUEE), Some(&LASSO), Some(&WAND), Some(&BRUSH), Some(&CLONE), Some(&RETOUCH), Some(&TONE), Some(&FILL_PIXEL)]).chain(view).collect(),
        Persona::Trace => vec![Some(&MOVE), None, Some(&TRACE), None, Some(&HAND), Some(&ZOOM)],
        // Graph: the selection (whole diagrams, as in Draw), the diagram and link tools, text for
        // notes beside them, and the view.
        Persona::Graph => vec![Some(&MOVE), None, Some(&DIAGRAM), Some(&LINK), None, Some(&ART_TEXT), None, Some(&HAND), Some(&ZOOM)],
        // Chart: the selection, the chart tool, text for notes beside them, the view.
        Persona::Chart => vec![Some(&MOVE), None, Some(&CHART), None, Some(&ART_TEXT), None, Some(&HAND), Some(&ZOOM)],
        // Tabla: the selection (whole tables), the cells, text for notes beside them, the view.
        Persona::Table => vec![Some(&MOVE), None, Some(&CELLS), None, Some(&ART_TEXT), None, Some(&HAND), Some(&ZOOM)],
        // Pack: the selection, the package tool, and what designs its faces (text, pictures,
        // shapes), the view.
        Persona::Pack => vec![Some(&MOVE), None, Some(&PACK), None, Some(&ART_TEXT), Some(&*FORMS), None, Some(&HAND), Some(&ZOOM)],
        // Stitch: the selection, the stitch tool, and what draws what's embroidered (text in any
        // font, shapes, the pen and pencil), the view.
        Persona::Stitch => vec![Some(&MOVE), None, Some(&STITCH), None, Some(&ART_TEXT), Some(&*FORMS), Some(&DRAW), None, Some(&HAND), Some(&ZOOM)],
        // Code: the selection, the code tool (codes of every kind, with a preview), text for
        // notes beside them, the view.
        Persona::Code => vec![Some(&MOVE), None, Some(&CODE), None, Some(&ART_TEXT), None, Some(&HAND), Some(&ZOOM)],
        // Math: the selection, the formula tool, text, the view.
        Persona::Math => vec![Some(&MOVE), None, Some(&FORMULA), None, Some(&ART_TEXT), None, Some(&HAND), Some(&ZOOM)],
        Persona::Ai => vec![Some(&MOVE), None, Some(&ART_TEXT), None, Some(&HAND), Some(&ZOOM)],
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
        Tool::Move => "Clic: elige el objeto (su caja, tiradores y punto central); arrastra para moverlo. Junto a una esquina aparece el giro y junto al tirador del centro de un lado, la inclinación. Doble clic: edita sus nodos (o su texto). Mayús añade a la selección, ⌥ duplica al arrastrar. Un degradado muestra sus extremos, colores y puntos medios sobre el objeto: arrástralos, o haz clic en un color para cambiarlo. Una línea muestra sus puntos de grosor: arrástralos a lo largo o hacia fuera; el «+» junto a la línea añade uno y doble clic lo quita.",
        Tool::Node => "Edición de nodos de la Selección. Arrastra nodos y manejadores; ⇧ clic o un recuadro eligen varios; doble clic en un nodo cambia su tipo (cúspide → simétrico → suavizado). Las flechas muestran la dirección, el círculo el nodo inicial y el triángulo el final. Esc o un clic fuera vuelven a la selección. ⌫ borra los nodos.",
        Tool::Hand => "Arrastra para desplazar la vista. Con cualquier herramienta, mantén la barra espaciadora.",
        Tool::Zoom => "Clic para acercar, ⌥ clic para alejar, arrastra un rectángulo para encuadrar.",
        Tool::Eyedropper => "Clic para tomar un color del documento (⌥ para el trazo o el color secundario).",
        Tool::Pen => "Clic: nodo de esquina. Clic y arrastrar: nodo suave. Clic en el primer nodo cierra la curva; ↩ o esc terminan.",
        Tool::Pencil => "Arrastra para dibujar a mano alzada; la curva se suaviza al soltar.",
        Tool::VBrush => "Arrastra para pintar un trazo vectorial con el grosor de la barra contextual.",
        Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Star | Tool::Line | Tool::Shape(_) => "Arrastra para dibujar. Mayús mantiene las proporciones, ⌥ dibuja desde el centro. Mantén pulsado el botón «Formas y figuras» para elegir otra.",
        Tool::ArtText => "Haz clic y escribe para crear texto artístico (crece con lo que escribes; tamaño, fuente y efectos de objeto). Arrastra para trazar un marco de texto donde escribir o pegar párrafos, con columnas, sangrías, capitulares y todas las opciones de párrafo (mientras escribes, su regla de tabulaciones aparece encima). Clic en el borde de una forma o una línea: el texto sigue ese trazado. Clic en un texto existente: lo editas.",
        Tool::FrameText => "Arrastra para crear un marco de texto, o haz clic en un texto para editarlo.",
        Tool::Gradient => "Arrastra sobre un objeto (o una capa de píxeles) para aplicar un degradado; ⌥ lo hace radial. En el objeto elegido: arrastra sus extremos para girarlo o estirarlo, sus colores para moverlos y su línea para moverlo entero; doble clic en la línea añade un color.",
        Tool::Fill => "Clic en un objeto para darle el color de relleno actual.",
        Tool::Knife => "Arrastra una línea a través de los objetos (los elegidos, o los que cruce) para partirlos en dos: las formas en dos formas, las imágenes y los textos en dos marcos. Un clic sobre una curva la corta en ese punto.",
        Tool::RectFrame | Tool::EllipseFrame => "Arrastra para crear un marco de imagen; Archivo › Colocar… lo llena.",
        Tool::MarqueeRect | Tool::MarqueeEllipse => "Arrastra para seleccionar. Mayús añade, ⌥ resta, Mayús+⌥ interseca. Clic fuera deselecciona.",
        Tool::Lasso => "Arrastra alrededor de una zona para seleccionarla.",
        Tool::PolyLasso => "Clic para cada vértice; doble clic o ↩ cierran la selección.",
        Tool::Wand => "Clic para seleccionar los píxeles de color parecido (tolerancia en la barra contextual).",
        Tool::Crop => "Arrastra el área de los objetos y las imágenes que quieres conservar (los elegidos, o los que estén debajo); ↩ o «Aplicar» los recortan en un marco, esc cancela. En Pixel recorta el Lienzo.",
        Tool::Brush | Tool::PixelPencil => "Pinta sobre la capa de píxeles con el color principal. [ y ] cambian el tamaño.",
        Tool::Eraser => "Borra píxeles de la capa activa.",
        Tool::Bucket => "Clic para rellenar los píxeles de color parecido con el color principal.",
        Tool::Clone => "⌥ clic define el origen; después pinta para clonar desde él.",
        Tool::Blur | Tool::Sharpen | Tool::Smudge => "Pinta sobre los píxeles para desenfocar, enfocar o arrastrar el color.",
        Tool::Dodge | Tool::Burn | Tool::Sponge => "Pinta para aclarar, oscurecer o quitar saturación.",
        Tool::Rect3 | Tool::Ellipse3 => "Arrastra la base (en cualquier ángulo), suelta y mueve el puntero para dar la altura; haz clic para terminar.",
        Tool::Pack => "Haz clic en el Lienzo para crear el envase elegido (queda elegido con la herramienta Selección); haz clic en uno para elegirlo.",
        Tool::Stitch => "Haz clic en cualquier objeto (una forma, un texto, un logotipo agrupado) para bordarlo; en una imagen, para digitalizarla.",
        Tool::Cell => "Clic: elige una celda. Arrastrar o ⇧clic: elige varias. Doble clic: escribe en ella (Retorno: la de abajo; Tab: la siguiente; Esc: termina).",
        Tool::Calligraphic => "Arrastra para trazar una línea caligráfica: el grosor cambia con la dirección, como una plumilla.",
        Tool::Mesh => "Haz clic en un objeto para darle un relleno de malla; luego elige un nodo y su color en la paleta.",
        Tool::Outline => "Clic en un objeto para darle el trazado de la paleta. Con grosor variable, sus puntos aparecen en la línea elegida: arrástralos a lo largo o hacia fuera; ⌥ clic en la línea añade uno y doble clic lo quita.",
        Tool::Transparency => "Arrastra sobre un objeto para que se desvanezca en esa dirección; ⌥ lo hace radial. La paleta da transparencia uniforme.",
        Tool::Shadow => "Arrastra desde un objeto para darle una sombra en esa dirección y a esa distancia.",
        Tool::Extrude => "Arrastra desde un objeto para extruirlo en profundidad, en esa dirección.",
        Tool::Envelope => "Elige un objeto y arrastra sus ocho tiradores para curvarlo; la paleta tiene envolturas listas.",
        Tool::Perspective => "Elige un objeto y arrastra sus esquinas para ponerlo en perspectiva.",
        Tool::PageTool => "Haz clic en una página para elegirla y arrastra sus bordes para cambiar su tamaño. La paleta añade, borra, gira y ordena páginas.",
        Tool::Heal => "Pinta sobre manchas y defectos: los cubre con lo que los rodea.",
        Tool::Solarize => "Pinta para solarizar: invierte los tonos claros donde pasa el pincel.",
        Tool::Trace => "Haz clic en una imagen para vectorizarla. La vista previa cambia al momento con cada opción; arrastra la línea divisoria para comparar el original con el trazado. «Vectorizar» deja las curvas en el documento, listas para editar.",
        Tool::Diagram => "Clic en el Lienzo: un diagrama nuevo del tipo elegido. Clic en un nodo lo elige; doble clic (o espacio) escribe en él. Tab añade un hijo, ↩ un hermano, ⌫ lo borra y las flechas recorren el diagrama. Arrastra un nodo para llevarlo donde quieras: sus líneas lo siguen y se alinea con los demás nodos (⌘ sin ajuste, ⇧ en línea recta); suéltalo sobre otro para colgarlo de él, o arrástralo con ⌥ para cambiar su orden. Desde los puntos junto a un nodo sale una línea nueva: a otro nodo, o a un nodo nuevo donde la sueltes.",
        Tool::GraphLink => "Arrastra de un nodo a otro para unirlos con una línea (flujos, redes y enlaces entre ramas). Clic en una línea la elige; ⌫ la borra y doble clic escribe su etiqueta.",
        Tool::Chart => "Clic en el Lienzo: un gráfico nuevo del tipo elegido; arrastra para darle el tamaño. Clic en una columna, un sector o un punto elige su serie para cambiar su color, su forma o su tendencia. Doble clic en un gráfico abre «Datos del gráfico»: escribe o pega los números de una hoja de cálculo.",
        Tool::VEraser => "Arrastra sobre los objetos para borrar las partes por las que pasas (un clic borra un punto). Grosor y punta redonda o cuadrada en las opciones. Doble clic en un objeto lo borra entero.",
        Tool::Contour => "Arrastra desde un objeto hacia fuera para una silueta exterior, o hacia su centro para una interior. Pasos, distancia, esquinas y colores en las opciones.",
        Tool::Dimension => "Clic en dos puntos y donde va la línea para medir la distancia (paralela, horizontal o vertical, según el tipo elegido); los puntos se ajustan a los objetos y la cota los sigue. Angular: clic en el vértice, en cada lado y donde va el arco. Segmento: clic en un segmento.",
        Tool::Code => "Clic en el Lienzo: el código elegido, con los datos y el aspecto de las opciones (su vista previa está en ellas). Clic en un código lo elige para cambiarlo.",
        Tool::Formula => "Clic en el Lienzo: la fórmula escrita en las opciones (su vista previa está en ellas). Clic en una fórmula la elige para cambiarla."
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
    /// A shape of the person's libraries chosen for «Formas y figuras» (library, shape).
    pub user: Option<(u16, u16)>,
    /// New charts: their kind.
    pub chart: crate::chart::ChartKind,
    /// New rectangles: how their corners are cut.
    pub corner: CornerKind,
    /// Which corners the corner type goes to (top left, top right, bottom right, bottom left).
    pub corners: [bool; 4],
    /// New polygons and stars: how round their corners are (0..0.5).
    pub poly_round: f64,
    /// The triangle's and the gear's other settings (by `ShapeKind::idx`; see Geom::Preset).
    pub figure: [[f64; 4]; ShapeKind::COUNT],
}

impl Default for ShapeOpts {
    fn default() -> Self {
        ShapeOpts { radius: 0.0, sides: 6, star_points: 5, inner: 0.5, vbrush_width: 6.0, preset: ShapeKind::ALL.map(|k| k.default_param()), user: None, chart: crate::chart::ChartKind::Column, corner: CornerKind::Rounded, corners: [true; 4], poly_round: 0.0, figure: [[0.0; 4]; ShapeKind::COUNT] }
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
    MoveSel { page: usize, start: Point, orig: Vec<(u64, Node)>, bounds: kurbo::Rect, moved: bool, was_dirty: bool },
    /// A handle of the selection's box: `bounds` in the box's own units, `frame` puts them on
    /// the page (one object's box turns and slants with it).
    Scale { page: usize, handle: usize, frame: Affine, bounds: kurbo::Rect, orig: Vec<(u64, Node)> },
    Rotate { page: usize, center: Point, start_angle: f64, orig: Vec<(u64, Node)> },
    Create { page: usize, tool: Tool, start: Point, node: Option<u64> },
    PenDrag { node: u64 },
    Free { page: usize, tool: Tool, pts: Vec<Point> },
    NodeEdit { node: u64, sub: usize, idx: usize, part: NodePart, start: Point, orig: Node },
    Paint { layer: u64 },
    SelShape { page: usize, tool: Tool, start: Point, pts: Vec<Point>, op: SelOp },
    CropDrag { page: usize, start: Point },
    GradientDrag { page: usize, start: Point, cur: Point },
    /// An end or a stop of the chosen object's gradient (the interactive fill).
    GradHandle { page: usize, part: crate::gradedit::GradPart, id: u64, extra: Option<usize> },
    TextSelect { node: u64 },
    ZoomRect { start: Pos2, cur: Pos2 },
    /// A 3-point rectangle or ellipse: the base p0-p1, then the height `h` (phase 2, no button).
    ThreePt { page: usize, tool: Tool, p0: Point, p1: Point, h: f64, phase2: bool },
    /// Transparency, shadow and extrusion: a vector dragged from the object.
    Vector { page: usize, tool: Tool, node: u64, start: Point, cur: Point, orig: Node },
    /// An envelope (kind 0) or perspective (kind 1) handle.
    FxHandle { node: u64, kind: u8, idx: usize, orig: Node },
    /// A bracket of a path text, dragged along its path (`end`: the end bracket).
    PathBracket { node: u64, end: bool },
    /// A handle of a pattern-like fill on the canvas (src/fillgizmo.rs).
    FillGizmo { node: u64, extra: Option<usize>, part: crate::fillgizmo::FillPart, page: usize, start: Point, corner: Point, reach: f64, orig: Paint },
    /// Graph: a diagram's node dragged (onto another, among its siblings, or anywhere in a
    /// network); `moved` once it has gone far enough to be a drag.
    /// A diagram's node dragged: `free`, where it's put (`base`: its offset, a network's node its
    /// centre, when the drag began); otherwise (⌥) among its siblings.
    GraphNode { diagram: u64, node: u32, page: usize, start: Point, cur: Point, moved: bool, base: [f64; 2], free: bool },
    /// Graph: a link being drawn from a node.
    GraphLink { diagram: u64, from: u32, page: usize, cur: Point, side: u8 },
    /// A diagram's node resized by a corner handle, or turned by its rotation handle.
    GraphNodeSize { diagram: u64, node: u32 },
    GraphNodeTurn { diagram: u64, node: u32 },
    /// The knife's line being drawn across objects (Draw and Form).
    KnifeLine { page: usize, start: Point, cur: Point },
    /// The knife drawn freehand, and the eraser's trail (page units).
    KnifeFree { page: usize, pts: Vec<Point> },
    Erase { page: usize, pts: Vec<Point> },
    /// A chart's title, subtitle, legend or axis title dragged where it goes (`base`: how far
    /// it was moved when the drag began, chart units).
    ChartPart { chart: u64, part: crate::chart::Part, page: usize, start: Point, base: [f64; 2], moved: bool },
    /// A handle of an advanced repeat on the canvas (src/repeat.rs): `b` is the object's box.
    Repeat { node: u64, part: crate::repeat::RepeatPart, page: usize, b: kurbo::Rect, orig: crate::model::Repeat },
    /// A page edge or corner (0..8, as the selection handles).
    PageResize { page: usize, handle: usize, start: Point, w0: f64, h0: f64 },
    /// A guide being moved with the Move tool (on every page when `all`): `pos` is where it is
    /// now; dropped on a ruler it goes away.
    Guide { page: usize, vertical: bool, pos: f64, all: bool },
    /// A width point of a variable-width line dragged on the canvas (the Outline tool).
    Width { node: u64, idx: usize },
    /// The handle of a line's whole width (any kind of stroke): where it sits on the line, the
    /// line's normal there, the share of the width the line has there and how its units are
    /// scaled on the page.
    StrokeWidth { node: u64, page: usize, center: Point, normal: kurbo::Vec2, local: f64, scale: f64 },
    /// A calligraphic stroke's nib on the Lienzo: its angle (part 0) or how flat it is (1).
    Nib { node: u64, part: u8, center: eframe::egui::Pos2, major: f32 },
    /// Tabla: choosing cells by dragging over them.
    CellRange { table: u64, page: usize },
    /// Board: over a chosen table's column (row) tabs, from the one pressed.
    TableTabs { table: u64, page: usize, cols: bool, from: usize },
    /// Board: a line between columns (rows) dragged: the sizes it started from.
    TableLine { table: u64, page: usize, cols: bool, index: usize, start: f64, sizes: Vec<f64> },
    /// Board: a cell's picture or graphic moved inside it (⌥).
    CellObject { table: u64, page: usize, row: usize, col: usize, start: Point, from: (f64, f64) },
    /// The selection's centre point being moved.
    Pivot { page: usize },
    /// A box drawn with the Node tool: the nodes inside it are chosen (added to those chosen
    /// with ⇧).
    NodeMarquee { page: usize, start: Point, cur: Point, add: bool },
    /// One of a live shape's own handles (a rectangle's corner, a star's points).
    ShapeHandle { node: u64, handle: ShapeHandle, start: Point, orig: Node },
    /// The selection being slanted from the middle handle of a side (1 top, 3 right, 5 bottom,
    /// 7 left), the opposite side (or the centre point, with ⌥) staying put.
    Skew { page: usize, handle: usize, frame: Affine, bounds: kurbo::Rect, start: Point, orig: Vec<(u64, Node)> },
}

/// What the pointer is over around the selection's box, Affinity's way: a handle scales; just
/// outside a corner the box turns (its rotation handle shows there); just outside the middle
/// handle of a side it slants (its skew handle shows).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandleZone {
    Scale(usize),
    Rotate(usize),
    Skew(usize),
}

/// Where the rotation and skew handles show beside a corner or a side's middle (screen points
/// out from the box).
pub const ZONE_OUT: f32 = 16.0;

/// The corners of a box `b` (in its own units) once `a` puts it on the screen: top left, top
/// right, bottom right, bottom left in the box's own sense (turned or slanted with its object).
pub fn box_corners(a: Affine, b: kurbo::Rect) -> [Pos2; 4] {
    let q = |x: f64, y: f64| {
        let p = a * Point::new(x, y);
        Pos2::new(p.x as f32, p.y as f32)
    };
    [q(b.x0, b.y0), q(b.x1, b.y0), q(b.x1, b.y1), q(b.x0, b.y1)]
}

/// The handles of a box given by its corners: nw, n, ne, e, se, s, sw, w.
pub fn quad_handles(c: &[Pos2; 4]) -> [Pos2; 8] {
    let mid = |a: Pos2, b: Pos2| Pos2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    [c[0], mid(c[0], c[1]), c[1], mid(c[1], c[2]), c[2], mid(c[2], c[3]), c[3], mid(c[3], c[0])]
}

/// The middle of a box given by its corners.
pub fn quad_center(c: &[Pos2; 4]) -> Pos2 {
    Pos2::new((c[0].x + c[1].x + c[2].x + c[3].x) / 4.0, (c[0].y + c[1].y + c[2].y + c[3].y) / 4.0)
}

/// Whether `p` is inside the box given by its corners (turned, slanted or flipped).
pub fn in_quad(c: &[Pos2; 4], p: Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross.abs() < 1e-4 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

/// The zone of the selection box (its corners on screen) under `pos`.
pub fn handle_zone(c: &[Pos2; 4], pos: Pos2) -> Option<HandleZone> {
    let hs = quad_handles(c);
    if let Some(i) = (0..8).find(|i| hs[*i].distance(pos) <= 7.0) {
        return Some(HandleZone::Scale(i));
    }
    if in_quad(c, pos) {
        return None;
    }
    if let Some(i) = [0usize, 2, 4, 6].into_iter().find(|i| (hs[*i].distance(pos) - 7.0) > 0.0 && hs[*i].distance(pos) <= 26.0) {
        return Some(HandleZone::Rotate(i));
    }
    [1usize, 3, 5, 7].into_iter().find(|i| hs[*i].distance(pos) > 7.0 && hs[*i].distance(pos) <= 22.0).map(HandleZone::Skew)
}

/// The resize pointer for a handle pointing `dir` away from the box's middle.
pub fn resize_cursor(dir: Vec2) -> egui::CursorIcon {
    let a = dir.y.atan2(dir.x).to_degrees().rem_euclid(180.0);
    match a {
        a if !(22.5..157.5).contains(&a) => egui::CursorIcon::ResizeHorizontal,
        a if a < 67.5 => egui::CursorIcon::ResizeNwSe,
        a if a < 112.5 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeNeSw,
    }
}

/// The slant that takes the selection box `b` from `start` to `p` by the middle handle `handle`
/// of a side: the opposite side stays (or `fixed`, the centre point, with ⌥); ⇧ keeps it to
/// steps of 15°. Returns it and its angle in degrees.
pub fn skew_affine(b: kurbo::Rect, handle: usize, start: Point, p: Point, fixed: Option<Point>, steps: bool) -> (Affine, f64) {
    let d = p - start;
    let horizontal = matches!(handle, 1 | 5);
    let (moving, opposite) = match handle {
        1 => (b.y0, b.y1),
        5 => (b.y1, b.y0),
        3 => (b.x1, b.x0),
        _ => (b.x0, b.x1),
    };
    let still = fixed.map(|f| if horizontal { f.y } else { f.x }).unwrap_or(opposite);
    let span = moving - still;
    if span.abs() < 1e-6 {
        return (Affine::IDENTITY, 0.0);
    }
    let mut k = if horizontal { d.x } else { d.y } / span;
    if steps {
        let step = 15f64.to_radians();
        k = ((k.atan() / step).round() * step).tan();
    }
    let m = if horizontal { Affine::new([1.0, 0.0, k, 1.0, -k * still, 0.0]) } else { Affine::new([1.0, k, 0.0, 1.0, 0.0, -k * still]) };
    (m, k.atan().to_degrees())
}

/// A handle of a live shape's own settings, Affinity's way: a rectangle's corner (its radius),
/// a star's inner point (how sharp its points are and how far they turn), the rounding of a
/// polygon's corners, its outer point (its size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeHandle {
    Corner(usize),
    Inner,
    Round,
    Outer,
    /// A triangle's apex.
    Apex,
    /// A gear's pitch (0), clearance (1) and root (2) circles.
    Gear(u8),
}

/// The handles of a live shape (its own units), `min_off` the least they sit from a corner.
pub fn shape_handles(s: &ShapeData, min_off: f64) -> Vec<(ShapeHandle, Point)> {
    match &s.geom {
        Geom::Rect { w, h, .. } => {
            let radii = s.geom.rect_radii().unwrap_or([0.0; 4]);
            let (w, h) = (*w, *h);
            let corners = [(0.0, 0.0, 1.0, 1.0), (w, 0.0, -1.0, 1.0), (w, h, -1.0, -1.0), (0.0, h, 1.0, -1.0)];
            corners
                .iter()
                .enumerate()
                .map(|(i, (cx, cy, dx, dy))| {
                    let off = radii[i].max(min_off);
                    (ShapeHandle::Corner(i), Point::new(cx + dx * off, cy + dy * off))
                })
                .collect()
        }
        Geom::Polygon { star, round, .. } => {
            let pts = s.geom.polygon_points();
            if pts.len() < 2 {
                return vec![];
            }
            let mut v = vec![(ShapeHandle::Outer, pts[0])];
            if *star {
                v.push((ShapeHandle::Inner, pts[1]));
            }
            let t = round.clamp(0.0, 0.5).max(0.14);
            v.push((ShapeHandle::Round, pts[0] + (pts[1] - pts[0]) * t));
            v
        }
        Geom::Preset { kind: ShapeKind::Triangle, w, h, a, x } => {
            let kind = x[0].round().clamp(0.0, 2.0) as u8;
            let [p0, _, p2] = crate::figures::triangle_points(*w, *h, *a / 100.0, kind);
            let e = p0 - p2;
            let along = (x[1].max(min_off)).min(e.hypot() * 0.45) / e.hypot().max(1e-9);
            let mut v = vec![(ShapeHandle::Round, p2 + e * along)];
            if kind == 0 {
                v.push((ShapeHandle::Apex, p0));
            }
            v
        }
        Geom::Preset { kind: ShapeKind::Cog, w, h, x, .. } => {
            let p = crate::figures::gear_params(x);
            let c = Point::new(*w / 2.0, *h / 2.0);
            (0..3).map(|i| (ShapeHandle::Gear(i as u8), Point::new(c.x, c.y - *h / 2.0 * p[i] / 100.0))).collect()
        }
        _ => vec![],
    }
}

/// Whether a shape is edited by its own handles (and its options) rather than by nodes.
pub fn has_shape_handles(g: &Geom) -> bool {
    matches!(g, Geom::Rect { .. } | Geom::Polygon { .. } | Geom::Preset { kind: ShapeKind::Triangle | ShapeKind::Cog, .. })
}

/// What dragging `handle` from `start` to `p` (the shape's own units) does to `geom`;
/// `corners` are the rectangle's corners that change (all of them with none).
pub fn drag_shape_handle(geom: &mut Geom, handle: ShapeHandle, start: Point, p: Point, corners: &[usize], xf: &mut Xf) {
    let radii = geom.rect_radii();
    match (handle, geom) {
        (ShapeHandle::Corner(i), Geom::Rect { w, h, r, rc, .. }) => {
            let dirs = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
            let (dx, dy) = dirs[i % 4];
            let most = (w.abs() / 2.0).min(h.abs() / 2.0);
            let now = radii.unwrap_or([0.0; 4]);
            let d = ((p.x - start.x) * dx + (p.y - start.y) * dy) / 2.0;
            let v = (now[i % 4] + d).clamp(0.0, most);
            if corners.is_empty() || corners.len() >= 4 {
                *r = v;
                *rc = None;
            } else {
                let mut each = now;
                for c in corners {
                    each[*c % 4] = v;
                }
                *rc = Some(each);
            }
        }
        (ShapeHandle::Inner, Geom::Polygon { w, h, sides, inner, twist, .. }) => {
            let (rx, ry) = ((*w / 2.0).abs().max(1e-6), (*h / 2.0).abs().max(1e-6));
            let q = ((p.x - *w / 2.0) / rx, (p.y - *h / 2.0) / ry);
            *inner = q.0.hypot(q.1).clamp(0.02, 1.5);
            let count = (*sides).max(3) as f64 * 2.0;
            let step = std::f64::consts::TAU / count;
            let base = -std::f64::consts::FRAC_PI_2 + step;
            let mut d = q.1.atan2(q.0) - base;
            while d > std::f64::consts::PI {
                d -= std::f64::consts::TAU;
            }
            while d < -std::f64::consts::PI {
                d += std::f64::consts::TAU;
            }
            let t = (d / step).clamp(-1.0, 1.0);
            *twist = if t.abs() < 0.04 { 0.0 } else { t };
        }
        (ShapeHandle::Round, g @ Geom::Polygon { .. }) => {
            let pts = g.polygon_points();
            if let (Some(a), Some(b), Geom::Polygon { round, .. }) = (pts.first().copied(), pts.get(1).copied(), g) {
                let e = b - a;
                let t = ((p - a).dot(e) / e.hypot2().max(1e-9)).clamp(0.0, 0.5);
                *round = if t < 0.06 { 0.0 } else { t };
            }
        }
        // A scalene triangle's apex slides along its top.
        (ShapeHandle::Apex, Geom::Preset { w, a, .. }) => {
            *a = (p.x / w.abs().max(1e-9) * 100.0).clamp(0.0, 100.0);
        }
        // A triangle's rounding: how far from its corner along its left side.
        (ShapeHandle::Round, Geom::Preset { kind: ShapeKind::Triangle, w, h, a, x }) => {
            let kind = x[0].round().clamp(0.0, 2.0) as u8;
            let [p0, _, p2] = crate::figures::triangle_points(*w, *h, *a / 100.0, kind);
            let e = p0 - p2;
            let d = ((p - p2).dot(e) / e.hypot().max(1e-9)).max(0.0);
            x[1] = if d < 3.0 { 0.0 } else { d.min(e.hypot() * 0.45) };
        }
        // A gear's circles, by how far from its middle they're dragged (in % of its head).
        (ShapeHandle::Gear(i), Geom::Preset { h, x, .. }) => {
            let r = ((*h / 2.0 - p.y) / (*h / 2.0).max(1e-9) * 100.0).clamp(10.0, 98.0);
            let mut g = crate::figures::gear_params(x);
            g[i.min(2) as usize] = r;
            *x = crate::figures::gear_params(&g);
        }
        (ShapeHandle::Outer, Geom::Polygon { w, h, .. }) => {
            // Bigger or smaller round its middle.
            let c = Point::new(*w / 2.0, *h / 2.0);
            let k = ((p - c).hypot() / (start - c).hypot().max(1e-6)).clamp(0.05, 50.0);
            let (w0, h0) = (*w, *h);
            *w = w0 * k;
            *h = h0 * k;
            xf.set(xf.a() * Affine::translate(((w0 - *w) / 2.0, (h0 - *h) / 2.0)));
        }
        _ => {}
    }
}

/// Whether the tool shows the selection's box with its handles and centre point: Move, and the
/// tools that draw shapes (what they just drew stays selected and can be resized, turned and
/// flipped at once, as in Affinity).
pub fn shows_handles(tool: Tool) -> bool {
    matches!(tool, Tool::Move | Tool::Rect | Tool::Ellipse | Tool::Polygon | Tool::Star | Tool::Shape(_) | Tool::Line | Tool::RectFrame | Tool::EllipseFrame | Tool::Gradient | Tool::Outline)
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
    // Into groups, and into what a frame or clipping mask holds.
    if n.is_group() || (matches!(n.kind, Kind::Shape(_) | Kind::Text(_)) && !n.children.is_empty()) {
        for c in n.children.iter().rev() {
            if c.visible && !c.locked && node_hit(c, pt, tol) {
                return deepest(c, pt, tol);
            }
        }
    }
    n.id
}

/// Whether `pt` is on the node, or on any copy of its advanced repeat.
pub fn node_hit(n: &Node, pt: Point, tol: f64) -> bool {
    if !n.visible {
        return false;
    }
    if let Some(copies) = n.repeat_instances() {
        return copies.iter().any(|(t, _)| node_hit_once(n, t.inverse() * pt, tol));
    }
    node_hit_once(n, pt, tol)
}

fn node_hit_once(n: &Node, pt: Point, tol: f64) -> bool {
    match &n.kind {
        Kind::Group => n.children.iter().any(|c| node_hit(c, pt, tol)),
        Kind::Shape(s) => {
            let inv = s.xf.a().inverse();
            let lp = inv * pt;
            let scale = s.xf.a().determinant().abs().sqrt().max(1e-6);
            let ltol = tol / scale;
            // A chart, a diagram or a package is taken anywhere in its box (a click inside its
            // frame), as a picture is.
            if matches!(s.geom, Geom::Chart(_) | Geom::Diagram(_) | Geom::Pack(_) | Geom::Table(_) | Geom::Code(_) | Geom::Math(_) | Geom::Dim(_)) {
                return s.local_bounds().inflate(ltol, ltol).contains(lp);
            }
            let bez = s.geom.to_bez();
            let sw = if s.stroke.lines.is_empty() { s.stroke.width } else { 2.0 * s.stroke.band_width() };
            let bb = s.local_bounds().inflate(ltol + sw, ltol + sw);
            if !bb.contains(lp) {
                return false;
            }
            if (!s.fill.is_none() || s.frame || !n.children.is_empty()) && bez.contains(lp) {
                return true;
            }
            let reach = ltol + if s.stroke.visible() { sw / 2.0 } else { 0.0 };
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

/// Resizes a node by `m` (page space). When the change keeps the object's own axes (it scales
/// along them, turned or not: its own box scaled), frames, rectangles and ellipses change size
/// (strokes and text keep theirs) and paths move their nodes; otherwise, and for pixels and
/// artistic text, it scales. A picture inside a frame stays (the frame crops it), as in page
/// layout apps.
pub fn resize_node(n: &mut Node, m: Affine, top: bool) {
    // The change in the object's own units, when it keeps them axis-aligned.
    let own = |xf: Affine| {
        let a = xf.inverse() * m * xf;
        let c = a.as_coeffs();
        (c[1].abs() < 1e-7 && c[2].abs() < 1e-7).then_some(a)
    };
    match &mut n.kind {
        // A text frame grows or shrinks and its text flows again (as in layout apps); artistic
        // text is an object of its own size: it scales, its letters with it.
        Kind::Text(t) if t.kind == TextKind::Frame && own(t.xf.a()).is_some() => {
            let xf = t.xf.a();
            let a = own(xf).unwrap_or(Affine::IDENTITY);
            let r = a.transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, t.w, t.h));
            t.xf.set(xf * Affine::translate((r.x0, r.y0)));
            t.w = r.width().max(4.0);
            t.h = r.height().max(4.0);
        }
        // A diagram scales as a whole (its layout keeps its own sizes), as a picture does; so
        // does a package (its measurements are set in Pack).
        Kind::Shape(s) if matches!(s.geom, Geom::Diagram(_) | Geom::Pack(_) | Geom::Code(_) | Geom::Math(_) | Geom::Dim(_)) => s.xf.set(m * s.xf.a()),
        // A chart's box is what it shows: the frame it's laid out in grows or shrinks as much.
        Kind::Shape(s) if matches!(s.geom, Geom::Chart(_)) && own(s.xf.a()).is_some() => {
            let xf = s.xf.a();
            let a = own(xf).unwrap_or(Affine::IDENTITY);
            let lb = s.local_bounds();
            let r = a.transform_rect_bbox(lb);
            s.xf.set(xf * Affine::translate((r.x0 - lb.x0, r.y0 - lb.y0)));
            if let Geom::Chart(c) = &mut s.geom {
                let (sw, sh) = ((c.w - lb.width()).max(0.0), (c.h - lb.height()).max(0.0));
                c.w = (r.width() + sw).max(20.0);
                c.h = (r.height() + sh).max(20.0);
            }
        }
        Kind::Shape(s) if !matches!(s.geom, Geom::Path(_)) && own(s.xf.a()).is_some() => {
            let xf = s.xf.a();
            let a = own(xf).unwrap_or(Affine::IDENTITY);
            let ac = a.as_coeffs();
            let (sx, sy) = (ac[0], ac[3]);
            let lb = s.local_bounds();
            let r = a.transform_rect_bbox(lb);
            s.xf.set(xf * Affine::translate((r.x0 - lb.x0, r.y0 - lb.y0)));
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
        Kind::Shape(s) if own(s.xf.a()).is_some() => {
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

/// Scaled as a whole by `k` (⇧ while scaling): besides its geometry, everything that has a size
/// — strokes and their several lines, extra fills' strokes, corner radii, shadows, glows,
/// blurs, bevels, extrusion depth, a stroke pattern's width — and, all the way down, what it
/// holds: a group's members and the content of a frame or clipping mask (moved by `m`).
pub fn scale_whole(n: &mut Node, m: Affine, k: f64) {
    let k = if k.is_finite() && k > 0.0 { k } else { return };
    let st = |s: &mut StrokeStyle| {
        s.width *= k;
        s.line_gap *= k;
        for l in &mut s.lines {
            l.width *= k;
            l.gap *= k;
        }
    };
    match &mut n.kind {
        Kind::Shape(s) => {
            st(&mut s.stroke);
            if let Geom::Rect { r, rc, .. } = &mut s.geom {
                *r *= k;
                if let Some(c) = rc {
                    for v in c.iter_mut() {
                        *v *= k;
                    }
                }
            }
        }
        Kind::Text(t) => st(&mut t.stroke),
        _ => {}
    }
    for a in &mut n.appearance {
        if let Appearance::Stroke(s) = a {
            st(s);
        }
    }
    let e = &mut n.effects;
    for sh in [&mut e.drop_shadow, &mut e.inner_shadow, &mut e.outer_glow, &mut e.inner_glow] {
        sh.blur *= k;
        sh.dx *= k;
        sh.dy *= k;
    }
    e.gaussian_blur *= k;
    e.bevel.size *= k;
    if let Some((_, w)) = &mut e.outline {
        *w *= k;
    }
    if let Some((d, _)) = &mut e.motion_blur {
        *d *= k;
    }
    if let Some(x) = &mut n.vfx.extrude {
        x.depth *= k;
    }
    // A frame's content and a mask's: moved and scaled with it (a group's members were moved by
    // resize_node already).
    let is_frame = matches!(&n.kind, Kind::Shape(_)) && !n.children.is_empty();
    for c in &mut n.children {
        if is_frame && !matches!(&n.kind, Kind::Group) {
            let framed = matches!(&n.kind, Kind::Shape(s) if s.frame);
            if framed {
                resize_node(c, m, false);
            }
        }
        scale_whole(c, m, k);
    }
}

/// The change that takes a selection whose box (its outline's outer edge included) is `b` and
/// whose geometry alone spans `gb` to the box `to` (x1 < x0 or y1 < y0 flip it): the outline
/// keeps its width, so the geometry fills `to` less the outline and the new box is exactly `to`.
pub fn outline_resize(gb: kurbo::Rect, b: kurbo::Rect, to: kurbo::Rect) -> Affine {
    let (il, it, ir, ib) = ((gb.x0 - b.x0).max(0.0), (gb.y0 - b.y0).max(0.0), (b.x1 - gb.x1).max(0.0), (b.y1 - gb.y1).max(0.0));
    let (dx, dy) = (if to.x1 >= to.x0 { 1.0 } else { -1.0 }, if to.y1 >= to.y0 { 1.0 } else { -1.0 });
    let fit = |span: f64, a: f64, z: f64, g: f64, dir: f64| if g < 1e-6 { 1.0 } else { dir * ((span.abs() - a - z) / g).max(1e-3) };
    let sx = fit(to.x1 - to.x0, il, ir, gb.width(), dx);
    let sy = fit(to.y1 - to.y0, it, ib, gb.height(), dy);
    // A line with no width (or height) keeps it and moves with the box's middle.
    let ox = if gb.width() < 1e-6 { gb.x0 + (to.x0 + to.x1 - b.x0 - b.x1) / 2.0 } else { to.x0 + dx * il };
    let oy = if gb.height() < 1e-6 { gb.y0 + (to.y0 + to.y1 - b.y0 - b.y1) / 2.0 } else { to.y0 + dy * it };
    Affine::translate((ox, oy)) * Affine::scale_non_uniform(sx, sy) * Affine::translate((-gb.x0, -gb.y0))
}

pub fn replace_node(doc: &mut Document, id: u64, n: Node) {
    if let Some(slot) = doc.get_mut(id) {
        *slot = n;
    }
}

/// Snapping: moves `delta` so the moving box's edges or centre land on page edges, margins,
/// guides or other objects within `tol`. Returns the snapped delta and the lines hit.
/// What snaps on page `page`: the lines across (x) and down (y) of its edges and centre, margins,
/// columns and their gutters, the bleed, its guides and its master's, and the edges and centres
/// of the objects not in `skip`.
pub fn snap_lines(tab: &DocTab, page: usize, skip: &[u64]) -> (Vec<f64>, Vec<f64>) {
    let Some(p) = tab.pages().get(page) else { return (vec![], vec![]) };
    let [t, l, b, r] = p.margins;
    let (l, r) = if !tab.masters_view && tab.doc.is_left_page(page) { (r, l) } else { (l, r) };
    let mut xs = vec![0.0, p.w / 2.0, p.w, l, p.w - r];
    let mut ys = vec![0.0, p.h / 2.0, p.h, t, p.h - b];
    if p.columns > 1 {
        let n = p.columns as f64;
        let cw = (p.w - l - r - p.gutter * (n - 1.0)) / n;
        for c in 1..p.columns {
            let x0 = l + c as f64 * (cw + p.gutter) - p.gutter;
            xs.extend([x0, x0 + p.gutter]);
        }
    }
    let bleed = tab.doc.bleed;
    if bleed > 0.0 {
        xs.extend([-bleed, p.w + bleed]);
        ys.extend([-bleed, p.h + bleed]);
    }
    let master = if tab.masters_view { None } else { p.master.and_then(|m| tab.doc.masters.get(m)) };
    for g in p.guides.iter().chain(master.map(|m| m.guides.iter()).into_iter().flatten()) {
        if g.vertical {
            xs.push(g.pos);
        } else {
            ys.push(g.pos);
        }
    }
    for layer in &p.layers {
        let items: Vec<&Node> = if layer.is_group() { layer.children.iter().collect() } else { vec![layer] };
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
    (xs, ys)
}

/// A point (the rulers' zero, a guide) snapped to what snaps on the page within `tol`, each axis
/// on its own. Returns the point and the lines it landed on.
pub fn snap_point(tab: &DocTab, page: usize, p: Point, tol: f64, skip: &[u64]) -> (Point, Vec<(bool, f64)>) {
    let (xs, ys) = snap_lines(tab, page, skip);
    let near = |cands: &[f64], v: f64| cands.iter().copied().filter(|c| (c - v).abs() <= tol).min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()));
    let mut out = p;
    let mut lines = vec![];
    if let Some(x) = near(&xs, p.x) {
        out.x = x;
        lines.push((true, x));
    }
    if let Some(y) = near(&ys, p.y) {
        out.y = y;
        lines.push((false, y));
    }
    (out, lines)
}

/// What snaps, as Inkscape's snap controls and Affinity's snapping manager let you choose (the
/// magnet's list in the top bar and Visualización ▸ Ajuste); saved with the settings.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SnapOpts {
    /// The page's edges and middle.
    pub page: bool,
    /// Margins, columns and their gutters, and the bleed.
    pub margins: bool,
    /// Guides (the page's and its master's).
    pub guides: bool,
    /// The grid, while it shows.
    pub grid: bool,
    /// Other objects' edges (their boxes).
    pub bounds: bool,
    /// Other objects' middles.
    pub centers: bool,
    /// Other objects' nodes (the points of their outlines).
    pub nodes: bool,
    /// Whole points (the pixels of a Pixel document): what doesn't snap to anything lands on
    /// them.
    pub pixels: bool,
    /// Show where it snapped.
    pub show: bool,
    /// How near it has to come to snap, in screen points.
    pub radius: f32,
}

impl Default for SnapOpts {
    fn default() -> Self {
        SnapOpts { page: true, margins: true, guides: true, grid: true, bounds: true, centers: true, nodes: true, pixels: false, show: true, radius: 6.0 }
    }
}

impl SnapOpts {
    /// The options with their names, for the magnet's list and the menu (index, name, help).
    pub const NAMES: [(&'static str, &'static str); 9] = [
        ("Bordes y centro de la página", "Los bordes de la página y sus líneas centrales"),
        ("Márgenes, columnas y sangrado", "Los márgenes, cada columna y su medianil, y el sangrado"),
        ("Guías", "Las guías de la página y las de su maestra"),
        ("Cuadrícula", "Las líneas de la cuadrícula mientras se ve"),
        ("Bordes de los objetos", "Los lados de la caja de cada objeto"),
        ("Centros de los objetos", "El centro de cada objeto"),
        ("Nodos de los trazados", "Los puntos de los trazados de los objetos"),
        ("Puntos enteros (píxeles)", "Lo que no se ajusta a nada cae en puntos enteros, o en los píxeles de un documento de píxeles"),
        ("Mostrar el ajuste", "Las líneas y puntos donde se ajusta"),
    ];
    pub fn get(&self, i: usize) -> bool {
        [self.page, self.margins, self.guides, self.grid, self.bounds, self.centers, self.nodes, self.pixels, self.show].get(i).copied().unwrap_or(false)
    }
    pub fn flip(&mut self, i: usize) {
        let v = match i {
            0 => &mut self.page,
            1 => &mut self.margins,
            2 => &mut self.guides,
            3 => &mut self.grid,
            4 => &mut self.bounds,
            5 => &mut self.centers,
            6 => &mut self.nodes,
            7 => &mut self.pixels,
            _ => &mut self.show,
        };
        *v = !*v;
    }
}

/// What can be snapped to on a page.
pub struct SnapTargets {
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    pub pts: Vec<Point>,
    /// The grid's step and origin (the page's rulers' zero), when it snaps.
    pub grid: Option<(f64, Point)>,
    /// What positions are rounded to (whole points or pixels), when asked.
    pub unit: Option<f64>,
}

/// The points of an object's outline (its nodes), on the page.
fn node_points(n: &Node, out: &mut Vec<Point>) {
    match &n.kind {
        Kind::Group => {
            for c in &n.children {
                if c.visible {
                    node_points(c, out);
                }
            }
        }
        Kind::Shape(s) => {
            let a = s.xf.a();
            for el in s.geom.to_bez().elements() {
                match el {
                    kurbo::PathEl::MoveTo(p) | kurbo::PathEl::LineTo(p) | kurbo::PathEl::QuadTo(_, p) | kurbo::PathEl::CurveTo(_, _, p) => out.push(a * *p),
                    kurbo::PathEl::ClosePath => {}
                }
            }
        }
        _ => {}
    }
}

/// What snaps on page `page` with the options `o` (the objects in `skip` left out); the grid
/// only while it shows.
pub fn snap_targets(tab: &DocTab, page: usize, skip: &[u64], o: &SnapOpts, grid_shown: bool) -> SnapTargets {
    let Some(p) = tab.pages().get(page) else { return SnapTargets { xs: vec![], ys: vec![], pts: vec![], grid: None, unit: None } };
    let (mut xs, mut ys) = (vec![], vec![]);
    if o.page {
        xs.extend([0.0, p.w / 2.0, p.w]);
        ys.extend([0.0, p.h / 2.0, p.h]);
    }
    if o.margins {
        let [t, l, b, r] = p.margins;
        let (l, r) = if !tab.masters_view && tab.doc.is_left_page(page) { (r, l) } else { (l, r) };
        xs.extend([l, p.w - r]);
        ys.extend([t, p.h - b]);
        if p.columns > 1 {
            let n = p.columns as f64;
            let cw = (p.w - l - r - p.gutter * (n - 1.0)) / n;
            for c in 1..p.columns {
                let x0 = l + c as f64 * (cw + p.gutter) - p.gutter;
                xs.extend([x0, x0 + p.gutter]);
            }
        }
        let bleed = tab.doc.bleed;
        if bleed > 0.0 {
            xs.extend([-bleed, p.w + bleed]);
            ys.extend([-bleed, p.h + bleed]);
        }
    }
    if o.guides {
        let master = if tab.masters_view { None } else { p.master.and_then(|m| tab.doc.masters.get(m)) };
        for g in p.guides.iter().chain(master.map(|m| m.guides.iter()).into_iter().flatten()) {
            if g.vertical {
                xs.push(g.pos);
            } else {
                ys.push(g.pos);
            }
        }
    }
    let mut pts = vec![];
    if o.bounds || o.centers || o.nodes {
        for layer in &p.layers {
            let items: Vec<&Node> = if layer.is_group() { layer.children.iter().collect() } else { vec![layer] };
            for c in items {
                if skip.contains(&c.id) || !c.visible {
                    continue;
                }
                if let Some(b) = c.page_bounds() {
                    if o.bounds {
                        xs.extend([b.x0, b.x1]);
                        ys.extend([b.y0, b.y1]);
                    }
                    if o.centers {
                        xs.push(b.center().x);
                        ys.push(b.center().y);
                    }
                }
                if o.nodes && pts.len() < 5000 {
                    node_points(c, &mut pts);
                }
            }
        }
    }
    let grid = (o.grid && grid_shown).then(|| (tab.doc.look.grid_size.max(0.25), p.zero()));
    let unit = o.pixels.then(|| if tab.doc.kind == DocKind::Pixel { 72.0 / tab.doc.dpi.max(1.0) } else { 1.0 });
    SnapTargets { xs, ys, pts, grid, unit }
}

impl SnapTargets {
    /// The nearest line to `v` within `tol` on one axis (across: x), the grid's among them.
    fn axis(&self, across: bool, v: f64, tol: f64) -> Option<f64> {
        let cands = if across { &self.xs } else { &self.ys };
        let mut best = cands.iter().copied().filter(|c| (c - v).abs() <= tol).min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()));
        if let Some((step, z)) = self.grid {
            let o = if across { z.x } else { z.y };
            let g = o + ((v - o) / step).round() * step;
            if (g - v).abs() <= tol && best.map(|b| (g - v).abs() < (b - v).abs()).unwrap_or(true) {
                best = Some(g);
            }
        }
        best
    }
    fn round(&self, v: f64) -> f64 {
        self.unit.map(|u| (v / u).round() * u).unwrap_or(v)
    }
    /// A point snapped: onto a node when one is near, else each axis on its own (then onto
    /// whole units when asked). Returns the point, the lines it landed on and the node.
    pub fn point(&self, p: Point, tol: f64) -> (Point, Vec<(bool, f64)>, Option<Point>) {
        if let Some(q) = self.pts.iter().copied().filter(|q| q.distance(p) <= tol).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))) {
            return (q, vec![], Some(q));
        }
        let mut out = p;
        let mut lines = vec![];
        match self.axis(true, p.x, tol) {
            Some(x) => {
                out.x = x;
                lines.push((true, x));
            }
            None => out.x = self.round(p.x),
        }
        match self.axis(false, p.y, tol) {
            Some(y) => {
                out.y = y;
                lines.push((false, y));
            }
            None => out.y = self.round(p.y),
        }
        (out, lines, None)
    }
    /// A box (`moving`, moved by `delta`) snapped by its corners and middle onto nodes, else by
    /// its edges and middle onto lines (then onto whole units when asked).
    pub fn moved(&self, moving: kurbo::Rect, delta: kurbo::Vec2, tol: f64) -> (kurbo::Vec2, Vec<(bool, f64)>, Option<Point>) {
        let m = moving + delta;
        let refs = [Point::new(m.x0, m.y0), Point::new(m.x1, m.y0), Point::new(m.x1, m.y1), Point::new(m.x0, m.y1), m.center()];
        let mut near: Option<(f64, kurbo::Vec2, Point)> = None;
        for r in refs {
            for q in &self.pts {
                let d = q.distance(r);
                if d <= tol && near.map(|b| d < b.0).unwrap_or(true) {
                    near = Some((d, *q - r, *q));
                }
            }
        }
        if let Some((_, d, q)) = near {
            return (delta + d, vec![], Some(q));
        }
        let best = |across: bool, edges: [f64; 3]| -> Option<(f64, f64)> {
            let mut b: Option<(f64, f64)> = None;
            for e in edges {
                if let Some(c) = self.axis(across, e, tol) {
                    let d = c - e;
                    if b.map(|x| d.abs() < x.0.abs()).unwrap_or(true) {
                        b = Some((d, c));
                    }
                }
            }
            b
        };
        let mut out = delta;
        let mut lines = vec![];
        match best(true, [m.x0, m.center().x, m.x1]) {
            Some((d, c)) => {
                out.x += d;
                lines.push((true, c));
            }
            None => out.x += self.round(m.x0) - m.x0,
        }
        match best(false, [m.y0, m.center().y, m.y1]) {
            Some((d, c)) => {
                out.y += d;
                lines.push((false, c));
            }
            None => out.y += self.round(m.y0) - m.y0,
        }
        (out, lines, None)
    }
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
    let mid = PNode { p: [l.p3.x, l.p3.y], cin: [l.p2.x, l.p2.y], cout: [r.p1.x, r.p1.y], smooth: true, sym: false, connector: false };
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
        Tool::Rect => {
            let kinds: [CornerKind; 4] = std::array::from_fn(|i| if o.corners[i] { o.corner } else { CornerKind::Rounded });
            mk(Geom::Rect { w, h, r: o.radius, rc: None, ck: kinds.iter().any(|k| *k != CornerKind::Rounded).then_some(kinds) }, "Rectángulo", fill.clone(), stroke.clone(), false)
        }
        Tool::Ellipse => mk(Geom::Ellipse { w, h }, "Elipse", fill.clone(), stroke.clone(), false),
        Tool::Polygon => mk(Geom::Polygon { w, h, sides: o.sides, star: false, inner: o.inner, round: o.poly_round, twist: 0.0 }, "Polígono", fill.clone(), stroke.clone(), false),
        Tool::Star => mk(Geom::Polygon { w, h, sides: o.star_points, star: true, inner: o.inner, round: o.poly_round, twist: 0.0 }, "Estrella", fill.clone(), stroke.clone(), false),
        Tool::Shape(k) => {
            let x = o.figure[k.idx()];
            // An isosceles or equilateral triangle keeps its apex in the middle; an equilateral
            // one its height to its base.
            let (a, h) = match (k, x[0].round() as i64) {
                (ShapeKind::Triangle, 2) => (50.0, crate::figures::equilateral_height(w)),
                (ShapeKind::Triangle, 1) => (50.0, h),
                _ => (o.preset[k.idx()], h),
            };
            let geom = Geom::Preset { kind: k, w, h, a, x };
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
        Tool::RectFrame => mk(Geom::Rect { w, h, r: 0.0, rc: None, ck: None }, "Marco de imagen", Paint::None, StrokeStyle::default(), true),
        Tool::EllipseFrame => mk(Geom::Ellipse { w, h }, "Marco elíptico", Paint::None, StrokeStyle::default(), true),
        Tool::Chart => {
            let mut c = crate::chart::Chart::new(o.chart);
            c.w = w;
            c.h = h;
            mk(Geom::Chart(Box::new(c)), o.chart.name(), Paint::None, StrokeStyle::default(), false)
        }
        Tool::FrameText => {
            let sid = doc.new_id();
            let style = doc.para_style("Cuerpo").or_else(|| doc.para_styles.first()).cloned().unwrap();
            doc.stories.push(Story { id: sid, paras: vec![Para::new("", &style.name, style.char.clone(), style.para.clone())], frames: vec![id] });
            Node::new(id, "Marco de texto", Kind::Text(TextData { kind: TextKind::Frame, w, h, xf: Xf::translate(r.x0, r.y0), story: sid, columns: 1, gutter: 12.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() }))
        }
        _ => mk(Geom::Rect { w, h, r: 0.0, rc: None, ck: None }, "Rectángulo", fill.clone(), stroke.clone(), false),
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
