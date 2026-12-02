//! Graph: diagrams that lay themselves out — mind maps, org charts, flowcharts, trees, radial maps
//! and networks (the work of OmniGraffle, Lucidchart, MindNode and XMind, done by PressCraft's own
//! engine). A diagram is one object of the document (a shape whose geometry is the diagram), so
//! Draw, Form and Pixel place, move, scale, style, print and export it like any other, and Graph
//! edits it node by node. Every change lays it out again:
//! - trees (mind maps, org charts, trees) by a tidy-tree layout: each subtree packed against its
//!   neighbours level by level, every parent centred over its children;
//! - mind maps with their main branches balanced on both sides of the central idea;
//! - flowcharts by layers (Sugiyama's method: loops turned back, long links taken through every
//!   layer, crossings reduced by barycentres, positions straightened), links routed at right angles;
//! - radial maps in rings, each branch a wedge as wide as its leaves;
//! - networks by forces (Fruchterman and Reingold), starting from where the nodes were, so a change
//!   moves little.

use crate::model::Rgba;
use crate::text::{FontData, FontDb};
use kurbo::{BezPath, ParamCurve, ParamCurveNearest, Point, Rect, Shape as _, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// The type new diagrams are set in (the system's sans-serif when it isn't installed).
pub const DEFAULT_FONT: &str = "Avenir Next";

// ---------------------------------------------------------------------------------------------
// Kinds and options

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DiagramKind {
    #[default]
    MindMap,
    OrgChart,
    Flow,
    Tree,
    Radial,
    Network,
    Blocks,
    Dfd,
    Ishikawa,
    Synoptic,
    Pyramid,
    Funnel,
    Venn,
    Er,
    Uml,
    Gantt,
}

impl DiagramKind {
    pub const ALL: [DiagramKind; 16] = [
        DiagramKind::MindMap,
        DiagramKind::OrgChart,
        DiagramKind::Flow,
        DiagramKind::Tree,
        DiagramKind::Radial,
        DiagramKind::Network,
        DiagramKind::Blocks,
        DiagramKind::Dfd,
        DiagramKind::Ishikawa,
        DiagramKind::Synoptic,
        DiagramKind::Pyramid,
        DiagramKind::Funnel,
        DiagramKind::Venn,
        DiagramKind::Er,
        DiagramKind::Uml,
        DiagramKind::Gantt,
    ];
    /// The kinds by what they're for (Graph's picker shows them so).
    pub const GROUPS: [(&'static str, &'static [DiagramKind]); 4] = [
        ("Ideas y jerarquías", &[DiagramKind::MindMap, DiagramKind::OrgChart, DiagramKind::Tree, DiagramKind::Radial, DiagramKind::Synoptic]),
        ("Procesos y proyectos", &[DiagramKind::Flow, DiagramKind::Blocks, DiagramKind::Dfd, DiagramKind::Ishikawa, DiagramKind::Gantt]),
        ("Niveles y conjuntos", &[DiagramKind::Pyramid, DiagramKind::Funnel, DiagramKind::Venn]),
        ("Sistemas y datos", &[DiagramKind::Network, DiagramKind::Er, DiagramKind::Uml]),
    ];
    pub fn name(self) -> &'static str {
        match self {
            DiagramKind::MindMap => "Mapa mental",
            DiagramKind::OrgChart => "Organigrama",
            DiagramKind::Flow => "Diagrama de flujo",
            DiagramKind::Tree => "Árbol",
            DiagramKind::Radial => "Radial",
            DiagramKind::Network => "Red",
            DiagramKind::Blocks => "Diagrama de bloques",
            DiagramKind::Dfd => "Flujo de datos (DFD)",
            DiagramKind::Ishikawa => "Ishikawa (causa y efecto)",
            DiagramKind::Synoptic => "Cuadro sinóptico",
            DiagramKind::Pyramid => "Pirámide",
            DiagramKind::Funnel => "Embudo",
            DiagramKind::Venn => "Diagrama de Venn",
            DiagramKind::Er => "Entidad-relación (ER)",
            DiagramKind::Uml => "Diagrama de clases (UML)",
            DiagramKind::Gantt => "Diagrama de Gantt",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            DiagramKind::Flow => "Flujo",
            DiagramKind::Blocks => "Bloques",
            DiagramKind::Dfd => "DFD",
            DiagramKind::Ishikawa => "Ishikawa",
            DiagramKind::Synoptic => "Sinóptico",
            DiagramKind::Venn => "Venn",
            DiagramKind::Er => "ER",
            DiagramKind::Uml => "UML",
            DiagramKind::Gantt => "Gantt",
            other => other.name(),
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            DiagramKind::MindMap => "graph-mindmap",
            DiagramKind::OrgChart => "graph-org",
            DiagramKind::Flow => "graph-flow",
            DiagramKind::Tree => "graph-tree",
            DiagramKind::Radial => "graph-radial",
            DiagramKind::Network => "graph-network",
            DiagramKind::Blocks => "graph-blocks",
            DiagramKind::Dfd => "graph-dfd",
            DiagramKind::Ishikawa => "graph-fishbone",
            DiagramKind::Synoptic => "graph-synoptic",
            DiagramKind::Pyramid => "graph-pyramid",
            DiagramKind::Funnel => "graph-funnel",
            DiagramKind::Venn => "graph-venn",
            DiagramKind::Er => "graph-er",
            DiagramKind::Uml => "graph-uml",
            DiagramKind::Gantt => "graph-gantt",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            DiagramKind::MindMap => "Una idea central con sus ramas a los dos lados.",
            DiagramKind::OrgChart => "Personas y equipos por niveles, con líneas en ángulo.",
            DiagramKind::Flow => "Pasos, decisiones y bucles por capas, con flechas.",
            DiagramKind::Tree => "Jerarquías de izquierda a derecha: índices y clasificaciones.",
            DiagramKind::Radial => "Anillos alrededor de un centro; cada rama, una cuña.",
            DiagramKind::Network => "Nodos unidos libremente que se ordenan solos por fuerzas.",
            DiagramKind::Blocks => "Las partes de un sistema como bloques unidos por flechas.",
            DiagramKind::Dfd => "Entidades externas, procesos y almacenes con los datos que pasan entre ellos.",
            DiagramKind::Ishikawa => "El problema en la cabeza del pez; sus causas por categorías en las espinas.",
            DiagramKind::Synoptic => "Un tema y sus partes agrupadas con llaves, de izquierda a derecha.",
            DiagramKind::Pyramid => "Niveles apilados de la cima a la base: cada nodo es un nivel.",
            DiagramKind::Funnel => "Etapas que se estrechan de arriba abajo: cada nodo es una etapa.",
            DiagramKind::Venn => "Conjuntos que se cruzan; un elemento unido a otro conjunto va en el cruce.",
            DiagramKind::Er => "Entidades con sus campos y relaciones con su cardinalidad (patas de gallo).",
            DiagramKind::Uml => "Clases con atributos y métodos; herencias y asociaciones.",
            DiagramKind::Gantt => "Tareas y fases en el tiempo, con su duración, avance y dependencias.",
        }
    }
    /// Whether every node hangs from one parent (flows, networks and the like link freely too,
    /// and a node taken away leaves its children).
    pub fn tree(self) -> bool {
        !matches!(self, DiagramKind::Flow | DiagramKind::Network | DiagramKind::Blocks | DiagramKind::Dfd | DiagramKind::Er | DiagramKind::Uml | DiagramKind::Pyramid | DiagramKind::Funnel)
    }
    /// Kinds whose nodes are placed by hand (they stay where they're put).
    pub fn free(self) -> bool {
        self == DiagramKind::Network
    }
    /// Whether the person can choose the way it grows.
    pub fn has_dir(self) -> bool {
        matches!(self, DiagramKind::OrgChart | DiagramKind::Flow | DiagramKind::Tree | DiagramKind::Blocks | DiagramKind::Dfd | DiagramKind::Er | DiagramKind::Uml)
    }
    /// The text a new node starts with.
    pub fn new_text(self, root: bool) -> &'static str {
        self.text_at(if root { 0 } else { 1 })
    }
    /// The text a new node starts with at a depth (0: the root).
    pub fn text_at(self, depth: u32) -> &'static str {
        let root = depth == 0;
        match (self, root) {
            (DiagramKind::MindMap, true) => "Idea central",
            (DiagramKind::MindMap, false) => "Nueva idea",
            (DiagramKind::OrgChart, true) => "Nombre\nDirección",
            (DiagramKind::OrgChart, false) => "Nombre\nCargo",
            (DiagramKind::Flow, true) => "Inicio",
            (DiagramKind::Flow, false) => "Paso",
            (DiagramKind::Tree, true) => "Raíz",
            (DiagramKind::Tree, false) => "Rama",
            (DiagramKind::Radial, true) => "Centro",
            (DiagramKind::Radial, false) => "Tema",
            (DiagramKind::Network, _) => "Nodo",
            (DiagramKind::Blocks, true) => "Entrada",
            (DiagramKind::Blocks, false) => "Bloque",
            (DiagramKind::Dfd, true) => "Cliente",
            (DiagramKind::Dfd, false) => "Procesar datos",
            (DiagramKind::Ishikawa, true) => "Problema",
            (DiagramKind::Ishikawa, false) => {
                if depth == 1 {
                    "Categoría"
                } else {
                    "Causa"
                }
            }
            (DiagramKind::Synoptic, true) => "Tema",
            (DiagramKind::Synoptic, false) => "Idea",
            (DiagramKind::Pyramid, true) => "Cima",
            (DiagramKind::Pyramid, false) => "Nivel",
            (DiagramKind::Funnel, true) => "Visitas",
            (DiagramKind::Funnel, false) => "Etapa",
            (DiagramKind::Venn, true) => "Conjuntos",
            (DiagramKind::Venn, false) => {
                if depth == 1 {
                    "Conjunto"
                } else {
                    "Elemento"
                }
            }
            (DiagramKind::Er, _) => "Entidad\nid (PK)\nnombre",
            (DiagramKind::Uml, true) => "Clase\n- nombre: Texto\n+ guardar()",
            (DiagramKind::Uml, false) => "Subclase\n+ método()",
            (DiagramKind::Gantt, true) => "Proyecto",
            (DiagramKind::Gantt, false) => {
                if depth == 1 {
                    "Fase"
                } else {
                    "Tarea"
                }
            }
        }
    }
    pub fn default_dir(self) -> Dir {
        match self {
            DiagramKind::OrgChart | DiagramKind::Flow | DiagramKind::Uml => Dir::Down,
            _ => Dir::Right,
        }
    }
}

/// Where a tree or a flow grows from its root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Dir {
    #[default]
    Down,
    Right,
    Up,
    Left,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::Down, Dir::Right, Dir::Up, Dir::Left];
    pub fn arrow(self) -> &'static str {
        match self {
            Dir::Down => "↓",
            Dir::Right => "→",
            Dir::Up => "↑",
            Dir::Left => "←",
        }
    }
    fn horizontal(self) -> bool {
        matches!(self, Dir::Right | Dir::Left)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum NodeShape {
    /// Chosen by the kind of diagram and the node's place in it.
    #[default]
    Auto,
    RoundRect,
    Rect,
    Pill,
    Ellipse,
    Circle,
    Diamond,
    Parallelogram,
    Document,
    Hexagon,
    Underline,
    Plain,
    /// A data store (data flow diagrams): open on its right, its number apart on its left.
    Store,
}

impl NodeShape {
    pub const ALL: [NodeShape; 13] = [
        NodeShape::Auto,
        NodeShape::RoundRect,
        NodeShape::Rect,
        NodeShape::Pill,
        NodeShape::Ellipse,
        NodeShape::Circle,
        NodeShape::Diamond,
        NodeShape::Parallelogram,
        NodeShape::Document,
        NodeShape::Hexagon,
        NodeShape::Underline,
        NodeShape::Plain,
        NodeShape::Store,
    ];
    pub fn name(self) -> &'static str {
        match self {
            NodeShape::Auto => "Automática",
            NodeShape::RoundRect => "Rectángulo redondeado",
            NodeShape::Rect => "Rectángulo (proceso)",
            NodeShape::Pill => "Píldora (inicio y fin)",
            NodeShape::Ellipse => "Elipse",
            NodeShape::Circle => "Círculo",
            NodeShape::Diamond => "Rombo (decisión)",
            NodeShape::Parallelogram => "Paralelogramo (datos)",
            NodeShape::Document => "Documento",
            NodeShape::Hexagon => "Hexágono (preparación)",
            NodeShape::Underline => "Subrayado",
            NodeShape::Plain => "Solo texto",
            NodeShape::Store => "Almacén de datos",
        }
    }
    /// Shapes with no fill of their own (their text sits on the page).
    pub fn open(self) -> bool {
        matches!(self, NodeShape::Underline | NodeShape::Plain)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LinkStyle {
    /// Curved in mind maps and radial maps, at right angles in trees and flows, straight in
    /// networks.
    #[default]
    Auto,
    Curved,
    Elbow,
    Straight,
}

impl LinkStyle {
    pub const ALL: [LinkStyle; 4] = [LinkStyle::Auto, LinkStyle::Curved, LinkStyle::Elbow, LinkStyle::Straight];
    pub fn name(self) -> &'static str {
        match self {
            LinkStyle::Auto => "Automáticos",
            LinkStyle::Curved => "Curvos",
            LinkStyle::Elbow => "En ángulo",
            LinkStyle::Straight => "Rectos",
        }
    }
}

/// A colour theme: the root's colour, the branches' (or levels') and the lines'.
pub struct Theme {
    pub name: &'static str,
    pub root: u32,
    pub colors: [u32; 6],
    pub line: u32,
}

/// The diagram's theme: its own, or one made from the document's colour scheme it uses.
fn theme_of(d: &Diagram) -> Theme {
    let t = &THEMES[d.theme % THEMES.len()];
    if d.colors.is_empty() {
        return Theme { name: t.name, root: t.root, colors: t.colors, line: t.line };
    }
    let hexu = |c: Rgba| ((c.r.clamp(0.0, 1.0) * 255.0).round() as u32) << 16 | ((c.g.clamp(0.0, 1.0) * 255.0).round() as u32) << 8 | (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let n = d.colors.len();
    let colors: [u32; 6] = std::array::from_fn(|i| hexu(d.colors[(i + if n > 1 { 1 } else { 0 }) % n]));
    Theme { name: "Esquema", root: hexu(darker(d.colors[0], 0.35)), colors, line: t.line }
}

pub const THEMES: [Theme; 8] = [
    Theme { name: "Sistema", root: 0x1C1C1E, colors: [0x0A84FF, 0x30D158, 0xFF9F0A, 0xFF375F, 0xBF5AF2, 0x40C8E0], line: 0x8E8E93 },
    Theme { name: "Clásico", root: 0x1D3557, colors: [0x457B9D, 0xE63946, 0x2A9D8F, 0xF4A261, 0x8E7DBE, 0xE9C46A], line: 0x6B7280 },
    Theme { name: "Pastel", root: 0x4A4E69, colors: [0x9BB8F5, 0xF5A3A3, 0xA8E6A1, 0xF9C784, 0xC3B1E1, 0xF6E58D], line: 0x9CA3AF },
    Theme { name: "Océano", root: 0x03045E, colors: [0x0077B6, 0x00B4D8, 0x0096C7, 0x48CAE4, 0x023E8A, 0x90E0EF], line: 0x5A7A9A },
    Theme { name: "Bosque", root: 0x1B4332, colors: [0x2D6A4F, 0x40916C, 0x52B788, 0x74C69D, 0x95D5B2, 0x081C15], line: 0x6B8F71 },
    Theme { name: "Atardecer", root: 0x370617, colors: [0xD00000, 0xE85D04, 0xFAA307, 0xDC2F02, 0x9D0208, 0xF48C06], line: 0x9A6B5A },
    Theme { name: "Grafito", root: 0x111111, colors: [0x3A3A3C, 0x48484A, 0x636366, 0x8E8E93, 0x2C2C2E, 0xAEAEB2], line: 0x8E8E93 },
    Theme { name: "Neón", root: 0x240046, colors: [0xF72585, 0x4361EE, 0x4CC9F0, 0x7209B7, 0x3A0CA3, 0xB5179E], line: 0x7B6F95 },
];

// ---------------------------------------------------------------------------------------------
// The diagram

/// One node: its text (lines split with ↩), its parent, and what the person set by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GNode {
    pub id: u32,
    pub text: String,
    pub parent: Option<u32>,
    pub shape: NodeShape,
    /// Its colour (None: the theme's).
    pub fill: Option<Rgba>,
    /// Its children hidden.
    pub collapsed: bool,
    /// Mind maps: the side of the central idea a main branch grows on (None: balanced).
    pub left: Option<bool>,
    /// Networks: where it was put by hand (the layout leaves it there).
    pub pin: Option<[f64; 2]>,
    /// The label of the line from its parent («Sí», «No»).
    pub label: String,
    /// The look of the line from its parent.
    pub look: LineLook,
    /// Moved by hand (trees and flows): how far it is from where the layout puts it, in diagram
    /// units. In trees what hangs from it goes along; its lines follow it.
    pub offset: Option<[f64; 2]>,
    /// Org charts and trees: an assistant or adviser («Reporte o asesoría»), beside its parent's
    /// line instead of in its children's row, joined by a dashed line.
    pub assist: bool,
    /// Its own fill (Draw's fills: gradients, patterns, textures...) instead of its colour.
    pub paint: Option<crate::model::Paint>,
    /// Its own box (width, height) instead of the one its text needs.
    pub size: Option<[f64; 2]>,
    /// Turned round its middle (degrees); its lines meet its turned outline.
    pub rotate: f64,
    /// Its own outline (Draw's stroke: colour, width, dashes...).
    pub stroke: Option<crate::model::StrokeStyle>,
    /// Its text's own type (as Form's text): family, size, bold, italic, colour and alignment
    /// (0 centre, 1 left, 2 right).
    pub font: Option<String>,
    pub font_size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: bool,
    pub ink: Option<Rgba>,
    pub align: u8,
    /// Gantt: the day it starts (from the project's first, 0) and how many days it lasts (None:
    /// after the one before it, three days), and how much of it is done (0..1).
    pub start: Option<f64>,
    pub days: Option<f64>,
    pub done: f64,
}

impl Default for GNode {
    fn default() -> Self {
        GNode {
            id: 0,
            text: String::new(),
            parent: None,
            shape: NodeShape::Auto,
            fill: None,
            collapsed: false,
            left: None,
            pin: None,
            label: String::new(),
            look: LineLook::default(),
            offset: None,
            assist: false,
            paint: None,
            size: None,
            rotate: 0.0,
            stroke: None,
            font: None,
            font_size: None,
            bold: None,
            italic: false,
            ink: None,
            align: 0,
            start: None,
            days: None,
            done: 0.0,
        }
    }
}

/// A line between two nodes besides a child's to its parent (flows, networks, cross links).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GLink {
    pub from: u32,
    pub to: u32,
    pub label: String,
    pub look: LineLook,
}

/// How a line's stroke goes: as the diagram says, solid, dashed or dotted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LineDash {
    #[default]
    Auto,
    Solid,
    Dashed,
    Dotted,
    DashDot,
    LongDash,
    SpacedDots,
    DashDotDot,
}

impl LineDash {
    /// The diagram's own, then Draw's dash styles in Draw's order (with Draw's names).
    pub const ALL: [LineDash; 8] = [LineDash::Auto, LineDash::Solid, LineDash::Dashed, LineDash::Dotted, LineDash::DashDot, LineDash::LongDash, LineDash::SpacedDots, LineDash::DashDotDot];
    pub fn name(self) -> &'static str {
        match self {
            LineDash::Auto => "Del diagrama",
            LineDash::Solid => "Continuo",
            LineDash::Dashed => "Guiones",
            LineDash::Dotted => "Puntos",
            LineDash::DashDot => "Guion y punto",
            LineDash::LongDash => "Guion largo",
            LineDash::SpacedDots => "Puntos espaciados",
            LineDash::DashDotDot => "Guion, dos puntos",
        }
    }
    /// Its dashes in line widths, as Draw's style of the same name (None: the diagram's).
    pub fn pattern(self) -> Option<&'static [f64]> {
        match self {
            LineDash::Auto => None,
            LineDash::Solid => Some(&[]),
            LineDash::Dashed => Some(&[4.0, 2.0]),
            LineDash::Dotted => Some(&[0.01, 2.0]),
            LineDash::DashDot => Some(&[5.0, 2.0, 0.01, 2.0]),
            LineDash::LongDash => Some(&[9.0, 3.0]),
            LineDash::SpacedDots => Some(&[0.01, 4.0]),
            LineDash::DashDotDot => Some(&[6.0, 2.0, 0.01, 2.0, 0.01, 2.0]),
        }
    }
}

/// One line's own look over the diagram's (Visio's, OmniGraffle's and LibreOffice's connector
/// options): its route, its two ends, its stroke, colour and width. None: the diagram's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LineLook {
    pub route: Option<LinkStyle>,
    pub start: Option<crate::model::ArrowHead>,
    pub end: Option<crate::model::ArrowHead>,
    pub dash: LineDash,
    pub color: Option<Rgba>,
    pub width: Option<f64>,
    /// A mark halfway along it (Draw's node markers): an arrowhead showing its way.
    pub mid: Option<crate::model::ArrowHead>,
    /// How large its arrowheads are at the end and at the start (as for a line this wide, in
    /// points), whatever the line's own width.
    pub head_size: Option<f64>,
    pub tail_size: Option<f64>,
}

impl LineLook {
    pub fn is_plain(&self) -> bool {
        *self == LineLook::default()
    }
    fn hash_into(&self, h: &mut impl Hasher) {
        (self.route, self.start, self.end, self.dash, self.mid).hash(h);
        (self.head_size.map(f64::to_bits), self.tail_size.map(f64::to_bits)).hash(h);
        self.color.map(|c| [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]).hash(h);
        self.width.map(f64::to_bits).hash(h);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagram {
    pub kind: DiagramKind,
    pub dir: Dir,
    /// The nodes; children keep the order they have here.
    pub nodes: Vec<GNode>,
    pub links: Vec<GLink>,
    /// Index into THEMES.
    pub theme: usize,
    /// Every node's shape (Auto: by kind and place).
    pub shape: NodeShape,
    pub links_as: LinkStyle,
    pub link_width: f64,
    pub arrows: bool,
    /// Between neighbours, and between levels (points).
    pub gap: f64,
    pub level_gap: f64,
    pub font: String,
    pub size: f64,
    /// The widest a node's text gets before it wraps (points).
    pub max_w: f64,
    pub next: u32,
    /// A colour scheme of the document over the theme (its first colour for the root).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<Rgba>,
    /// Gantt: the project's first day (AAAA-MM-DD; empty: days and weeks by number).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub day0: String,
    /// The layout, worked out from all the above (none until laid out; never saved).
    #[serde(skip)]
    pub laid: Option<Arc<Laid>>,
}

impl Default for Diagram {
    fn default() -> Self {
        Diagram::new(DiagramKind::MindMap)
    }
}

/// A laid-out node: its box, look and text lines (diagram units).
#[derive(Clone, Debug, PartialEq)]
pub struct LNode {
    pub id: u32,
    pub rect: Rect,
    pub shape: NodeShape,
    pub fill: Rgba,
    pub stroke: Rgba,
    pub ink: Rgba,
    /// The line under a «Subrayado» node, and its width.
    pub accent: Rgba,
    pub accent_w: f64,
    pub lines: Vec<TextLine>,
    pub depth: u32,
    /// Descendants hidden while it's folded.
    pub hidden: u32,
    /// The way its children grow (its fold badge sits on that side).
    pub out: Vec2,
    /// Its own fill (Draw's), over `fill`.
    pub paint: Option<crate::model::Paint>,
    /// Turned round its middle (degrees), its own outline, its type's family and alignment.
    pub rotate: f64,
    pub outline: Option<crate::model::StrokeStyle>,
    pub font: Option<String>,
    pub align: u8,
    /// Its own outline (a pyramid's level, a funnel's stage, a Venn's set) instead of its
    /// shape's in its box.
    pub path: Option<BezPath>,
    /// Where its text sits (None: in its box).
    pub text_rect: Option<Rect>,
    /// Entities: the first compartment (its name) filled with this colour.
    pub band: Option<Rgba>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub w: f64,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    /// Room above it, a rule across the node in that room (between compartments), set to the
    /// left whatever the node's alignment, and its own colour.
    pub pad: f64,
    pub rule: bool,
    pub left: bool,
    pub ink: Option<Rgba>,
}

impl TextLine {
    fn new(text: String, w: f64, size: f64, bold: bool, italic: bool) -> TextLine {
        TextLine { text, w, size, bold, italic, pad: 0.0, rule: false, left: false, ink: None }
    }
}

/// What a diagram draws besides its nodes and lines: a Gantt's grid and bars, an Ishikawa's
/// spine... (under the lines). One that belongs to a node picks it when clicked.
#[derive(Clone, Debug, PartialEq)]
pub struct Decor {
    pub path: BezPath,
    pub fill: Option<Rgba>,
    pub stroke: Option<(Rgba, f64)>,
    /// Its dashes (points; empty: solid).
    pub dash: Vec<f64>,
    pub node: Option<u32>,
}

impl Decor {
    pub fn fill(path: BezPath, c: Rgba) -> Decor {
        Decor { path, fill: Some(c), stroke: None, dash: vec![], node: None }
    }
    pub fn line(path: BezPath, c: Rgba, w: f64) -> Decor {
        Decor { path, fill: None, stroke: Some((c, w)), dash: vec![], node: None }
    }
}

/// A text of the diagram itself (a Gantt's days and weeks): its baseline's point, where it's
/// anchored along it (0 left, 0.5 middle, 1 right).
#[derive(Clone, Debug, PartialEq)]
pub struct DLabel {
    pub text: String,
    pub at: Point,
    pub size: f64,
    pub bold: bool,
    pub color: Rgba,
    pub align: f64,
}

/// A laid-out line between two nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct LEdge {
    pub from: u32,
    pub to: u32,
    pub path: BezPath,
    pub width: f64,
    pub color: Rgba,
    /// Its arrowhead: the tip and the way it points.
    pub arrow: Option<(Point, Vec2)>,
    pub dashed: bool,
    pub label: String,
    pub label_at: Point,
    /// Which of the diagram's links it is (None: a child's line to its parent).
    pub link: Option<usize>,
    /// The arrowhead at its end (at `arrow`) and at its start (at `tail`, pointing away).
    pub head: crate::model::ArrowHead,
    pub tail: Option<(Point, Vec2)>,
    pub tail_head: crate::model::ArrowHead,
    pub dotted: bool,
    /// Its own dashes (Draw's styles, in line widths) over `dashed` and `dotted`.
    pub pattern: Vec<f64>,
    /// A mark halfway along it: where and which way it points, and which.
    pub mid: Option<(Point, Vec2)>,
    pub mid_head: crate::model::ArrowHead,
    /// Its arrowheads' own sizes (0: as wide as the line says).
    pub head_w: f64,
    pub tail_w: f64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Laid {
    pub key: u64,
    pub bounds: Rect,
    pub nodes: Vec<LNode>,
    pub edges: Vec<LEdge>,
    /// Networks: every node's centre (the next layout starts from it).
    pub places: HashMap<u32, Point>,
    /// What it draws besides nodes and lines (under the lines), and its own texts (over all).
    pub decor: Vec<Decor>,
    pub labels: Vec<DLabel>,
}

impl Laid {
    pub fn node(&self, id: u32) -> Option<&LNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

impl Diagram {
    /// A new diagram of `kind` with its root.
    pub fn new(kind: DiagramKind) -> Diagram {
        let (gap, level_gap, size, max_w) = match kind {
            DiagramKind::MindMap => (10.0, 42.0, 13.0, 170.0),
            DiagramKind::OrgChart => (16.0, 38.0, 12.0, 150.0),
            DiagramKind::Flow => (28.0, 34.0, 12.0, 140.0),
            DiagramKind::Tree => (8.0, 40.0, 12.0, 170.0),
            DiagramKind::Radial => (12.0, 46.0, 12.0, 120.0),
            DiagramKind::Network => (24.0, 90.0, 12.0, 130.0),
            DiagramKind::Blocks => (26.0, 44.0, 12.0, 130.0),
            DiagramKind::Dfd => (30.0, 56.0, 11.5, 104.0),
            DiagramKind::Ishikawa => (12.0, 30.0, 11.0, 130.0),
            DiagramKind::Synoptic => (6.0, 34.0, 12.0, 190.0),
            DiagramKind::Pyramid | DiagramKind::Funnel => (4.0, 30.0, 13.0, 220.0),
            DiagramKind::Venn => (8.0, 30.0, 12.0, 120.0),
            DiagramKind::Er => (40.0, 64.0, 11.0, 190.0),
            DiagramKind::Uml => (34.0, 52.0, 11.0, 220.0),
            // A Gantt's level gap is a day's width, its gap the room round a row's text.
            DiagramKind::Gantt => (8.0, 22.0, 11.0, 220.0),
        };
        let mut d = Diagram {
            kind,
            dir: kind.default_dir(),
            nodes: vec![],
            links: vec![],
            theme: 0,
            shape: NodeShape::Auto,
            links_as: LinkStyle::Auto,
            link_width: 1.5,
            arrows: matches!(kind, DiagramKind::Flow | DiagramKind::Blocks | DiagramKind::Dfd),
            gap,
            level_gap,
            font: DEFAULT_FONT.into(),
            size,
            max_w,
            next: 1,
            colors: vec![],
            day0: String::new(),
            laid: None,
        };
        d.add_root(kind.new_text(true));
        d
    }

    /// Switches to another kind, keeping the nodes and links (its direction and spacing follow).
    pub fn set_kind(&mut self, kind: DiagramKind) {
        if kind == self.kind {
            return;
        }
        let fresh = Diagram::new(kind);
        self.kind = kind;
        self.dir = fresh.dir;
        self.gap = fresh.gap;
        self.level_gap = fresh.level_gap;
        self.max_w = fresh.max_w;
        self.arrows = fresh.arrows;
        // Nodes placed by hand only mean something in a network; moved ones go back to their
        // places in the new kind.
        for n in &mut self.nodes {
            n.offset = None;
            if !kind.free() {
                n.pin = None;
            }
        }
    }

    pub fn node(&self, id: u32) -> Option<&GNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: u32) -> Option<&mut GNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    fn exists(&self, id: u32) -> bool {
        self.nodes.iter().any(|n| n.id == id)
    }
    /// A node's children, in order.
    pub fn kids(&self, id: u32) -> Vec<u32> {
        self.nodes.iter().filter(|n| n.parent == Some(id)).map(|n| n.id).collect()
    }
    /// The nodes with no parent (the first is the diagram's root).
    pub fn roots(&self) -> Vec<u32> {
        self.nodes.iter().filter(|n| n.parent.is_none_or(|p| !self.exists(p))).map(|n| n.id).collect()
    }
    /// Whether `id` is `top` or hangs from it.
    pub fn is_under(&self, id: u32, top: u32) -> bool {
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(c) = cur {
            if c == top {
                return true;
            }
            cur = self.node(c).and_then(|n| n.parent);
            guard += 1;
            if guard > self.nodes.len() + 1 {
                break;
            }
        }
        false
    }
    pub fn depth(&self, id: u32) -> u32 {
        let mut d = 0;
        let mut cur = self.node(id).and_then(|n| n.parent);
        while let Some(c) = cur {
            d += 1;
            if d as usize > self.nodes.len() {
                break;
            }
            cur = self.node(c).and_then(|n| n.parent);
        }
        d
    }
    fn fresh_id(&mut self) -> u32 {
        let top = self.nodes.iter().map(|n| n.id).max().unwrap_or(0);
        self.next = self.next.max(top + 1);
        let id = self.next;
        self.next += 1;
        id
    }
    pub fn add_root(&mut self, text: &str) -> u32 {
        let id = self.fresh_id();
        self.nodes.push(GNode { id, text: text.into(), ..Default::default() });
        id
    }
    /// A new last child of `parent` (unfolded to show it).
    pub fn add_child(&mut self, parent: u32) -> u32 {
        let id = self.fresh_id();
        let text = self.kind.text_at(self.depth(parent) + 1).to_string();
        if let Some(p) = self.node_mut(parent) {
            p.collapsed = false;
        }
        // Placed after the parent's last descendant in the list (children keep their order).
        let at = self.nodes.iter().rposition(|n| n.id != parent && self.is_under(n.id, parent)).or_else(|| self.nodes.iter().position(|n| n.id == parent)).map(|i| i + 1).unwrap_or(self.nodes.len());
        self.nodes.insert(at, GNode { id, text, parent: Some(parent), ..Default::default() });
        id
    }
    /// A new assistant or adviser of `parent` (org charts and trees): beside its line, joined by
    /// a dashed line.
    pub fn add_assistant(&mut self, parent: u32) -> u32 {
        let id = self.add_child(parent);
        if let Some(n) = self.node_mut(id) {
            n.assist = true;
        }
        id
    }
    /// A new node right after `of`, with the same parent (a root gets a child instead).
    pub fn add_sibling(&mut self, of: u32) -> u32 {
        let Some(parent) = self.node(of).and_then(|n| n.parent) else { return self.add_child(of) };
        let id = self.fresh_id();
        let text = self.kind.text_at(self.depth(of)).to_string();
        let left = self.node(of).and_then(|n| n.left);
        let at = self.nodes.iter().position(|n| n.id == of).map(|i| i + 1).unwrap_or(self.nodes.len());
        self.nodes.insert(at, GNode { id, text, parent: Some(parent), left, ..Default::default() });
        id
    }
    /// Takes a node away: in trees with everything hanging from it; in flows and networks alone,
    /// its children passing to its parent. Its links go with it.
    pub fn remove(&mut self, id: u32) {
        let parent = self.node(id).and_then(|n| n.parent);
        let gone: HashSet<u32> = if self.kind.tree() { self.nodes.iter().filter(|n| self.is_under(n.id, id)).map(|n| n.id).collect() } else { [id].into_iter().collect() };
        if !self.kind.tree() {
            for n in &mut self.nodes {
                if n.parent == Some(id) {
                    n.parent = parent;
                }
            }
        }
        self.nodes.retain(|n| !gone.contains(&n.id));
        self.links.retain(|l| !gone.contains(&l.from) && !gone.contains(&l.to));
        if self.nodes.is_empty() {
            self.add_root(self.kind.new_text(true));
        }
    }
    /// Hangs `id` from `parent` (last of its children); refused when it would hang from itself.
    pub fn reparent(&mut self, id: u32, parent: Option<u32>) -> bool {
        if let Some(p) = parent {
            if self.is_under(p, id) || !self.exists(p) {
                return false;
            }
        }
        let Some(pos) = self.nodes.iter().position(|n| n.id == id) else { return false };
        let mut n = self.nodes.remove(pos);
        n.parent = parent;
        n.left = None;
        n.pin = None;
        n.offset = None;
        if let Some(p) = parent.and_then(|p| self.node_mut(p)) {
            p.collapsed = false;
        }
        let at = match parent {
            Some(p) => self.nodes.iter().rposition(|m| self.is_under(m.id, p)).map(|i| i + 1).unwrap_or(self.nodes.len()),
            None => self.nodes.len(),
        };
        self.nodes.insert(at.min(self.nodes.len()), n);
        // A link that now repeats the parent's line goes.
        if let Some(p) = parent {
            self.links.retain(|l| !(l.from == p && l.to == id));
        }
        true
    }
    /// Moves a node `delta` places among its siblings.
    pub fn move_among_siblings(&mut self, id: u32, delta: i32) -> bool {
        let Some(parent) = self.node(id).map(|n| n.parent) else { return false };
        let sibs: Vec<usize> = self.nodes.iter().enumerate().filter(|(_, n)| n.parent == parent).map(|(i, _)| i).collect();
        let Some(k) = sibs.iter().position(|i| self.nodes[*i].id == id) else { return false };
        let to = k as i32 + delta;
        if to < 0 || to as usize >= sibs.len() {
            return false;
        }
        self.nodes.swap(sibs[k], sibs[to as usize]);
        true
    }
    /// A link from one node to another: not to itself, not twice, not repeating a parent's line
    /// (a line back to the parent is a loop, which flows have). In a network, lines have no way.
    pub fn add_link(&mut self, from: u32, to: u32) -> bool {
        if from == to || !self.exists(from) || !self.exists(to) {
            return false;
        }
        let both_ways = self.kind == DiagramKind::Network;
        let parent_line = self.node(to).and_then(|n| n.parent) == Some(from) || (both_ways && self.node(from).and_then(|n| n.parent) == Some(to));
        if parent_line || self.links.iter().any(|l| (l.from == from && l.to == to) || (both_ways && l.from == to && l.to == from)) {
            return false;
        }
        self.links.push(GLink { from, to, label: String::new(), look: LineLook::default() });
        true
    }

    /// A number that changes with anything the layout depends on.
    pub fn content_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.kind, self.dir, self.theme, self.shape, self.links_as, self.arrows, &self.font, &self.day0).hash(&mut h);
        for c in &self.colors {
            [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()].hash(&mut h);
        }
        for v in [self.link_width, self.gap, self.level_gap, self.size, self.max_w] {
            v.to_bits().hash(&mut h);
        }
        for n in &self.nodes {
            (n.id, &n.text, n.parent, n.shape, n.collapsed, n.left, &n.label).hash(&mut h);
            n.look.hash_into(&mut h);
            n.fill.map(|c| [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]).hash(&mut h);
            n.pin.map(|p| [p[0].to_bits(), p[1].to_bits()]).hash(&mut h);
            n.offset.map(|p| [p[0].to_bits(), p[1].to_bits()]).hash(&mut h);
            n.assist.hash(&mut h);
            n.size.map(|p| [p[0].to_bits(), p[1].to_bits()]).hash(&mut h);
            (n.rotate.to_bits(), &n.font, n.font_size.map(f64::to_bits), n.bold, n.italic, n.align).hash(&mut h);
            n.ink.map(|c| [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]).hash(&mut h);
            (n.start.map(f64::to_bits), n.days.map(f64::to_bits), n.done.to_bits()).hash(&mut h);
            if let Some(s) = &n.stroke {
                format!("{s:?}").hash(&mut h);
            }
            if let Some(p) = &n.paint {
                format!("{p:?}").hash(&mut h);
            }
        }
        for l in &self.links {
            (l.from, l.to, &l.label).hash(&mut h);
            l.look.hash_into(&mut h);
        }
        h.finish()
    }
    /// The layout, when it is up to date.
    pub fn laid_now(&self) -> Option<&Arc<Laid>> {
        self.laid.as_ref().filter(|l| l.key == self.content_key())
    }
    /// Lays the diagram out again when it changed; true when it did.
    pub fn relayout(&mut self, fonts: &FontDb) -> bool {
        if self.laid_now().is_some() {
            return false;
        }
        let prev = self.laid.as_ref().map(|l| l.places.clone()).unwrap_or_default();
        self.laid = Some(Arc::new(layout_from(self, fonts, &prev)));
        true
    }
    /// Its box (diagram units): the layout's, or a small one before it is laid out.
    pub fn bounds(&self) -> Rect {
        self.laid.as_ref().map(|l| l.bounds).filter(|b| b.width() > 0.0).unwrap_or(Rect::new(-60.0, -20.0, 60.0, 20.0))
    }
}

// ---------------------------------------------------------------------------------------------
// Text, shapes and colours

struct Measure {
    regular: Option<Arc<FontData>>,
    bold: Option<Arc<FontData>>,
}

impl Measure {
    fn new(fonts: &FontDb, family: &str) -> Measure {
        Measure { regular: fonts.face(family, "Regular"), bold: fonts.face(family, "Bold") }
    }
    fn wrap(&self, text: &str, size: f64, max_w: f64, bold: bool) -> Vec<(String, f64)> {
        let f = if bold { self.bold.as_ref().or(self.regular.as_ref()) } else { self.regular.as_ref() };
        match f {
            Some(f) => crate::tables::wrap(f, text, size, max_w),
            None => text.split('\n').map(|l| (l.to_string(), l.chars().count() as f64 * size * 0.55)).collect(),
        }
    }
}

/// A node's text in lines: the central idea larger and bold; an org chart's first line (the
/// name) bold.
fn text_lines(m: &Measure, d: &Diagram, n: &GNode, depth: u32) -> Vec<TextLine> {
    let big = depth == 0 && matches!(d.kind, DiagramKind::MindMap | DiagramKind::Radial | DiagramKind::Synoptic);
    let size = n.font_size.unwrap_or(if big { d.size * 1.3 } else { d.size }).clamp(2.0, 400.0);
    let mut max_w = if big { d.max_w * 1.25 } else { d.max_w };
    // A box of its own: the text wraps inside it.
    if let Some(s) = n.size {
        max_w = (s[0] - size * 1.8).max(size * 2.0);
    }
    let text = if n.text.is_empty() { " " } else { n.text.as_str() };
    // Entities and classes: their name, then their compartments.
    if matches!(d.kind, DiagramKind::Er | DiagramKind::Uml) {
        return compartments(m, d, n, text, size, max_w);
    }
    let mut out = vec![];
    let (first, rest) = match text.split_once('\n') {
        Some((a, b)) => (a, Some(b)),
        None => (text, None),
    };
    let heads = match d.kind {
        DiagramKind::OrgChart => true,
        DiagramKind::Tree => depth == 0,
        DiagramKind::Synoptic | DiagramKind::Ishikawa | DiagramKind::Venn => depth <= 1,
        // A Gantt's phases (what has tasks under it) in bold.
        DiagramKind::Gantt => depth == 0 || d.nodes.iter().any(|k| k.parent == Some(n.id)),
        _ => false,
    };
    let first_bold = n.bold.unwrap_or(big || heads);
    for (t, w) in m.wrap(first, size, max_w, first_bold) {
        out.push(TextLine::new(t, w, size, first_bold, n.italic));
    }
    if let Some(rest) = rest {
        let small = if d.kind == DiagramKind::OrgChart && n.font_size.is_none() { size * 0.88 } else { size };
        let bold = n.bold.unwrap_or(false);
        for (t, w) in m.wrap(rest, small, max_w, bold) {
            out.push(TextLine::new(t, w, small, bold, n.italic));
        }
    }
    // A Gantt's names start at the left of their column.
    if d.kind == DiagramKind::Gantt {
        for l in &mut out {
            l.left = true;
        }
    }
    out
}

/// An entity's or a class's text: its name in bold, then its fields (an entity's; keys in bold,
/// foreign keys in italics) or its attributes and its methods (a class's: lines with brackets are
/// methods), each compartment under a rule and to the left.
fn compartments(m: &Measure, d: &Diagram, n: &GNode, text: &str, size: f64, max_w: f64) -> Vec<TextLine> {
    let mut parts = text.split('\n');
    let name = parts.next().filter(|s| !s.trim().is_empty()).unwrap_or(" ");
    let rest: Vec<&str> = parts.map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let mut out = vec![];
    let name_bold = n.bold.unwrap_or(true);
    for (t, w) in m.wrap(name.trim(), size, max_w, name_bold) {
        out.push(TextLine::new(t, w, size, name_bold, n.italic));
    }
    let (fields, methods): (Vec<&str>, Vec<&str>) = if d.kind == DiagramKind::Uml { rest.iter().partition(|l| !l.contains('(')) } else { (rest.clone(), vec![]) };
    let small = if n.font_size.is_none() { size * 0.92 } else { size };
    for group in [fields, methods] {
        for (k, line) in group.iter().enumerate() {
            let upper = line.to_uppercase();
            let key = d.kind == DiagramKind::Er && (upper.contains("PK") || line.starts_with('#'));
            let foreign = d.kind == DiagramKind::Er && upper.contains("FK");
            for (j, (t, w)) in m.wrap(line, small, max_w, key).into_iter().enumerate() {
                let mut l = TextLine::new(t, w, small, key, n.italic || foreign);
                l.left = true;
                if k == 0 && j == 0 {
                    l.rule = true;
                    l.pad = size * 0.6;
                }
                out.push(l);
            }
        }
    }
    out
}

pub fn line_h(l: &TextLine) -> f64 {
    l.size * 1.25
}

/// The box a shape needs round a text block `tw` × `th`.
fn shape_box(shape: NodeShape, tw: f64, th: f64, size: f64) -> (f64, f64) {
    let (px, py) = (size * 0.9, size * 0.55);
    let (bw, bh) = (tw + 2.0 * px, th + 2.0 * py);
    let (w, h) = match shape {
        NodeShape::Pill => (bw + bh * 0.3, bh),
        NodeShape::Ellipse => (bw * 1.28, bh * 1.3),
        NodeShape::Circle => {
            let r = (bw * 1.05).hypot(bh * 1.05);
            (r, r)
        }
        NodeShape::Diamond => (tw * 2.0 + px, th * 2.0 + py * 1.5),
        NodeShape::Parallelogram | NodeShape::Hexagon => (bw + bh * 0.7, bh),
        NodeShape::Document => (bw, bh * 1.2),
        NodeShape::Store => (bw + size * 1.6, bh),
        NodeShape::Underline => (tw + size * 0.5, th + size * 0.5),
        NodeShape::Plain => (tw + size * 0.4, th + size * 0.3),
        _ => (bw, bh),
    };
    if shape.open() {
        (w.max(size * 2.0), h)
    } else {
        (w.max(size * 3.5), h.max(size * 1.9))
    }
}

/// A shape's outline in a box.
pub fn shape_path(shape: NodeShape, r: Rect) -> BezPath {
    let (x0, y0, x1, y1) = (r.x0, r.y0, r.x1, r.y1);
    let (w, h) = (r.width(), r.height());
    let (cx, cy) = (r.center().x, r.center().y);
    let poly = |pts: &[(f64, f64)]| {
        let mut b = BezPath::new();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                b.move_to(*p);
            } else {
                b.line_to(*p);
            }
        }
        b.close_path();
        b
    };
    match shape {
        NodeShape::Rect => kurbo::RoundedRect::from_rect(r, 2.0).to_path(0.1),
        NodeShape::Pill => kurbo::RoundedRect::from_rect(r, h / 2.0).to_path(0.1),
        NodeShape::Ellipse | NodeShape::Circle => kurbo::Ellipse::from_rect(r).to_path(0.05),
        NodeShape::Diamond => poly(&[(cx, y0), (x1, cy), (cx, y1), (x0, cy)]),
        NodeShape::Parallelogram => {
            let s = (h * 0.32).min(w * 0.3);
            poly(&[(x0 + s, y0), (x1, y0), (x1 - s, y1), (x0, y1)])
        }
        NodeShape::Hexagon => {
            let s = (h * 0.35).min(w * 0.3);
            poly(&[(x0 + s, y0), (x1 - s, y0), (x1, cy), (x1 - s, y1), (x0 + s, y1), (x0, cy)])
        }
        NodeShape::Document => {
            let wave = h * 0.12;
            let mut b = BezPath::new();
            b.move_to((x0, y0));
            b.line_to((x1, y0));
            b.line_to((x1, y1 - wave));
            b.curve_to((x1 - w * 0.25, y1 - wave * 2.6), (x0 + w * 0.45, y1 + wave * 1.4), (x0, y1 - wave * 0.6));
            b.close_path();
            b
        }
        NodeShape::Underline => {
            let mut b = BezPath::new();
            b.move_to((x0, y1));
            b.line_to((x1, y1));
            b
        }
        NodeShape::Plain => BezPath::new(),
        NodeShape::Store => {
            // Open on the right (its fill closes it), a line apart for its number on the left.
            let s = (h * 0.55).min(w * 0.25);
            let mut b = BezPath::new();
            b.move_to((x1, y0));
            b.line_to((x0, y0));
            b.line_to((x0, y1));
            b.line_to((x1, y1));
            b.move_to((x0 + s, y0));
            b.line_to((x0 + s, y1));
            b
        }
        _ => kurbo::RoundedRect::from_rect(r, (h * 0.28).min(9.0)).to_path(0.1),
    }
}

fn hex(c: u32) -> Rgba {
    Rgba::hex(c)
}

fn luminance(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn darker(c: Rgba, k: f32) -> Rgba {
    Rgba { r: c.r * (1.0 - k), g: c.g * (1.0 - k), b: c.b * (1.0 - k), a: c.a }
}

const INK: u32 = 0x1D1D1F;

// ---------------------------------------------------------------------------------------------
// Layout

/// What every layout starts from: the visible nodes, their children, sizes, depths and branches.
struct Work<'a> {
    d: &'a Diagram,
    vis: Vec<u32>,
    kids: HashMap<u32, Vec<u32>>,
    size: HashMap<u32, (f64, f64)>,
    depth: HashMap<u32, u32>,
    branch: HashMap<u32, usize>,
    hidden: HashMap<u32, u32>,
    lines: HashMap<u32, Vec<TextLine>>,
    shape: HashMap<u32, NodeShape>,
    roots: Vec<u32>,
    /// Org charts and trees: each parent's assistants (out of `kids`).
    assist: HashMap<u32, Vec<u32>>,
}

impl<'a> Work<'a> {
    fn new(d: &'a Diagram, m: &Measure, fonts: &FontDb) -> Work<'a> {
        let roots = d.roots();
        let mut vis = vec![];
        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut depth = HashMap::new();
        let mut branch = HashMap::new();
        let mut hidden = HashMap::new();
        let mut assist: HashMap<u32, Vec<u32>> = HashMap::new();
        let all_kids: HashMap<u32, Vec<u32>> = {
            let mut m: HashMap<u32, Vec<u32>> = HashMap::new();
            for n in &d.nodes {
                if let Some(p) = n.parent.filter(|p| d.exists(*p)) {
                    m.entry(p).or_default().push(n.id);
                }
            }
            m
        };
        fn count(id: u32, all: &HashMap<u32, Vec<u32>>, guard: usize) -> u32 {
            if guard == 0 {
                return 0;
            }
            all.get(&id).map(|k| k.iter().map(|c| 1 + count(*c, all, guard - 1)).sum()).unwrap_or(0)
        }
        // Depth first from the roots: a folded node's children stay out.
        let mut stack: Vec<(u32, u32, usize)> = roots.iter().enumerate().rev().map(|(i, r)| (*r, 0, i)).collect();
        let mut seen = HashSet::new();
        while let Some((id, dp, br)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            vis.push(id);
            depth.insert(id, dp);
            branch.insert(id, br);
            let Some(n) = d.node(id) else { continue };
            let ks = all_kids.get(&id).cloned().unwrap_or_default();
            if n.collapsed && !ks.is_empty() {
                hidden.insert(id, count(id, &all_kids, d.nodes.len()));
                kids.insert(id, vec![]);
                continue;
            }
            // Org charts and trees: assistants hang beside their parent's line, out of its
            // children's row.
            if matches!(d.kind, DiagramKind::OrgChart | DiagramKind::Tree) {
                let (side, row): (Vec<u32>, Vec<u32>) = ks.iter().partition(|c| d.node(**c).is_some_and(|m| m.assist));
                if !side.is_empty() {
                    assist.insert(id, side);
                }
                kids.insert(id, row);
            } else {
                kids.insert(id, ks.clone());
            }
            for (i, c) in ks.iter().enumerate().rev() {
                let b = if dp == 0 { i } else { br };
                stack.push((*c, dp + 1, b));
            }
        }
        let mut w = Work { d, vis, kids, size: HashMap::new(), depth, branch, hidden, lines: HashMap::new(), shape: HashMap::new(), roots, assist };
        // Flows: a node nothing leads to starts it; one that leads nowhere ends it.
        let has_out: HashSet<u32> = d.nodes.iter().filter_map(|n| n.parent).chain(d.links.iter().map(|l| l.from)).collect();
        let led_to: HashSet<u32> = d.nodes.iter().filter(|n| n.parent.is_some()).map(|n| n.id).chain(d.links.iter().map(|l| l.to)).collect();
        for id in w.vis.clone() {
            let Some(n) = d.node(id) else { continue };
            let dp = w.depth[&id];
            let shape = resolve_shape(d, n, dp, has_out.contains(&id), !led_to.contains(&id));
            // Its own type measures its text.
            let own = n.font.as_ref().map(|f| Measure::new(fonts, f));
            let lines = text_lines(own.as_ref().unwrap_or(m), d, n, dp);
            let tw = lines.iter().map(|l| l.w).fold(0.0, f64::max);
            let th: f64 = lines.iter().map(|l| line_h(l) + l.pad).sum();
            let s = lines.first().map(|l| l.size).unwrap_or(d.size);
            // A box of its own size, else the one its text needs.
            let size = match n.size {
                Some(b) => (b[0].clamp(6.0, 4000.0), b[1].clamp(6.0, 4000.0)),
                None => shape_box(shape, tw, th, s),
            };
            w.size.insert(id, size);
            w.lines.insert(id, lines);
            w.shape.insert(id, shape);
        }
        w
    }
    fn kids_of(&self, id: u32) -> &[u32] {
        self.kids.get(&id).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

fn resolve_shape(d: &Diagram, n: &GNode, depth: u32, has_out: bool, source: bool) -> NodeShape {
    if n.shape != NodeShape::Auto {
        return n.shape;
    }
    if d.shape != NodeShape::Auto {
        return d.shape;
    }
    match d.kind {
        DiagramKind::MindMap => match depth {
            0 => NodeShape::RoundRect,
            1 => NodeShape::Pill,
            _ => NodeShape::Underline,
        },
        DiagramKind::OrgChart | DiagramKind::Tree => NodeShape::RoundRect,
        DiagramKind::Flow => {
            if n.text.trim_end().ends_with('?') {
                NodeShape::Diamond
            } else if source || !has_out {
                NodeShape::Pill
            } else {
                NodeShape::Rect
            }
        }
        DiagramKind::Radial => {
            if depth == 0 {
                NodeShape::Circle
            } else {
                NodeShape::Pill
            }
        }
        DiagramKind::Network => NodeShape::Pill,
        DiagramKind::Blocks | DiagramKind::Er | DiagramKind::Uml | DiagramKind::Pyramid | DiagramKind::Funnel => NodeShape::Rect,
        DiagramKind::Dfd => {
            // A data store by its number (D1, D2...) or its name; a process by what it does (a
            // verb, «Facturar», or a number, «1. Validar»); an outside entity otherwise.
            let t = n.text.trim().to_lowercase();
            let numbered = t.starts_with('d') && t.chars().nth(1).is_some_and(|c| c.is_ascii_digit());
            let first = t.split_whitespace().next().unwrap_or("");
            let word = first.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')');
            let verb = word.chars().count() > 3 && ["ar", "er", "ir", "ír"].iter().any(|e| word.ends_with(e));
            let process = verb || first.chars().next().is_some_and(|c| c.is_ascii_digit());
            if numbered || ["base de datos", "archivo", "almacén de", "registro de"].iter().any(|k| t.contains(k)) {
                NodeShape::Store
            } else if process {
                NodeShape::Circle
            } else {
                let _ = (source, has_out);
                NodeShape::Rect
            }
        }
        DiagramKind::Ishikawa => match depth {
            0 => NodeShape::Rect,
            1 => NodeShape::RoundRect,
            _ => NodeShape::Plain,
        },
        DiagramKind::Venn => {
            if depth == 1 {
                NodeShape::Circle
            } else {
                NodeShape::Plain
            }
        }
        DiagramKind::Synoptic | DiagramKind::Gantt => NodeShape::Plain,
    }
}

fn links_style(d: &Diagram) -> LinkStyle {
    match d.links_as {
        LinkStyle::Auto => match d.kind {
            DiagramKind::MindMap | DiagramKind::Radial | DiagramKind::Dfd => LinkStyle::Curved,
            DiagramKind::OrgChart | DiagramKind::Flow | DiagramKind::Tree | DiagramKind::Blocks | DiagramKind::Er | DiagramKind::Uml | DiagramKind::Gantt => LinkStyle::Elbow,
            DiagramKind::Network | DiagramKind::Ishikawa | DiagramKind::Synoptic | DiagramKind::Pyramid | DiagramKind::Funnel | DiagramKind::Venn => LinkStyle::Straight,
        },
        s => s,
    }
}

/// A point in a tree's own frame (across, along) on the page.
fn map_pt(dir: Dir, c: f64, m: f64) -> Point {
    match dir {
        Dir::Down => Point::new(c, m),
        Dir::Up => Point::new(c, -m),
        Dir::Right => Point::new(m, c),
        Dir::Left => Point::new(-m, c),
    }
}

/// The box (c0..c1 across, m0..m1 along) on the page.
fn map_rect(dir: Dir, c0: f64, m0: f64, c1: f64, m1: f64) -> Rect {
    let (a, b) = (map_pt(dir, c0, m0), map_pt(dir, c1, m1));
    Rect::from_points(a, b)
}

/// The tidy layout of the subtree under `v`: each child's place across, relative to its parent
/// (in `rel`), and the subtree's outline level by level (from `v`'s own level).
fn tidy(v: u32, w: &Work, across: &dyn Fn(u32) -> f64, gap: f64, rel: &mut HashMap<u32, f64>) -> Vec<(f64, f64)> {
    let half = across(v) / 2.0;
    let kids = w.kids_of(v).to_vec();
    if kids.is_empty() {
        return vec![(-half, half)];
    }
    let mut acc: Vec<(f64, f64)> = vec![];
    let mut offs: Vec<(u32, f64)> = vec![];
    for c in kids {
        let sub = tidy(c, w, across, gap, rel);
        let s = if offs.is_empty() {
            0.0
        } else {
            let mut s = f64::MIN;
            for (i, (lo, _)) in sub.iter().enumerate() {
                if let Some((_, hi)) = acc.get(i) {
                    s = s.max(hi + gap - lo);
                }
            }
            if s == f64::MIN {
                0.0
            } else {
                s
            }
        };
        for (i, (lo, hi)) in sub.iter().enumerate() {
            let (lo, hi) = (lo + s, hi + s);
            match acc.get_mut(i) {
                Some(a) => {
                    a.0 = a.0.min(lo);
                    a.1 = a.1.max(hi);
                }
                None => acc.push((lo, hi)),
            }
        }
        offs.push((c, s));
    }
    let mid = (offs.first().map(|o| o.1).unwrap_or(0.0) + offs.last().map(|o| o.1).unwrap_or(0.0)) / 2.0;
    for (c, s) in &offs {
        rel.insert(*c, s - mid);
    }
    let mut contour = vec![(-half, half)];
    contour.extend(acc.into_iter().map(|(lo, hi)| (lo - mid, hi - mid)));
    contour
}

/// Places a forest side by side across, every subtree tidy; returns each node's place across.
fn forest(roots: &[u32], w: &Work, across: &dyn Fn(u32) -> f64, gap: f64, spread: f64) -> HashMap<u32, f64> {
    let mut rel = HashMap::new();
    let mut acc: Vec<(f64, f64)> = vec![];
    let mut tops: Vec<(u32, f64)> = vec![];
    for r in roots {
        let sub = tidy(*r, w, across, gap, &mut rel);
        let s = if tops.is_empty() {
            0.0
        } else {
            let mut s = f64::MIN;
            for (i, (lo, _)) in sub.iter().enumerate() {
                if let Some((_, hi)) = acc.get(i) {
                    s = s.max(hi + spread - lo);
                }
            }
            if s == f64::MIN {
                0.0
            } else {
                s
            }
        };
        for (i, (lo, hi)) in sub.iter().enumerate() {
            match acc.get_mut(i) {
                Some(a) => {
                    a.0 = a.0.min(lo + s);
                    a.1 = a.1.max(hi + s);
                }
                None => acc.push((lo + s, hi + s)),
            }
        }
        tops.push((*r, s));
    }
    let mut pos = HashMap::new();
    let mut stack: Vec<(u32, f64)> = tops;
    while let Some((id, at)) = stack.pop() {
        pos.insert(id, at);
        for c in w.kids_of(id) {
            stack.push((*c, at + rel.get(c).copied().unwrap_or(0.0)));
        }
    }
    pos
}

/// An edge between two points: right angles, a curve or a straight line, leaving and arriving
/// along `axis` (the way the tree grows).
fn route(style: LinkStyle, a: Point, b: Point, axis: Vec2, mid: Option<f64>) -> BezPath {
    let mut p = BezPath::new();
    p.move_to(a);
    match style {
        LinkStyle::Elbow => {
            if axis.y.abs() > axis.x.abs() {
                let m = mid.unwrap_or((a.y + b.y) / 2.0);
                p.line_to((a.x, m));
                p.line_to((b.x, m));
            } else {
                let m = mid.unwrap_or((a.x + b.x) / 2.0);
                p.line_to((m, a.y));
                p.line_to((m, b.y));
            }
            p.line_to(b);
        }
        LinkStyle::Curved | LinkStyle::Auto => {
            let along = (b - a).dot(axis).abs() * 0.5;
            p.curve_to(a + axis * along, b - axis * along, b);
        }
        LinkStyle::Straight => p.line_to(b),
    }
    p
}

/// Where the line from a node's centre towards `to` leaves its outline.
fn boundary(r: Rect, shape: NodeShape, to: Point) -> Point {
    let c = r.center();
    let v = to - c;
    if v.hypot() < 1e-9 {
        return c;
    }
    let (hw, hh) = (r.width() / 2.0, r.height() / 2.0);
    match shape {
        NodeShape::Ellipse | NodeShape::Circle => {
            let t = 1.0 / ((v.x / hw.max(1e-9)).powi(2) + (v.y / hh.max(1e-9)).powi(2)).sqrt();
            c + v * t
        }
        NodeShape::Diamond => {
            let t = 1.0 / (v.x.abs() / hw.max(1e-9) + v.y.abs() / hh.max(1e-9));
            c + v * t
        }
        _ => {
            let t = (hw / v.x.abs().max(1e-9)).min(hh / v.y.abs().max(1e-9));
            c + v * t
        }
    }
}

/// The point halfway along a path.
fn halfway(p: &BezPath) -> Point {
    let segs: Vec<kurbo::PathSeg> = p.segments().collect();
    let lens: Vec<f64> = segs.iter().map(|s| kurbo::ParamCurveArclen::arclen(s, 0.1)).collect();
    let total: f64 = lens.iter().sum();
    let mut left = total / 2.0;
    for (s, l) in segs.iter().zip(&lens) {
        if left <= *l {
            let t = if *l > 0.0 { left / l } else { 0.0 };
            return s.eval(t);
        }
        left -= l;
    }
    segs.last().map(|s| s.eval(1.0)).unwrap_or(Point::ZERO)
}

/// A line given its own look: routed again when it asks for another route, its ends, its
/// stroke, colour and width.
fn apply_look(e: &mut LEdge, look: &LineLook, rects: &HashMap<u32, Rect>, shapes: &HashMap<u32, NodeShape>) {
    if let (Some(style), Some(ra), Some(rb)) = (look.route, rects.get(&e.from), rects.get(&e.to)) {
        let (sa, sb) = (shapes.get(&e.from).copied().unwrap_or_default(), shapes.get(&e.to).copied().unwrap_or_default());
        let (a, b) = (boundary(*ra, sa, rb.center()), boundary(*rb, sb, ra.center()));
        let v = b - a;
        let axis = if v.y.abs() >= v.x.abs() { Vec2::new(0.0, v.y.signum()) } else { Vec2::new(v.x.signum(), 0.0) };
        // An elbow leaves and arrives square to the sides it joins.
        let (a, b) = if style == LinkStyle::Elbow {
            if axis.y != 0.0 {
                (Point::new(ra.center().x, if v.y > 0.0 { ra.y1 } else { ra.y0 }), Point::new(rb.center().x, if v.y > 0.0 { rb.y0 } else { rb.y1 }))
            } else {
                (Point::new(if v.x > 0.0 { ra.x1 } else { ra.x0 }, ra.center().y), Point::new(if v.x > 0.0 { rb.x0 } else { rb.x1 }, rb.center().y))
            }
        } else {
            (a, b)
        };
        e.path = route(style, a, b, axis, None);
        e.label_at = halfway(&e.path);
    }
    if let Some(c) = look.color {
        e.color = c;
    }
    if let Some(w) = look.width {
        e.width = w.clamp(0.25, 24.0);
    }
    match look.dash {
        LineDash::Auto => {}
        LineDash::Solid => {
            e.dashed = false;
            e.dotted = false;
        }
        LineDash::Dashed => e.dashed = true,
        LineDash::Dotted => {
            e.dashed = false;
            e.dotted = true;
        }
        other => {
            e.dashed = false;
            e.dotted = false;
            e.pattern = other.pattern().unwrap_or(&[]).to_vec();
        }
    }
    e.head_w = look.head_size.unwrap_or(0.0);
    e.tail_w = look.tail_size.unwrap_or(0.0);
    e.mid_head = look.mid.unwrap_or(crate::model::ArrowHead::None);
    e.mid = if e.mid_head == crate::model::ArrowHead::None { None } else { midway(&e.path) };
    let end = look.end.unwrap_or(if e.arrow.is_some() { crate::model::ArrowHead::Triangle } else { crate::model::ArrowHead::None });
    e.head = end;
    e.arrow = if end == crate::model::ArrowHead::None { None } else { arrival(&e.path) };
    e.tail_head = look.start.unwrap_or(crate::model::ArrowHead::None);
    e.tail = if e.tail_head == crate::model::ArrowHead::None { None } else { departure(&e.path) };
}

/// The way a path leaves its start, pointing back out of it (for an arrowhead there).
fn departure(p: &BezPath) -> Option<(Point, Vec2)> {
    let first = p.segments().next()?;
    let start = first.eval(0.0);
    let after = match first {
        kurbo::PathSeg::Line(l) => l.p1,
        kurbo::PathSeg::Quad(q) => q.p1,
        kurbo::PathSeg::Cubic(c) => {
            if c.p1.distance(c.p0) > 1e-6 {
                c.p1
            } else {
                c.p2
            }
        }
    };
    let v = start - after;
    (v.hypot() > 1e-9).then(|| (start, v / v.hypot()))
}

/// A path starting `back` after its start (where an arrowhead covers it).
fn trim_start(p: &BezPath, tip: Point, dir: Vec2, back: f64) -> BezPath {
    let mut out = BezPath::new();
    for (i, el) in p.elements().iter().enumerate() {
        match (i, el) {
            (0, kurbo::PathEl::MoveTo(_)) => out.move_to(tip - dir * back * 0.8),
            _ => out.push(*el),
        }
    }
    out
}

/// The way a path arrives at its end.
fn arrival(p: &BezPath) -> Option<(Point, Vec2)> {
    let last = p.segments().last()?;
    let end = last.eval(1.0);
    let before = match last {
        kurbo::PathSeg::Line(l) => l.p0,
        kurbo::PathSeg::Quad(q) => q.p1,
        kurbo::PathSeg::Cubic(c) => {
            if c.p2.distance(c.p3) > 1e-6 {
                c.p2
            } else {
                c.p1
            }
        }
    };
    let v = end - before;
    (v.hypot() > 1e-9).then(|| (end, v / v.hypot()))
}

/// Lays out a diagram (nothing kept from before but a network's places).
pub fn layout(d: &Diagram, fonts: &FontDb) -> Laid {
    layout_from(d, fonts, &HashMap::new())
}

fn layout_from(d: &Diagram, fonts: &FontDb, prev: &HashMap<u32, Point>) -> Laid {
    let m = Measure::new(fonts, &d.font);
    let w = Work::new(d, &m, fonts);
    let mut rects: HashMap<u32, Rect> = HashMap::new();
    let mut edges: Vec<LEdge> = vec![];
    let mut outs: HashMap<u32, Vec2> = HashMap::new();
    let mut places: HashMap<u32, Point> = HashMap::new();
    let style = links_style(d);
    let theme = &theme_of(d);
    let mut ex = kinds::Extra::default();
    match d.kind {
        DiagramKind::MindMap => mind_map(&w, &mut rects, &mut outs),
        DiagramKind::OrgChart | DiagramKind::Tree | DiagramKind::Uml => tree(&w, d.dir, &mut rects, &mut outs),
        DiagramKind::Synoptic => tree(&w, Dir::Right, &mut rects, &mut outs),
        DiagramKind::Radial => radial(&w, &mut rects, &mut outs),
        DiagramKind::Flow | DiagramKind::Blocks | DiagramKind::Dfd | DiagramKind::Er => flow(&w, d.dir, style, &mut rects, &mut edges, &mut outs),
        DiagramKind::Network => network(&w, prev, &mut rects, &mut places, &mut outs),
        DiagramKind::Ishikawa => kinds::ishikawa(&w, &mut rects, &mut outs, &mut ex),
        DiagramKind::Pyramid | DiagramKind::Funnel => kinds::levels(&w, d.kind == DiagramKind::Funnel, &mut rects, &mut outs, &mut ex),
        DiagramKind::Venn => kinds::venn(&w, &mut rects, &mut outs, &mut ex),
        DiagramKind::Gantt => kinds::gantt(&w, theme, &mut rects, &mut edges, &mut outs, &mut ex),
    }
    // Nodes moved by hand go where they were put; a flow's lines to them follow.
    let moved = apply_offsets(d, &w, &mut rects, &mut ex);
    if !moved.is_empty() {
        for e in &mut edges {
            if e.from == e.to || !(moved.contains(&e.from) || moved.contains(&e.to)) {
                continue;
            }
            if let (Some(ra), Some(rb)) = (rects.get(&e.from).copied(), rects.get(&e.to).copied()) {
                let (sa, sb) = (w.shape.get(&e.from).copied().unwrap_or_default(), w.shape.get(&e.to).copied().unwrap_or_default());
                e.path = free_route(ra, sa, rb, sb, style);
                e.label_at = halfway(&e.path);
                if e.arrow.is_some() {
                    e.arrow = arrival(&e.path);
                }
            }
        }
    }
    // The nodes' look.
    let order: HashMap<u32, usize> = w.vis.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let base = |id: u32| -> Rgba {
        let dp = w.depth.get(&id).copied().unwrap_or(0);
        let br = w.branch.get(&id).copied().unwrap_or(0);
        match d.kind {
            DiagramKind::Blocks | DiagramKind::Er | DiagramKind::Uml => hex(theme.colors[(dp as usize) % 6]),
            DiagramKind::Dfd => hex(match w.shape.get(&id) {
                Some(NodeShape::Store) => theme.colors[2],
                Some(NodeShape::Rect) => theme.colors[1],
                _ => theme.colors[0],
            }),
            DiagramKind::Ishikawa | DiagramKind::Venn | DiagramKind::Gantt => {
                if dp == 0 {
                    hex(theme.root)
                } else {
                    hex(theme.colors[br % 6])
                }
            }
            DiagramKind::Synoptic => {
                if dp == 0 {
                    hex(theme.root)
                } else {
                    hex(theme.colors[(dp as usize - 1) % 6])
                }
            }
            DiagramKind::Pyramid | DiagramKind::Funnel => hex(theme.colors[order.get(&id).copied().unwrap_or(0) % 6]),
            DiagramKind::MindMap | DiagramKind::Radial => {
                if dp == 0 {
                    hex(theme.root)
                } else {
                    hex(theme.colors[br % 6])
                }
            }
            DiagramKind::OrgChart | DiagramKind::Tree => {
                if dp == 0 {
                    hex(theme.root)
                } else {
                    hex(theme.colors[(dp as usize - 1) % 6])
                }
            }
            DiagramKind::Flow => hex(match w.shape.get(&id) {
                Some(NodeShape::Pill) => theme.colors[1],
                Some(NodeShape::Diamond) => theme.colors[2],
                Some(NodeShape::Parallelogram) => theme.colors[4],
                Some(NodeShape::Document) => theme.colors[5],
                Some(NodeShape::Hexagon) => theme.colors[3],
                _ => theme.colors[0],
            }),
            DiagramKind::Network => hex(theme.colors[(dp as usize) % 6]),
        }
    };
    // A main branch coloured by hand passes its colour to its lines and its underlined ideas.
    let branch_fill = |id: u32| -> Option<Rgba> {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let n = d.node(c)?;
            if n.fill.is_some() && w.depth.get(&c).copied().unwrap_or(0) >= 1 {
                return n.fill;
            }
            cur = n.parent;
        }
        None
    };
    // A turned node: drawn in its own box turned, its lines meeting the box round it.
    let drawn = rects.clone();
    let mut turned: HashSet<u32> = HashSet::new();
    for id in &w.vis {
        let Some(n) = d.node(*id) else { continue };
        if n.rotate.abs() > 0.01 {
            if let Some(r) = rects.get_mut(id) {
                *r = kurbo::Affine::rotate_about(n.rotate.to_radians(), r.center()).transform_rect_bbox(*r);
                turned.insert(*id);
            }
        }
    }
    if !turned.is_empty() {
        for e in &mut edges {
            if e.from == e.to || !(turned.contains(&e.from) || turned.contains(&e.to)) {
                continue;
            }
            if let (Some(ra), Some(rb)) = (rects.get(&e.from).copied(), rects.get(&e.to).copied()) {
                let (sa, sb) = (w.shape.get(&e.from).copied().unwrap_or_default(), w.shape.get(&e.to).copied().unwrap_or_default());
                e.path = free_route(ra, sa, rb, sb, style);
                e.label_at = halfway(&e.path);
                if e.arrow.is_some() {
                    e.arrow = arrival(&e.path);
                }
            }
        }
    }
    let mut nodes = vec![];
    for id in &w.vis {
        let Some(r) = drawn.get(id).copied() else { continue };
        let Some(n) = d.node(*id) else { continue };
        let shape = w.shape[id];
        let tree_colour = matches!(d.kind, DiagramKind::MindMap | DiagramKind::Radial).then(|| branch_fill(*id)).flatten();
        let colour = n.paint.as_ref().and_then(|p| p.main_color()).or(n.fill).or(tree_colour).unwrap_or_else(|| base(*id));
        let dp = w.depth[id];
        let on = |c: Rgba| if luminance(c) < 0.62 { Rgba::WHITE } else { hex(INK) };
        let (mut fill, ink) = if shape.open() { (Rgba::CLEAR, hex(INK)) } else { (colour, on(colour)) };
        let mut stroke = darker(colour, 0.22);
        let mut band = None;
        let mut lines = w.lines[id].clone();
        let ink = match d.kind {
            // An entity: its name on a band of its colour, its fields on a pale body.
            DiagramKind::Er if n.paint.is_none() => {
                fill = mix(colour, Rgba::WHITE, 0.9);
                band = Some(colour);
                stroke = darker(colour, 0.3);
                if let Some(first) = lines.first_mut() {
                    first.ink = Some(n.ink.unwrap_or(on(colour)));
                }
                hex(INK)
            }
            // A class: a pale box with dark lines.
            DiagramKind::Uml if n.paint.is_none() => {
                fill = mix(colour, Rgba::WHITE, 0.84);
                stroke = darker(colour, 0.35);
                hex(INK)
            }
            // A set: its colour seen through (where sets cross, their colours mix); its name
            // outside it.
            DiagramKind::Venn if dp == 1 => {
                fill = Rgba { a: 0.3 * fill.a.max(0.01), ..fill };
                stroke = darker(colour, 0.12);
                darker(colour, 0.45)
            }
            DiagramKind::Synoptic if dp <= 1 => darker(colour, if dp == 0 { 0.0 } else { 0.25 }),
            // A text set beside its shape (it didn't fit in it): dark, on the page.
            _ if ex.text_rects.get(id).is_some_and(|t| t.intersect(r).area() <= 0.0) => darker(colour, 0.45),
            _ => ink,
        };
        let ink = n.ink.unwrap_or(ink);
        let accent_w = d.link_width * match dp {
            0 | 1 => 2.4,
            2 => 1.6,
            _ => 1.2,
        };
        nodes.push(LNode {
            id: *id,
            rect: r,
            shape,
            fill,
            stroke,
            ink,
            accent: colour,
            accent_w,
            lines,
            depth: dp,
            hidden: w.hidden.get(id).copied().unwrap_or(0),
            out: outs.get(id).copied().unwrap_or(Vec2::new(1.0, 0.0)),
            paint: if shape.open() { None } else { n.paint.clone() },
            rotate: n.rotate,
            outline: n.stroke.clone(),
            font: n.font.clone(),
            align: n.align,
            path: ex.paths.get(id).cloned(),
            text_rect: ex.text_rects.get(id).copied(),
            band,
        });
    }
    // A Venn's sets under what's in them (picked last when clicked where they overlap).
    if d.kind == DiagramKind::Venn {
        nodes.sort_by_key(|n| n.depth != 1);
    }
    // Lines of their own: an Ishikawa's ribs and bones, a synoptic chart's braces.
    match d.kind {
        DiagramKind::Ishikawa => kinds::ishikawa_lines(d, &w, &rects, &ex.anchors, theme, &mut edges, &mut ex.decor),
        DiagramKind::Synoptic => kinds::braces(d, &w, &rects, theme, &mut edges),
        _ => {}
    }
    // The lines of trees: each child's to its parent.
    if matches!(d.kind, DiagramKind::MindMap | DiagramKind::OrgChart | DiagramKind::Tree | DiagramKind::Radial | DiagramKind::Network | DiagramKind::Uml) {
        for id in &w.vis {
            let Some(p) = d.node(*id).and_then(|n| n.parent) else { continue };
            let (Some(rp), Some(rc)) = (rects.get(&p).copied(), rects.get(id).copied()) else { continue };
            let (sp, sc) = (w.shape[&p], w.shape[id]);
            let dp = w.depth[id];
            let colour = match d.kind {
                DiagramKind::MindMap | DiagramKind::Radial => branch_fill(*id).unwrap_or_else(|| base(*id)),
                _ => hex(theme.line),
            };
            let width = match d.kind {
                DiagramKind::MindMap => d.link_width * if dp <= 1 { 2.4 } else if dp == 2 { 1.6 } else { 1.2 },
                _ => d.link_width,
            };
            let path = tree_line(d, &w, p, *id, rp, rc, sp, sc, style);
            let assistant = w.assist.get(&p).is_some_and(|l| l.contains(id)) || (d.node(*id).is_some_and(|n| n.assist) && d.kind.tree());
            let label = d.node(*id).map(|n| n.label.clone()).unwrap_or_default();
            let arrow = if d.arrows { arrival(&path) } else { None };
            let label_at = halfway(&path);
            edges.push(LEdge { from: p, to: *id, path, width, color: colour, arrow, dashed: assistant, label, label_at, link: None, head: crate::model::ArrowHead::Triangle, tail: None, tail_head: crate::model::ArrowHead::None, dotted: false, pattern: vec![], mid: None, mid_head: crate::model::ArrowHead::None, head_w: 0.0, tail_w: 0.0 });
        }
        // Links across the tree (dashed in mind maps, radial maps, org charts and trees).
        for (i, l) in d.links.iter().enumerate() {
            let (Some(ra), Some(rb)) = (rects.get(&l.from).copied(), rects.get(&l.to).copied()) else { continue };
            let (sa, sb) = (w.shape[&l.from], w.shape[&l.to]);
            let (a, b) = (boundary(ra, sa, rb.center()), boundary(rb, sb, ra.center()));
            let mut path = BezPath::new();
            path.move_to(a);
            if matches!(d.kind, DiagramKind::Network | DiagramKind::Uml) {
                path.line_to(b);
            } else {
                // A gentle arc beside the straight line.
                let mid = a.midpoint(b);
                let n = Vec2::new(-(b - a).y, (b - a).x) * 0.18;
                path.quad_to(mid + n, b);
            }
            let arrow = if d.arrows || d.kind != DiagramKind::Network { arrival(&path) } else { None };
            let dashed = !matches!(d.kind, DiagramKind::Network | DiagramKind::Uml);
            let label_at = halfway(&path);
            edges.push(LEdge { from: l.from, to: l.to, path, width: d.link_width, color: hex(theme.line), arrow, dashed, label: l.label.clone(), label_at, link: Some(i), head: crate::model::ArrowHead::Triangle, tail: None, tail_head: crate::model::ArrowHead::None, dotted: false, pattern: vec![], mid: None, mid_head: crate::model::ArrowHead::None, head_w: 0.0, tail_w: 0.0 });
        }
    }
    for e in &mut edges {
        let mut look = match e.link {
            Some(i) => d.links.get(i).map(|l| l.look),
            None => d.node(e.to).map(|n| n.look),
        }
        .unwrap_or_default();
        // The kind's own ends (a class's inheritance, an entity's cardinalities) unless the line
        // has its own.
        let (start, end) = kinds::default_heads(d.kind, e.link.is_some());
        look.start = look.start.or(start);
        look.end = look.end.or(end);
        apply_look(e, &look, &rects, &w.shape);
    }
    let mut bounds: Option<Rect> = None;
    let mut grow = |r: Rect| bounds = Some(bounds.map(|b| b.union(r)).unwrap_or(r));
    for dc in &ex.decor {
        let sw = dc.stroke.map(|s| s.1 / 2.0).unwrap_or(0.0);
        grow(dc.path.bounding_box().inflate(sw, sw));
    }
    for lb in &ex.labels {
        let wd = lb.text.chars().count() as f64 * lb.size * 0.58;
        grow(Rect::new(lb.at.x - lb.align * wd, lb.at.y - lb.size, lb.at.x + (1.0 - lb.align) * wd, lb.at.y + lb.size * 0.3));
    }
    for n in &nodes {
        // Out to the outline drawn round each node.
        grow(n.rect.inflate(0.5, 0.5));
        if let Some(t) = n.text_rect {
            grow(t);
        }
        if n.hidden > 0 {
            grow(Rect::from_center_size(fold_badge(n), (18.0, 18.0)));
        }
    }
    for e in &edges {
        grow(e.path.bounding_box().inflate(e.width / 2.0, e.width / 2.0));
        if !e.label.is_empty() {
            grow(Rect::from_center_size(e.label_at, (e.label.chars().count() as f64 * d.size * 0.6 + 12.0, d.size * 1.6)));
        }
    }
    // The diagram's box is its contents' edges (no margin round them).
    let bounds = bounds.unwrap_or(Rect::new(-60.0, -20.0, 60.0, 20.0));
    Laid { key: d.content_key(), bounds, nodes, edges, places, decor: ex.decor, labels: ex.labels }
}

/// A colour taken `t` of the way to another.
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

impl LEdge {
    /// A plain line from one node to another along `path` (its look comes after).
    fn new(from: u32, to: u32, path: BezPath, width: f64, color: Rgba) -> LEdge {
        let label_at = halfway(&path);
        LEdge {
            from,
            to,
            path,
            width,
            color,
            arrow: None,
            dashed: false,
            label: String::new(),
            label_at,
            link: None,
            head: crate::model::ArrowHead::Triangle,
            tail: None,
            tail_head: crate::model::ArrowHead::None,
            dotted: false,
            pattern: vec![],
            mid: None,
            mid_head: crate::model::ArrowHead::None,
            head_w: 0.0,
            tail_w: 0.0,
        }
    }
}

/// A child's line to its parent in a tree, mind map or radial map.
#[allow(clippy::too_many_arguments)]
fn tree_line(d: &Diagram, w: &Work, p: u32, c: u32, rp: Rect, rc: Rect, sp: NodeShape, sc: NodeShape, style: LinkStyle) -> BezPath {
    let moved = d.node(c).is_some_and(|n| n.offset.is_some());
    match d.kind {
        // A child moved over or under its parent: a line from side to side.
        DiagramKind::MindMap if rc.x0 < rp.x1 && rc.x1 > rp.x0 => free_route(rp, sp, rc, sc, style),
        DiagramKind::MindMap => {
            let right = rc.center().x >= rp.center().x;
            let s = if right { 1.0 } else { -1.0 };
            let dp = w.depth.get(&p).copied().unwrap_or(0);
            // From the parent's side (an underlined idea's line goes on from its underline's end)
            // to the child's (an underlined one is reached at its underline).
            let a = if sp == NodeShape::Underline {
                Point::new(if right { rp.x1 } else { rp.x0 }, rp.y1)
            } else if dp == 0 {
                Point::new(if right { rp.x1 - rp.width() * 0.08 } else { rp.x0 + rp.width() * 0.08 }, rp.center().y)
            } else {
                Point::new(if right { rp.x1 } else { rp.x0 }, rp.center().y)
            };
            let b = if sc == NodeShape::Underline { Point::new(if right { rc.x0 } else { rc.x1 }, rc.y1) } else { Point::new(if right { rc.x0 } else { rc.x1 }, rc.center().y) };
            route(style, a, b, Vec2::new(s, 0.0), None)
        }
        DiagramKind::Radial | DiagramKind::Network => {
            let (a, b) = (boundary(rp, sp, rc.center()), boundary(rc, sc, rp.center()));
            let v = b - a;
            let axis = if v.hypot() > 1e-9 { v / v.hypot() } else { Vec2::new(1.0, 0.0) };
            let st = if d.kind == DiagramKind::Network && d.links_as == LinkStyle::Auto { LinkStyle::Straight } else if style == LinkStyle::Elbow { LinkStyle::Curved } else { style };
            route(st, a, b, axis, None)
        }
        _ => {
            let dir = d.dir;
            // An assistant: a dashed line across from its parent's line.
            if w.assist.get(&p).is_some_and(|l| l.contains(&c)) {
                return if moved { free_route(rp, sp, rc, sc, style) } else { assistant_line(dir, rp, rc, !w.kids_of(p).is_empty()) };
            }
            // A child moved beside or behind its parent: a line from side to side.
            let ahead = match dir {
                Dir::Down => rc.y0 >= rp.y1 + 2.0,
                Dir::Up => rc.y1 <= rp.y0 - 2.0,
                Dir::Right => rc.x0 >= rp.x1 + 2.0,
                Dir::Left => rc.x1 <= rp.x0 - 2.0,
            };
            if !ahead {
                return free_route(rp, sp, rc, sc, style);
            }
            let (axis, a, b) = match dir {
                Dir::Down => (Vec2::new(0.0, 1.0), Point::new(rp.center().x, rp.y1), Point::new(rc.center().x, rc.y0)),
                Dir::Up => (Vec2::new(0.0, -1.0), Point::new(rp.center().x, rp.y0), Point::new(rc.center().x, rc.y1)),
                Dir::Right => (Vec2::new(1.0, 0.0), Point::new(rp.x1, rp.center().y), Point::new(rc.x0, rc.center().y)),
                Dir::Left => (Vec2::new(-1.0, 0.0), Point::new(rp.x0, rp.center().y), Point::new(rc.x1, rc.center().y)),
            };
            // Siblings share the bus halfway between the levels (one moved by hand has its own,
            // between it and its parent).
            let mid = match dir {
                Dir::Down => (rc.y0 - d.level_gap / 2.0).clamp(rp.y1, rc.y0),
                Dir::Up => (rc.y1 + d.level_gap / 2.0).clamp(rc.y1, rp.y0),
                Dir::Right => (rc.x0 - d.level_gap / 2.0).clamp(rp.x1, rc.x0),
                Dir::Left => (rc.x1 + d.level_gap / 2.0).clamp(rc.x1, rp.x0),
            };
            route(style, a, b, axis, Some(mid))
        }
    }
}

/// A line between two nodes wherever they are (one moved by hand): from the sides that face
/// each other, in the diagram's style.
fn free_route(ra: Rect, sa: NodeShape, rb: Rect, sb: NodeShape, style: LinkStyle) -> BezPath {
    let v = rb.center() - ra.center();
    let gx = (rb.x0 - ra.x1).max(ra.x0 - rb.x1);
    let gy = (rb.y0 - ra.y1).max(ra.y0 - rb.y1);
    let (a, b, axis) = if gy >= gx {
        let down = v.y >= 0.0;
        (Point::new(ra.center().x, if down { ra.y1 } else { ra.y0 }), Point::new(rb.center().x, if down { rb.y0 } else { rb.y1 }), Vec2::new(0.0, if down { 1.0 } else { -1.0 }))
    } else {
        let right = v.x >= 0.0;
        (Point::new(if right { ra.x1 } else { ra.x0 }, ra.center().y), Point::new(if right { rb.x0 } else { rb.x1 }, rb.center().y), Vec2::new(if right { 1.0 } else { -1.0 }, 0.0))
    };
    match style {
        LinkStyle::Straight => {
            let mut p = BezPath::new();
            p.move_to(boundary(ra, sa, rb.center()));
            p.line_to(boundary(rb, sb, ra.center()));
            p
        }
        s => route(s, a, b, axis, None),
    }
}

/// An assistant's line: across from its parent's line (down from the parent first when it has
/// no children's line to start from) to the assistant's side.
fn assistant_line(dir: Dir, rp: Rect, rc: Rect, has_kids: bool) -> BezPath {
    let mut p = BezPath::new();
    match dir {
        Dir::Down | Dir::Up => {
            let (x, y) = (rp.center().x, rc.center().y);
            let side = if rc.center().x >= x { rc.x0 } else { rc.x1 };
            if has_kids {
                p.move_to((x, y));
            } else {
                p.move_to((x, if dir == Dir::Down { rp.y1 } else { rp.y0 }));
                p.line_to((x, y));
            }
            p.line_to((side, y));
        }
        Dir::Right | Dir::Left => {
            let (x, y) = (rc.center().x, rp.center().y);
            let side = if rc.center().y >= y { rc.y0 } else { rc.y1 };
            if has_kids {
                p.move_to((x, y));
            } else {
                p.move_to((if dir == Dir::Right { rp.x1 } else { rp.x0 }, y));
                p.line_to((x, y));
            }
            p.line_to((x, side));
        }
    }
    p
}

/// Nodes moved by hand: each by its offset (in trees with everything under it, parents first so
/// offsets add up; in flows alone). Returns the nodes that moved.
fn apply_offsets(d: &Diagram, w: &Work, rects: &mut HashMap<u32, Rect>, ex: &mut kinds::Extra) -> HashSet<u32> {
    let mut moved = HashSet::new();
    // A network's nodes are pinned instead; a Gantt's go by their days.
    if matches!(d.kind, DiagramKind::Network | DiagramKind::Gantt) {
        return moved;
    }
    let whole = d.kind.tree();
    for id in &w.vis {
        let Some(off) = d.node(*id).and_then(|n| n.offset) else { continue };
        let v = Vec2::new(off[0], off[1]);
        if !(v.x.is_finite() && v.y.is_finite()) || v.hypot() < 1e-9 {
            continue;
        }
        // The first node moves alone (its lines follow); any other takes its branch along.
        let whole = whole && d.node(*id).is_some_and(|n| n.parent.is_some());
        let mut stack = vec![*id];
        while let Some(c) = stack.pop() {
            if let Some(r) = rects.get_mut(&c) {
                *r = *r + v;
                moved.insert(c);
            }
            if let Some(p) = ex.paths.get_mut(&c) {
                p.apply_affine(kurbo::Affine::translate(v));
            }
            if let Some(t) = ex.text_rects.get_mut(&c) {
                *t = *t + v;
            }
            if whole {
                stack.extend(w.kids_of(c).iter().copied());
                if let Some(a) = w.assist.get(&c) {
                    stack.extend(a.iter().copied());
                }
            }
        }
    }
    moved
}

/// The point halfway along a path and the way it goes there.
fn midway(p: &BezPath) -> Option<(Point, Vec2)> {
    let segs: Vec<kurbo::PathSeg> = p.segments().collect();
    let lens: Vec<f64> = segs.iter().map(|s| kurbo::ParamCurveArclen::arclen(s, 0.1)).collect();
    let total: f64 = lens.iter().sum();
    if total <= 1e-9 {
        return None;
    }
    let mut left = total / 2.0;
    for (s, l) in segs.iter().zip(&lens) {
        if left <= *l && *l > 0.0 {
            let t = left / l;
            let (t0, t1) = ((t - 0.02).max(0.0), (t + 0.02).min(1.0));
            let v = s.eval(t1) - s.eval(t0);
            return (v.hypot() > 1e-9).then(|| (s.eval(t), v / v.hypot()));
        }
        left -= l;
    }
    None
}

/// Org charts and trees: tidy trees by levels, growing along `dir`.
fn tree(w: &Work, dir: Dir, rects: &mut HashMap<u32, Rect>, outs: &mut HashMap<u32, Vec2>) {
    let d = w.d;
    let horizontal = dir.horizontal();
    let across = |id: u32| {
        let (sw, sh) = w.size[&id];
        if horizontal {
            sh
        } else {
            sw
        }
    };
    let along = |id: u32| {
        let (sw, sh) = w.size[&id];
        if horizontal {
            sw
        } else {
            sh
        }
    };
    let mut pos = forest(&w.roots, w, &across, d.gap, d.gap * 2.5);
    let assisting: HashSet<u32> = w.assist.values().flatten().copied().collect();
    // Each level as deep as its deepest node (assistants and what hangs from them aside).
    let mut level: Vec<f64> = vec![];
    for id in &w.vis {
        let dp = w.depth[id] as usize;
        if level.len() <= dp {
            level.resize(dp + 1, 0.0);
        }
        if pos.contains_key(id) {
            level[dp] = level[dp].max(along(*id));
        }
    }
    // Assistants sit in rows between their parent and its children (right, left, right...):
    // the next level moves on to make room for them.
    let row_of = |list: &[u32]| list.iter().map(|a| along(*a)).fold(0.0, f64::max);
    let mut extra: Vec<f64> = vec![0.0; level.len() + 1];
    for (p, list) in &w.assist {
        let dp = w.depth.get(p).copied().unwrap_or(0) as usize;
        let rows = list.len().div_ceil(2) as f64;
        let need = rows * (row_of(list) + d.gap * 0.6) + d.level_gap * 0.5;
        if dp < extra.len() {
            extra[dp] = extra[dp].max(need);
        }
    }
    let mut start = vec![0.0; level.len()];
    for i in 1..level.len() {
        start[i] = start[i - 1] + level[i - 1] + d.level_gap + extra[i - 1];
    }
    let mut along_at: HashMap<u32, f64> = HashMap::new();
    for p in &w.vis {
        let Some(list) = w.assist.get(p) else { continue };
        let Some(cp) = pos.get(p).copied() else { continue };
        let dp = w.depth.get(p).copied().unwrap_or(0) as usize;
        let p_end = along_at.get(p).map(|m| m + along(*p)).unwrap_or(start.get(dp).copied().unwrap_or(0.0) + level.get(dp).copied().unwrap_or(0.0));
        let tall = row_of(list);
        for (k, a) in list.iter().enumerate() {
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let ca = cp + side * (d.gap * 1.4 + across(*a) / 2.0);
            let m = p_end + d.level_gap * 0.45 + (k / 2) as f64 * (tall + d.gap * 0.6) + (tall - along(*a)) / 2.0;
            // What hangs from an assistant: a small tree under it.
            let sub = forest(&[*a], w, &across, d.gap, d.gap * 2.5);
            let c0 = sub.get(a).copied().unwrap_or(0.0);
            let deep = w.vis.iter().filter(|v| sub.contains_key(v)).map(|v| along(*v)).fold(0.0, f64::max);
            for (id, c) in sub {
                let steps = w.depth.get(&id).copied().unwrap_or(0).saturating_sub(w.depth.get(a).copied().unwrap_or(0)) as f64;
                pos.insert(id, c - c0 + ca);
                along_at.insert(id, m + steps * (deep + d.level_gap));
            }
        }
    }
    let _ = assisting;
    let out = map_pt(dir, 0.0, 1.0).to_vec2();
    for id in &w.vis {
        let c = pos.get(id).copied().unwrap_or(0.0);
        let m0 = along_at.get(id).copied().unwrap_or_else(|| start[w.depth[id] as usize]);
        let (cs, ms) = (across(*id), along(*id));
        rects.insert(*id, map_rect(dir, c - cs / 2.0, m0, c + cs / 2.0, m0 + ms));
        outs.insert(*id, out);
    }
}

/// Mind maps: the central idea in the middle and its main branches on both sides, each side a
/// tidy tree growing outwards in columns.
fn mind_map(w: &Work, rects: &mut HashMap<u32, Rect>, outs: &mut HashMap<u32, Vec2>) {
    let d = w.d;
    let Some(&root) = w.roots.first() else { return };
    let (rw, rh) = w.size[&root];
    rects.insert(root, Rect::new(-rw / 2.0, -rh / 2.0, rw / 2.0, rh / 2.0));
    outs.insert(root, Vec2::new(1.0, 0.0));
    // The main branches split by weight (their leaves), the first ones on the right; a branch
    // put on a side by hand stays there.
    fn leaves(id: u32, w: &Work) -> usize {
        let k = w.kids_of(id);
        if k.is_empty() {
            1
        } else {
            k.iter().map(|c| leaves(*c, w)).sum()
        }
    }
    let mains = w.kids_of(root).to_vec();
    let total: usize = mains.iter().map(|c| leaves(*c, w)).sum();
    let (mut right, mut left): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
    let mut weight = 0;
    for c in &mains {
        let side = d.node(*c).and_then(|n| n.left);
        let goes_left = match side {
            Some(l) => l,
            None => weight * 2 >= total && mains.len() > 1,
        };
        if goes_left {
            left.push(*c);
        } else {
            right.push(*c);
            weight += leaves(*c, w);
        }
    }
    // Clockwise: the left side reads from the bottom up.
    left.reverse();
    let across = |id: u32| w.size[&id].1;
    for (side, list) in [(1.0, right), (-1.0, left)] {
        if list.is_empty() {
            continue;
        }
        let pos = forest(&list, w, &across, d.gap, d.gap * 1.6);
        // Centred on the central idea.
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        let mut ids = vec![];
        let mut stack = list.clone();
        while let Some(id) = stack.pop() {
            ids.push(id);
            let c = pos.get(&id).copied().unwrap_or(0.0);
            lo = lo.min(c - across(id) / 2.0);
            hi = hi.max(c + across(id) / 2.0);
            stack.extend(w.kids_of(id).iter().copied());
        }
        let shift = -(lo + hi) / 2.0;
        // Columns: each depth as wide as its widest idea on this side.
        let mut col: Vec<f64> = vec![0.0];
        for id in &ids {
            let dp = w.depth[id] as usize;
            if col.len() <= dp {
                col.resize(dp + 1, 0.0);
            }
            col[dp] = col[dp].max(w.size[id].0);
        }
        let mut start = vec![0.0; col.len()];
        if start.len() > 1 {
            start[1] = rw / 2.0 + d.level_gap;
        }
        for i in 2..col.len() {
            start[i] = start[i - 1] + col[i - 1] + d.level_gap * 0.8;
        }
        for id in ids {
            let (sw, sh) = w.size[&id];
            let y = pos.get(&id).copied().unwrap_or(0.0) + shift;
            let x0 = start[w.depth[&id] as usize];
            let r = if side > 0.0 { Rect::new(x0, y - sh / 2.0, x0 + sw, y + sh / 2.0) } else { Rect::new(-x0 - sw, y - sh / 2.0, -x0, y + sh / 2.0) };
            rects.insert(id, r);
            outs.insert(id, Vec2::new(side, 0.0));
        }
    }
    // Other roots (ideas floating apart) below the map, each with its own branches.
    let mut y = rects.values().map(|r| r.y1).fold(0.0, f64::max) + d.level_gap;
    for r in w.roots.iter().skip(1) {
        let pos = forest(&[*r], w, &across, d.gap, d.gap);
        let mut lo = f64::MAX;
        let mut stack = vec![*r];
        while let Some(id) = stack.pop() {
            lo = lo.min(pos[&id] - w.size[&id].1 / 2.0);
            stack.extend(w.kids_of(id).iter().copied());
        }
        let mut bottom = y;
        let mut stack = vec![(*r, -rw / 2.0)];
        while let Some((id, x)) = stack.pop() {
            let (sw, sh) = w.size[&id];
            let cy = pos[&id] - lo + y;
            let rr = Rect::new(x, cy - sh / 2.0, x + sw, cy + sh / 2.0);
            bottom = bottom.max(rr.y1);
            rects.insert(id, rr);
            outs.insert(id, Vec2::new(1.0, 0.0));
            for c in w.kids_of(id) {
                stack.push((*c, x + sw + d.level_gap * 0.8));
            }
        }
        y = bottom + d.level_gap;
    }
}

/// Radial maps: rings round the centre, each branch a wedge as wide as its leaves.
fn radial(w: &Work, rects: &mut HashMap<u32, Rect>, outs: &mut HashMap<u32, Vec2>) {
    let d = w.d;
    let Some(&root) = w.roots.first() else { return };
    fn leaves(id: u32, w: &Work) -> f64 {
        let k = w.kids_of(id);
        if k.is_empty() {
            1.0
        } else {
            k.iter().map(|c| leaves(*c, w)).sum()
        }
    }
    let diag = |id: u32| {
        let (a, b) = w.size[&id];
        a.hypot(b)
    };
    // Each ring far enough out for its nodes to fit round it.
    let mut by_depth: Vec<Vec<u32>> = vec![];
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let dp = w.depth[&id] as usize;
        if by_depth.len() <= dp {
            by_depth.resize(dp + 1, vec![]);
        }
        by_depth[dp].push(id);
        stack.extend(w.kids_of(id).iter().copied());
    }
    let mut radius = vec![0.0f64; by_depth.len()];
    for dp in 1..by_depth.len() {
        let biggest = by_depth[dp].iter().map(|i| diag(*i)).fold(0.0, f64::max);
        let before = by_depth[dp - 1].iter().map(|i| diag(*i)).fold(0.0, f64::max);
        let round: f64 = by_depth[dp].iter().map(|i| diag(*i) * 0.8 + d.gap).sum();
        radius[dp] = (radius[dp - 1] + (before + biggest) / 2.0 + d.level_gap * 0.6).max(round / std::f64::consts::TAU);
    }
    let mut stack = vec![(root, -std::f64::consts::FRAC_PI_2 - std::f64::consts::PI, std::f64::consts::TAU)];
    while let Some((id, a0, span)) = stack.pop() {
        let dp = w.depth[&id] as usize;
        let mid = a0 + span / 2.0;
        let r = radius[dp];
        let c = Point::new(r * mid.cos(), r * mid.sin());
        let (sw, sh) = w.size[&id];
        rects.insert(id, Rect::from_center_size(c, (sw, sh)));
        outs.insert(id, if dp == 0 { Vec2::new(1.0, 0.0) } else { Vec2::new(mid.cos(), mid.sin()) });
        let kids = w.kids_of(id);
        let total: f64 = kids.iter().map(|k| leaves(*k, w)).sum();
        let mut a = a0;
        for k in kids {
            let s = span * leaves(*k, w) / total.max(1.0);
            stack.push((*k, a, s));
            a += s;
        }
    }
    // Ideas apart from the centre, below the rings.
    let mut y = rects.values().map(|r| r.y1).fold(0.0, f64::max) + d.level_gap;
    for r in w.roots.iter().skip(1) {
        let mut stack = vec![*r];
        let mut x = rects.values().map(|r| r.x0).fold(0.0, f64::min);
        while let Some(id) = stack.pop() {
            let (sw, sh) = w.size[&id];
            rects.insert(id, Rect::new(x, y, x + sw, y + sh));
            outs.insert(id, Vec2::new(1.0, 0.0));
            x += sw + d.gap;
            stack.extend(w.kids_of(id).iter().copied());
        }
        y += d.size * 3.0 + d.gap;
    }
}

/// Flowcharts by layers (Sugiyama): loops turned back, long links through every layer, crossings
/// reduced by barycentres, then positions straightened and links routed.
fn flow(w: &Work, dir: Dir, style: LinkStyle, rects: &mut HashMap<u32, Rect>, edges: &mut Vec<LEdge>, outs: &mut HashMap<u32, Vec2>) {
    let d = w.d;
    let theme = &theme_of(d);
    let vis: HashSet<u32> = w.vis.iter().copied().collect();
    // Every line: children to parents, then the links.
    struct E {
        from: u32,
        to: u32,
        label: String,
        link: Option<usize>,
        back: bool,
    }
    let mut es: Vec<E> = vec![];
    for id in &w.vis {
        if let Some(p) = d.node(*id).and_then(|n| n.parent).filter(|p| vis.contains(p)) {
            es.push(E { from: p, to: *id, label: d.node(*id).map(|n| n.label.clone()).unwrap_or_default(), link: None, back: false });
        }
    }
    for (i, l) in d.links.iter().enumerate() {
        if vis.contains(&l.from) && vis.contains(&l.to) && l.from != l.to {
            es.push(E { from: l.from, to: l.to, label: l.label.clone(), link: Some(i), back: false });
        }
    }
    let index: HashMap<u32, usize> = w.vis.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let n = w.vis.len();
    let mut out_e: Vec<Vec<usize>> = vec![vec![]; n];
    let mut in_count = vec![0usize; n];
    for (k, e) in es.iter().enumerate() {
        out_e[index[&e.from]].push(k);
        in_count[index[&e.to]] += 1;
    }
    // Loops: a depth-first walk from the sources marks the lines that go back.
    let mut state = vec![0u8; n];
    let starts: Vec<usize> = (0..n).filter(|i| in_count[*i] == 0).chain(0..n).collect();
    for s in starts {
        if state[s] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(s, 0)];
        state[s] = 1;
        while let Some(top) = stack.last_mut() {
            let (v, i) = (top.0, top.1);
            if i < out_e[v].len() {
                top.1 += 1;
                let k = out_e[v][i];
                let t = index[&es[k].to];
                match state[t] {
                    0 => {
                        state[t] = 1;
                        stack.push((t, 0));
                    }
                    1 => es[k].back = true,
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
    // Layers: the longest way from a source (lines that go back counted the other way).
    let fwd = |e: &E| if e.back { (index[&e.to], index[&e.from]) } else { (index[&e.from], index[&e.to]) };
    let mut indeg = vec![0usize; n];
    let mut succ: Vec<Vec<usize>> = vec![vec![]; n];
    for e in &es {
        let (a, b) = fwd(e);
        if a != b {
            succ[a].push(b);
            indeg[b] += 1;
        }
    }
    let mut layer = vec![0usize; n];
    let mut queue: std::collections::VecDeque<usize> = (0..n).filter(|i| indeg[*i] == 0).collect();
    let mut left = indeg.clone();
    while let Some(v) = queue.pop_front() {
        for &t in &succ[v] {
            layer[t] = layer[t].max(layer[v] + 1);
            left[t] -= 1;
            if left[t] == 0 {
                queue.push_back(t);
            }
        }
    }
    let layers_n = layer.iter().copied().max().unwrap_or(0) + 1;
    // Items in each layer: the nodes, and a point for each layer a long line goes through.
    #[derive(Clone, Copy, PartialEq)]
    enum Item {
        Node(usize),
        Via(usize, usize),
    }
    let key = |it: Item| match it {
        Item::Node(i) => (0u8, i, 0usize),
        Item::Via(k, l) => (1u8, k, l),
    };
    let mut layers: Vec<Vec<Item>> = vec![vec![]; layers_n];
    for i in 0..n {
        layers[layer[i]].push(Item::Node(i));
    }
    // Each line's chain of items, top to bottom.
    let mut chains: Vec<Vec<Item>> = vec![];
    for (k, e) in es.iter().enumerate() {
        let (a, b) = fwd(e);
        let mut chain = vec![Item::Node(a)];
        if layer[b] > layer[a] + 1 {
            for l in layer[a] + 1..layer[b] {
                let it = Item::Via(k, l);
                layers[l].push(it);
                chain.push(it);
            }
        }
        chain.push(Item::Node(b));
        chains.push(chain);
    }
    // Neighbours up and down.
    let mut up: HashMap<(u8, usize, usize), Vec<Item>> = HashMap::new();
    let mut down: HashMap<(u8, usize, usize), Vec<Item>> = HashMap::new();
    for ch in &chains {
        for pair in ch.windows(2) {
            if pair[0] == pair[1] {
                continue;
            }
            down.entry(key(pair[0])).or_default().push(pair[1]);
            up.entry(key(pair[1])).or_default().push(pair[0]);
        }
    }
    // Crossings: barycentre sweeps down and up.
    let mut order: HashMap<(u8, usize, usize), f64> = HashMap::new();
    for l in &layers {
        for (i, it) in l.iter().enumerate() {
            order.insert(key(*it), i as f64);
        }
    }
    for round in 0..8 {
        let downwards = round % 2 == 0;
        let range: Vec<usize> = if downwards { (1..layers_n).collect() } else { (0..layers_n.saturating_sub(1)).rev().collect() };
        for li in range {
            let mut scored: Vec<(f64, f64, Item)> = layers[li]
                .iter()
                .map(|it| {
                    let nb = if downwards { up.get(&key(*it)) } else { down.get(&key(*it)) };
                    let own = order[&key(*it)];
                    let bc = nb.filter(|v| !v.is_empty()).map(|v| v.iter().map(|x| order[&key(*x)]).sum::<f64>() / v.len() as f64).unwrap_or(own);
                    (bc, own, *it)
                })
                .collect();
            scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            layers[li] = scored.iter().map(|s| s.2).collect();
            for (i, it) in layers[li].iter().enumerate() {
                order.insert(key(*it), i as f64);
            }
        }
    }
    // Sizes across and along (a long line's point is narrow).
    let horizontal = dir.horizontal();
    let across = |it: Item| match it {
        Item::Node(i) => {
            let (sw, sh) = w.size[&w.vis[i]];
            if horizontal {
                sh
            } else {
                sw
            }
        }
        Item::Via(..) => d.gap * 0.4,
    };
    let along = |it: Item| match it {
        Item::Node(i) => {
            let (sw, sh) = w.size[&w.vis[i]];
            if horizontal {
                sw
            } else {
                sh
            }
        }
        Item::Via(..) => 0.0,
    };
    // Positions across: packed, then pulled towards their neighbours, keeping the order.
    let mut x: HashMap<(u8, usize, usize), f64> = HashMap::new();
    for l in &layers {
        let total: f64 = l.iter().map(|it| across(*it)).sum::<f64>() + d.gap * (l.len().saturating_sub(1)) as f64;
        let mut at = -total / 2.0;
        for it in l {
            let s = across(*it);
            x.insert(key(*it), at + s / 2.0);
            at += s + d.gap;
        }
    }
    let place = |l: &[Item], want: &[f64], x: &mut HashMap<(u8, usize, usize), f64>| {
        let n = l.len();
        if n == 0 {
            return;
        }
        let sep = |i: usize| (across(l[i]) + across(l[i + 1])) / 2.0 + d.gap;
        let mut f = want.to_vec();
        for i in 1..n {
            f[i] = f[i].max(f[i - 1] + sep(i - 1));
        }
        let mut b = want.to_vec();
        for i in (0..n - 1).rev() {
            b[i] = b[i].min(b[i + 1] - sep(i));
        }
        for i in 0..n {
            x.insert(key(l[i]), (f[i] + b[i]) / 2.0);
        }
    };
    for round in 0..10 {
        let downwards = round % 2 == 0;
        let range: Vec<usize> = if downwards { (1..layers_n).collect() } else { (0..layers_n.saturating_sub(1)).rev().collect() };
        for li in range {
            let l = layers[li].clone();
            let want: Vec<f64> = l
                .iter()
                .map(|it| {
                    let nb = if downwards { up.get(&key(*it)) } else { down.get(&key(*it)) };
                    let own = x[&key(*it)];
                    match nb.filter(|v| !v.is_empty()) {
                        Some(v) => {
                            let m = v.iter().map(|o| x[&key(*o)]).sum::<f64>() / v.len() as f64;
                            own * 0.25 + m * 0.75
                        }
                        None => own,
                    }
                })
                .collect();
            place(&l, &want, &mut x);
        }
    }
    // Layers along: each as deep as its deepest node.
    let depth_of: Vec<f64> = layers.iter().map(|l| l.iter().map(|it| along(*it)).fold(0.0, f64::max)).collect();
    let mut start = vec![0.0; layers_n];
    for i in 1..layers_n {
        start[i] = start[i - 1] + depth_of[i - 1] + d.level_gap;
    }
    let out = map_pt(dir, 0.0, 1.0).to_vec2();
    for (li, l) in layers.iter().enumerate() {
        for it in l {
            if let Item::Node(i) = it {
                let id = w.vis[*i];
                let c = x[&key(*it)];
                let (cs, ms) = (across(*it), along(*it));
                let m0 = start[li] + (depth_of[li] - ms) / 2.0;
                rects.insert(id, map_rect(dir, c - cs / 2.0, m0, c + cs / 2.0, m0 + ms));
                outs.insert(id, out);
            }
        }
    }
    // The lines: down through their layers at right angles (or straight, or curved); lines
    // going back round the side.
    let far = layers.iter().flat_map(|l| l.iter()).map(|it| x[&key(*it)] + across(*it) / 2.0).fold(f64::MIN, f64::max);
    let mut back_n = 0;
    for (k, e) in es.iter().enumerate() {
        let (ra, rb) = (rects[&e.from], rects[&e.to]);
        let (sa, sb) = (w.shape[&e.from], w.shape[&e.to]);
        let mut path = BezPath::new();
        if e.back {
            // Out of the source's far side, round the outside, into the target's far side.
            back_n += 1;
            let lane = far + d.gap * 0.6 + back_n as f64 * 8.0;
            let (fa, fb) = (rect_across(dir, ra), rect_across(dir, rb));
            let (ma, mb) = (rect_along_mid(dir, ra), rect_along_mid(dir, rb));
            let pts = [map_pt(dir, fa.1, ma), map_pt(dir, lane, ma), map_pt(dir, lane, mb), map_pt(dir, fb.1, mb)];
            path.move_to(pts[0]);
            for p in &pts[1..] {
                path.line_to(*p);
            }
        } else {
            let chain = &chains[k];
            // In the tree's frame: (across, along) of each step.
            let mut pts: Vec<(f64, f64)> = vec![];
            let last = *chain.last().expect("chain");
            let (ca, cb) = (x[&key(chain[0])], x[&key(last)]);
            let (la, lb) = (layer[index[&e.from]], layer[index[&e.to]]);
            pts.push((ca, start[la] + (depth_of[la] + along(chain[0])) / 2.0));
            for (step, pair) in chain.windows(2).enumerate() {
                let li = la + step + 1;
                let mid = start[li] - d.level_gap / 2.0;
                let (c0, c1) = (x[&key(pair[0])], x[&key(pair[1])]);
                pts.push((c0, mid));
                pts.push((c1, mid));
                if let Item::Via(..) = pair[1] {
                    pts.push((c1, start[li] + depth_of[li]));
                }
            }
            pts.push((cb, start[lb] + (depth_of[lb] - along(last)) / 2.0));
            pts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6);
            let pts: Vec<Point> = pts.iter().map(|(c, m)| map_pt(dir, *c, *m)).collect();
            match style {
                LinkStyle::Straight => {
                    let (a, b) = (boundary(ra, sa, rb.center()), boundary(rb, sb, ra.center()));
                    path.move_to(a);
                    path.line_to(b);
                }
                LinkStyle::Curved => {
                    path.move_to(pts[0]);
                    let end = *pts.last().expect("points");
                    let axis = map_pt(dir, 0.0, 1.0).to_vec2();
                    let along_len = (end - pts[0]).dot(axis).abs() * 0.5;
                    path.curve_to(pts[0] + axis * along_len, end - axis * along_len, end);
                }
                _ => {
                    path.move_to(pts[0]);
                    for p in &pts[1..] {
                        path.line_to(*p);
                    }
                }
            }
        }
        let arrow = if d.arrows { arrival(&path) } else { None };
        // The label on the line's last stretch, into its node (two lines leaving one decision
        // part there, so their labels never meet).
        let label_at = match path.segments().last() {
            Some(s) => s.eval(0.45),
            None => ra.center(),
        };
        let _ = horizontal;
        edges.push(LEdge { from: e.from, to: e.to, path, width: d.link_width, color: hex(theme.line), arrow, dashed: false, label: e.label.clone(), label_at, link: e.link, head: crate::model::ArrowHead::Triangle, tail: None, tail_head: crate::model::ArrowHead::None, dotted: false, pattern: vec![], mid: None, mid_head: crate::model::ArrowHead::None, head_w: 0.0, tail_w: 0.0 });
    }
}

fn rect_across(dir: Dir, r: Rect) -> (f64, f64) {
    match dir {
        Dir::Down | Dir::Up => (r.x0, r.x1),
        Dir::Right | Dir::Left => (r.y0, r.y1),
    }
}

fn rect_along_mid(dir: Dir, r: Rect) -> f64 {
    match dir {
        Dir::Down => r.center().y,
        Dir::Up => -r.center().y,
        Dir::Right => r.center().x,
        Dir::Left => -r.center().x,
    }
}

/// Networks: forces pull linked nodes together and push every pair apart, from where the nodes
/// were (a new node starts beside the one it hangs from); nodes put by hand stay.
fn network(w: &Work, prev: &HashMap<u32, Point>, rects: &mut HashMap<u32, Rect>, places: &mut HashMap<u32, Point>, outs: &mut HashMap<u32, Vec2>) {
    let d = w.d;
    let ids = &w.vis;
    let n = ids.len();
    if n == 0 {
        return;
    }
    let index: HashMap<u32, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut edges: Vec<(usize, usize)> = vec![];
    for id in ids {
        if let Some(p) = d.node(*id).and_then(|m| m.parent).and_then(|p| index.get(&p)) {
            edges.push((*p, index[id]));
        }
    }
    for l in &d.links {
        if let (Some(a), Some(b)) = (index.get(&l.from), index.get(&l.to)) {
            edges.push((*a, *b));
        }
    }
    let k = d.level_gap.max(30.0);
    let mut pos: Vec<Point> = vec![Point::ZERO; n];
    let mut known = vec![false; n];
    for (i, id) in ids.iter().enumerate() {
        if let Some(p) = d.node(*id).and_then(|m| m.pin) {
            pos[i] = Point::new(p[0], p[1]);
            known[i] = true;
        } else if let Some(p) = prev.get(id) {
            pos[i] = *p;
            known[i] = true;
        }
    }
    let fresh = !known.iter().any(|k| *k);
    for i in 0..n {
        if known[i] {
            continue;
        }
        // Beside its parent, else on a spiral.
        let parent = d.node(ids[i]).and_then(|m| m.parent).and_then(|p| index.get(&p)).copied().filter(|p| known[*p]);
        let a = i as f64 * 2.399_963;
        pos[i] = match parent {
            Some(p) => pos[p] + Vec2::new(a.cos(), a.sin()) * k,
            None => Point::new(a.cos() * k * (i as f64).sqrt(), a.sin() * k * (i as f64).sqrt()),
        };
        known[i] = true;
    }
    let pinned: Vec<bool> = ids.iter().map(|id| d.node(*id).is_some_and(|m| m.pin.is_some())).collect();
    let rounds = if fresh { 400 } else { 120 };
    let mut temp = if fresh { k * 2.0 } else { k * 0.4 };
    let radius: Vec<f64> = ids
        .iter()
        .map(|id| {
            let (a, b) = w.size[id];
            a.hypot(b) / 2.0
        })
        .collect();
    for _ in 0..rounds {
        let mut disp = vec![Vec2::ZERO; n];
        for i in 0..n {
            for j in i + 1..n {
                let mut v = pos[i] - pos[j];
                let mut dist = v.hypot();
                if dist < 1e-6 {
                    v = Vec2::new((i as f64 * 0.7).sin(), (j as f64 * 0.7).cos());
                    dist = v.hypot().max(1e-6);
                }
                let reach = (radius[i] + radius[j] + d.gap).max(1.0);
                let f = (k * k / dist) * if dist < reach { 3.0 } else { 1.0 };
                let u = v / dist * f;
                disp[i] += u;
                disp[j] -= u;
            }
        }
        for &(a, b) in &edges {
            let v = pos[a] - pos[b];
            let dist = v.hypot().max(1e-6);
            let f = dist * dist / k;
            let u = v / dist * f;
            disp[a] -= u;
            disp[b] += u;
        }
        for i in 0..n {
            if pinned[i] {
                continue;
            }
            let len = disp[i].hypot();
            if len > 1e-9 {
                pos[i] += disp[i] / len * len.min(temp);
            }
            // A little gravity keeps separate groups near.
            pos[i] = pos[i] - pos[i].to_vec2() * 0.002;
        }
        temp *= 0.985;
    }
    // Overlaps cleared.
    for _ in 0..30 {
        let mut moved = false;
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (w.size[&ids[i]], w.size[&ids[j]]);
                let dx = (pos[j].x - pos[i].x).abs() - (a.0 + b.0) / 2.0 - d.gap * 0.5;
                let dy = (pos[j].y - pos[i].y).abs() - (a.1 + b.1) / 2.0 - d.gap * 0.5;
                if dx < 0.0 && dy < 0.0 {
                    moved = true;
                    let push = if dx > dy {
                        let s = if pos[j].x >= pos[i].x { 1.0 } else { -1.0 };
                        Vec2::new(s * -dx / 2.0, 0.0)
                    } else {
                        let s = if pos[j].y >= pos[i].y { 1.0 } else { -1.0 };
                        Vec2::new(0.0, s * -dy / 2.0)
                    };
                    if !pinned[i] {
                        pos[i] -= push;
                    }
                    if !pinned[j] {
                        pos[j] += push;
                    }
                }
            }
        }
        if !moved {
            break;
        }
    }
    for (i, id) in ids.iter().enumerate() {
        let (sw, sh) = w.size[id];
        rects.insert(*id, Rect::from_center_size(pos[i], (sw, sh)));
        places.insert(*id, pos[i]);
        outs.insert(*id, Vec2::new(1.0, 0.0));
    }
}

// ---------------------------------------------------------------------------------------------
// Hit testing

/// The node under a point (diagram units), the topmost first.
pub fn node_at(l: &Laid, p: Point, tol: f64) -> Option<u32> {
    let inside = |n: &LNode| match &n.path {
        // A set or a level: inside its own outline (or on its text outside it).
        Some(path) => kurbo::Shape::contains(path, p) || n.text_rect.is_some_and(|t| t.inflate(tol, tol).contains(p)),
        None => n.rect.inflate(tol, tol).contains(p),
    };
    l.nodes.iter().rev().find(|n| inside(n)).map(|n| n.id).or_else(|| {
        // A Gantt's bar picks its task.
        l.decor.iter().rev().find(|dc| dc.node.is_some() && dc.path.bounding_box().inflate(tol, tol).contains(p)).and_then(|dc| dc.node)
    })
}

/// The line near a point (its index in `Laid::edges`).
pub fn edge_at(l: &Laid, p: Point, tol: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, e) in l.edges.iter().enumerate() {
        for s in e.path.segments() {
            let d = s.nearest(p, 0.1).distance_sq.sqrt();
            if d <= tol + e.width / 2.0 && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, i));
            }
        }
    }
    best.map(|b| b.1)
}

// ---------------------------------------------------------------------------------------------
// Drawing

/// Draws a diagram with `a` mapping its units to the target's pixels.
#[path = "graphkinds.rs"]
mod kinds;
pub use kinds::{gantt_days, parse_day, today_iso};

pub fn draw(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, d: &Diagram, a: kurbo::Affine, clip: Option<&tiny_skia::Mask>) {
    use crate::render::{skia_color, skia_xf, to_skia_path};
    let laid = match d.laid_now() {
        Some(l) => l.clone(),
        None => Arc::new(layout(d, ctx.fonts)),
    };
    let xf = skia_xf(a);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    let regular = ctx.fonts.face(&d.font, "Regular");
    let bold = ctx.fonts.face(&d.font, "Bold").or_else(|| regular.clone());
    let text = |target: &mut tiny_skia::Pixmap, paint: &tiny_skia::Paint, face: &FontData, s: &str, x: f64, base: f64, size: f64, at: kurbo::Affine| {
        let mut x = x;
        for g in face.shape(s).iter() {
            if let Some(gp) = face.glyph_path(g.gid) {
                let ga = at * kurbo::Affine::translate((x + g.dx * size, base - g.dy * size)) * kurbo::Affine::scale(size);
                target.fill_path(&gp, paint, tiny_skia::FillRule::Winding, skia_xf(ga), clip);
            }
            x += g.adv * size;
        }
    };
    // What it draws besides, under everything.
    for dc in &laid.decor {
        let Some(sp) = to_skia_path(&dc.path) else { continue };
        if let Some(c) = dc.fill {
            paint.set_color(skia_color(c));
            target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, clip);
        }
        if let Some((c, w)) = dc.stroke {
            paint.set_color(skia_color(c));
            let mut st = tiny_skia::Stroke { width: w as f32, line_cap: tiny_skia::LineCap::Butt, ..Default::default() };
            if !dc.dash.is_empty() {
                st.dash = tiny_skia::StrokeDash::new(dc.dash.iter().map(|v| v.max(0.1) as f32).collect(), 0.0);
            }
            target.stroke_path(&sp, &paint, &st, xf, clip);
        }
    }
    // The lines first, under the nodes.
    for e in &laid.edges {
        let path = edge_body(e);
        if let Some(sp) = to_skia_path(&path) {
            paint.set_color(skia_color(e.color));
            let mut st = tiny_skia::Stroke { width: e.width as f32, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            if !e.pattern.is_empty() {
                st.dash = tiny_skia::StrokeDash::new(e.pattern.iter().map(|v| (v * e.width).max(0.1) as f32).collect(), 0.0);
            } else if e.dashed {
                st.dash = tiny_skia::StrokeDash::new(vec![(e.width * 4.0) as f32, (e.width * 3.0) as f32], 0.0);
            } else if e.dotted {
                st.dash = tiny_skia::StrokeDash::new(vec![0.01, (e.width * 2.4).max(2.0) as f32], 0.0);
            }
            target.stroke_path(&sp, &paint, &st, xf, clip);
        }
        for head in edge_heads(e) {
            if let Some(sp) = to_skia_path(&head) {
                paint.set_color(skia_color(e.color));
                target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, clip);
            }
        }
    }
    // The nodes: each turned round its middle as it says, with its fill, its outline (its own
    // Draw stroke, or a thin one) and its text in its own type.
    for n in &laid.nodes {
        let outline = node_outline(n);
        let na = if n.rotate.abs() > 0.01 { a * kurbo::Affine::rotate_about(n.rotate.to_radians(), n.rect.center()) } else { a };
        let nxf = skia_xf(na);
        if let Some(sp) = to_skia_path(&outline) {
            match n.shape {
                NodeShape::Underline => {
                    paint.set_color(skia_color(n.accent));
                    let st = tiny_skia::Stroke { width: n.accent_w as f32, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
                    target.stroke_path(&sp, &paint, &st, nxf, clip);
                }
                NodeShape::Plain => {}
                _ => {
                    match &n.paint {
                        Some(p) => crate::paints::fill_path_rule(target, &sp, &outline, p, n.rect, na, clip, tiny_skia::FillRule::Winding),
                        None => {
                            paint.set_color(skia_color(n.fill));
                            target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, nxf, clip);
                        }
                    }
                    // An entity's name band and the rules between compartments.
                    if let Some((band, c)) = node_band(n) {
                        if let Some(bp) = to_skia_path(&band) {
                            paint.set_color(skia_color(c));
                            target.fill_path(&bp, &paint, tiny_skia::FillRule::Winding, nxf, clip);
                        }
                    }
                    let line_c = n.outline.as_ref().and_then(|s| s.paint.main_color()).unwrap_or(n.stroke);
                    for rule in node_rules(n) {
                        if let Some(rp) = to_skia_path(&rule) {
                            paint.set_color(skia_color(line_c));
                            let st = tiny_skia::Stroke { width: 1.0, ..Default::default() };
                            target.stroke_path(&rp, &paint, &st, nxf, clip);
                        }
                    }
                    match &n.outline {
                        Some(st) => crate::strokes::draw(target, &outline, st, n.rect, na, clip, true),
                        None => {
                            paint.set_color(skia_color(n.stroke));
                            let st = tiny_skia::Stroke { width: 1.0, ..Default::default() };
                            target.stroke_path(&sp, &paint, &st, nxf, clip);
                        }
                    }
                }
            }
        }
        // Its text, in its own type when it has one, aligned as it says.
        let places = line_places(n);
        let own = n.font.as_ref().map(|f| {
            let face = |style: &str| ctx.fonts.face(f, style);
            (face("Regular"), face("Bold").or_else(|| face("Regular")), face("Italic").or_else(|| face("Regular")), face("Bold Italic").or_else(|| face("Bold")).or_else(|| face("Regular")))
        });
        for (l, at) in n.lines.iter().zip(places) {
            let face = match &own {
                Some((rg, bd, it, bi)) => match (l.bold, l.italic) {
                    (true, true) => bi.as_ref(),
                    (true, false) => bd.as_ref(),
                    (false, true) => it.as_ref(),
                    _ => rg.as_ref(),
                },
                None => {
                    if l.bold {
                        bold.as_ref()
                    } else {
                        regular.as_ref()
                    }
                }
            };
            let Some(face) = face else { break };
            paint.set_color(skia_color(l.ink.unwrap_or(n.ink)));
            text(target, &paint, face, &l.text, at.x, at.y + baseline(l, face), l.size, na);
        }
        // Folded: a badge with how many ideas it hides, on the side its children grow.
        if n.hidden > 0 {
            let c = fold_badge(n);
            let circle = kurbo::Circle::new(c, 7.5).to_path(0.1);
            if let Some(sp) = to_skia_path(&circle) {
                paint.set_color(skia_color(Rgba::WHITE));
                target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, clip);
                paint.set_color(skia_color(n.accent));
                let st = tiny_skia::Stroke { width: 1.5, ..Default::default() };
                target.stroke_path(&sp, &paint, &st, xf, clip);
            }
            if let Some(face) = regular.as_ref() {
                let label = if n.hidden > 99 { "99+".to_string() } else { n.hidden.to_string() };
                let size = 8.5;
                let w: f64 = face.shape(&label).iter().map(|g| g.adv).sum::<f64>() * size;
                paint.set_color(skia_color(n.accent));
                text(target, &paint, face, &label, c.x - w / 2.0, c.y + size * 0.36, size, a);
            }
        }
    }
    // The lines' labels, on a white pill.
    for e in &laid.edges {
        if e.label.is_empty() {
            continue;
        }
        let Some(face) = regular.as_ref() else { break };
        let size = d.size * 0.85;
        let w: f64 = face.shape(&e.label).iter().map(|g| g.adv).sum::<f64>() * size;
        let pill = kurbo::RoundedRect::from_rect(Rect::from_center_size(e.label_at, (w + 10.0, size * 1.5)), size * 0.75).to_path(0.1);
        if let Some(sp) = to_skia_path(&pill) {
            paint.set_color(skia_color(Rgba::WHITE));
            target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, clip);
            paint.set_color(skia_color(e.color));
            let st = tiny_skia::Stroke { width: 0.8, ..Default::default() };
            target.stroke_path(&sp, &paint, &st, xf, clip);
        }
        paint.set_color(skia_color(hex(INK)));
        text(target, &paint, face, &e.label, e.label_at.x - w / 2.0, e.label_at.y + size * 0.35, size, a);
    }
    // The diagram's own texts (a Gantt's days and weeks).
    for lb in &laid.labels {
        let face = if lb.bold { bold.as_ref() } else { regular.as_ref() };
        let Some(face) = face else { break };
        let w: f64 = face.shape(&lb.text).iter().map(|g| g.adv).sum::<f64>() * lb.size;
        paint.set_color(skia_color(lb.color));
        text(target, &paint, face, &lb.text, lb.at.x - w * lb.align, lb.at.y, lb.size, a);
    }
}

/// Where a node's text block starts (its top).
pub fn text_top(n: &LNode, th: f64) -> f64 {
    let r = n.text_rect.unwrap_or(n.rect);
    if n.shape == NodeShape::Underline && n.text_rect.is_none() {
        r.y1 - n.accent_w - th - 2.0
    } else {
        r.center().y - th / 2.0
    }
}

/// A node's outline: its own, or its shape's in its box.
pub fn node_outline(n: &LNode) -> BezPath {
    n.path.clone().unwrap_or_else(|| shape_path(n.shape, n.rect))
}

/// How tall a node's text is, with the room between its compartments.
pub fn text_height(n: &LNode) -> f64 {
    n.lines.iter().map(|l| line_h(l) + l.pad).sum()
}

/// Where each of a node's text lines starts: its left end and its top (unturned).
pub fn line_places(n: &LNode) -> Vec<Point> {
    let tb = n.text_rect.unwrap_or(n.rect);
    let mut y = text_top(n, text_height(n));
    let pad = n.lines.first().map(|l| l.size * 0.9).unwrap_or(8.0);
    let mut out = vec![];
    for l in &n.lines {
        y += l.pad;
        let x = match if l.left { 1 } else { n.align } {
            1 => tb.x0 + pad,
            2 => tb.x1 - pad - l.w,
            _ => tb.center().x - l.w / 2.0,
        };
        out.push(Point::new(x, y));
        y += line_h(l);
    }
    out
}

/// The rules across a node between its compartments (entities, classes).
pub fn node_rules(n: &LNode) -> Vec<BezPath> {
    let mut out = vec![];
    for (l, at) in n.lines.iter().zip(line_places(n)) {
        if l.rule {
            let y = at.y - l.pad / 2.0;
            let mut p = BezPath::new();
            p.move_to((n.rect.x0, y));
            p.line_to((n.rect.x1, y));
            out.push(p);
        }
    }
    out
}

/// An entity's name band: the node's top down to its first rule.
pub fn node_band(n: &LNode) -> Option<(BezPath, Rgba)> {
    let c = n.band?;
    let y = n.lines.iter().zip(line_places(n)).find(|(l, _)| l.rule).map(|(l, at)| at.y - l.pad / 2.0).unwrap_or(n.rect.y1);
    let r = Rect::new(n.rect.x0, n.rect.y0, n.rect.x1, y);
    let k = 2.0f64.min(r.height() / 2.0);
    let mut p = BezPath::new();
    p.move_to((r.x0, r.y1));
    p.line_to((r.x0, r.y0 + k));
    p.quad_to((r.x0, r.y0), (r.x0 + k, r.y0));
    p.line_to((r.x1 - k, r.y0));
    p.quad_to((r.x1, r.y0), (r.x1, r.y0 + k));
    p.line_to((r.x1, r.y1));
    p.close_path();
    Some((p, c))
}

/// A line's baseline below its top.
fn baseline(l: &TextLine, face: &FontData) -> f64 {
    let asc = face.ascent.max(0.6);
    let body = (face.ascent - face.descent).max(0.9);
    l.size * asc + (line_h(l) - l.size * body) / 2.0
}

/// Where a folded node's badge sits: on the side its children grow.
pub fn fold_badge(n: &LNode) -> Point {
    let r = n.rect;
    let o = n.out;
    if o.x.abs() >= o.y.abs() {
        Point::new(if o.x >= 0.0 { r.x1 + 9.0 } else { r.x0 - 9.0 }, if n.shape == NodeShape::Underline { r.y1 } else { r.center().y })
    } else {
        Point::new(r.center().x, if o.y >= 0.0 { r.y1 + 9.0 } else { r.y0 - 9.0 })
    }
}

/// A line's stroke: stopped short of a pointed arrowhead so its tip stays sharp.
pub fn edge_body(e: &LEdge) -> BezPath {
    let mut path = e.path.clone();
    let (hw, tw) = (if e.head_w > 0.0 { e.head_w } else { e.width }, if e.tail_w > 0.0 { e.tail_w } else { e.width });
    if let Some((tip, dir)) = e.arrow {
        let back = crate::strokes::head_back(e.head, hw);
        if back > 0.0 {
            path = trim_end(&path, tip, dir, back / 0.8);
        }
    }
    if let Some((tip, dir)) = e.tail {
        let back = crate::strokes::head_back(e.tail_head, tw);
        if back > 0.0 {
            path = trim_start(&path, tip, dir, back / 0.8);
        }
    }
    path
}

/// A line's dashes in line widths (empty: solid).
pub fn edge_dash(e: &LEdge) -> Vec<f64> {
    if !e.pattern.is_empty() {
        e.pattern.clone()
    } else if e.dashed {
        vec![4.0, 3.0]
    } else if e.dotted {
        vec![0.01, 2.4]
    } else {
        vec![]
    }
}

/// A line's arrowheads at both ends and its middle mark (Draw's own shapes, filled).
pub fn edge_heads(e: &LEdge) -> Vec<BezPath> {
    let mut out = vec![];
    if let Some((at, dir)) = e.mid {
        let len = (e.width * 4.0).max(5.0);
        out.push(crate::strokes::arrow_head(e.mid_head, at + dir * len * 0.5, dir, e.width));
    }
    if let Some((tip, dir)) = e.arrow {
        out.push(crate::strokes::arrow_head(e.head, tip, dir, if e.head_w > 0.0 { e.head_w } else { e.width }));
    }
    if let Some((tip, dir)) = e.tail {
        out.push(crate::strokes::arrow_head(e.tail_head, tip, dir, if e.tail_w > 0.0 { e.tail_w } else { e.width }));
    }
    out.retain(|p| !p.elements().is_empty());
    out
}

/// A path ending `back` before its tip (where an arrowhead covers it).
fn trim_end(p: &BezPath, tip: Point, dir: Vec2, back: f64) -> BezPath {
    let mut out = BezPath::new();
    let els: Vec<kurbo::PathEl> = p.elements().to_vec();
    let n = els.len();
    for (i, el) in els.into_iter().enumerate() {
        if i + 1 == n {
            let end = tip - dir * back * 0.8;
            match el {
                kurbo::PathEl::LineTo(_) => out.line_to(end),
                kurbo::PathEl::CurveTo(a, b, _) => out.curve_to(a, b, end),
                kurbo::PathEl::QuadTo(a, _) => out.quad_to(a, end),
                other => out.push(other),
            }
        } else {
            out.push(el);
        }
    }
    out
}

/// Lays out again every diagram of a document that changed (each frame, before it's drawn).
pub fn relayout_doc(doc: &mut crate::model::Document, fonts: &FontDb) -> bool {
    let mut changed = false;
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |n| {
                    if let crate::model::Kind::Shape(s) = &mut n.kind {
                        if let crate::model::Geom::Diagram(dg) = &mut s.geom {
                            changed |= dg.relayout(fonts);
                        }
                    }
                });
            }
        }
    }
    changed
}

// ---------------------------------------------------------------------------------------------
// Text to diagram and back

/// The diagram as an indented outline (two spaces a level; a node's lines joined with « / »;
/// the label of its line in brackets), then its links as «De -> A: etiqueta».
pub fn to_outline(d: &Diagram) -> String {
    let mut out = String::new();
    fn walk(d: &Diagram, id: u32, level: usize, out: &mut String, seen: &mut HashSet<u32>) {
        if !seen.insert(id) {
            return;
        }
        let Some(n) = d.node(id) else { return };
        out.push_str(&"  ".repeat(level));
        out.push_str(&n.text.replace('\n', " / "));
        if d.kind == DiagramKind::Gantt {
            match n.days {
                Some(v) if v <= 0.0 => out.push_str(" (hito)"),
                Some(v) => out.push_str(&format!(" ({} {})", fmt_days(v), if (v - 1.0).abs() < 1e-9 { "día" } else { "días" })),
                None => {}
            }
        }
        if !n.label.is_empty() {
            out.push_str(&format!(" [{}]", n.label));
        }
        out.push('\n');
        for k in d.kids(id) {
            walk(d, k, level + 1, out, seen);
        }
    }
    let mut seen = HashSet::new();
    for r in d.roots() {
        walk(d, r, 0, &mut out, &mut seen);
    }
    let name = |id: u32| d.node(id).map(|n| n.text.replace('\n', " / ")).unwrap_or_default();
    for l in &d.links {
        if l.label.is_empty() {
            out.push_str(&format!("{} -> {}\n", name(l.from), name(l.to)));
        } else {
            out.push_str(&format!("{} -> {}: {}\n", name(l.from), name(l.to), l.label));
        }
    }
    out
}

/// Builds the nodes and links of `d` from an outline: one node a line, indented under its parent
/// (spaces or tabs; bullets «-», «*», «•» and numbers are left out; « / » breaks a line), a
/// «[etiqueta]» at the end labels the line from its parent, and «A -> B: etiqueta» links two nodes
/// by their text (made when they don't exist yet). Keeps the diagram's options.
pub fn apply_outline(d: &mut Diagram, src: &str) {
    d.nodes.clear();
    d.links.clear();
    d.next = 1;
    let mut stack: Vec<(usize, u32)> = vec![];
    let mut arrows: Vec<(String, String, String)> = vec![];
    for raw in src.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        let expanded = raw.replace('\t', "    ");
        let indent = expanded.len() - expanded.trim_start().len();
        let mut text = expanded.trim().to_string();
        if let Some((a, rest)) = text.split_once("->") {
            let (b, label) = match rest.split_once(':') {
                Some((b, l)) => (b.trim().to_string(), l.trim().to_string()),
                None => (rest.trim().to_string(), String::new()),
            };
            arrows.push((a.trim().to_string(), b, label));
            continue;
        }
        for bullet in ["- ", "* ", "• ", "+ "] {
            if let Some(t) = text.strip_prefix(bullet) {
                text = t.trim().to_string();
            }
        }
        if let Some(dot) = text.find(". ") {
            if dot > 0 && dot <= 3 && text[..dot].chars().all(|c| c.is_ascii_digit()) {
                text = text[dot + 2..].trim().to_string();
            }
        }
        let mut label = String::new();
        if text.ends_with(']') {
            if let Some(open) = text.rfind('[') {
                label = text[open + 1..text.len() - 1].trim().to_string();
                text = text[..open].trim().to_string();
            }
        }
        let mut text = text.replace(" / ", "\n");
        let days = if d.kind == DiagramKind::Gantt { take_days(&mut text) } else { None };
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        let id = d.fresh_id();
        let parent = stack.last().map(|(_, p)| *p);
        d.nodes.push(GNode { id, text, parent, label, days, ..Default::default() });
        stack.push((indent, id));
    }
    let find = |d: &Diagram, t: &str| d.nodes.iter().find(|n| n.text.replace('\n', " / ") == t || n.text == t).map(|n| n.id);
    for (a, b, label) in arrows {
        let fa = match find(d, &a) {
            Some(i) => i,
            None => d.add_root(&a.replace(" / ", "\n")),
        };
        let fb = match find(d, &b) {
            Some(i) => i,
            None => d.add_root(&b.replace(" / ", "\n")),
        };
        if d.add_link(fa, fb) {
            if let Some(l) = d.links.last_mut() {
                l.label = label;
            }
        } else if let Some(n) = d.node_mut(fb).filter(|n| n.parent == Some(fa)) {
            n.label = label;
        }
    }
    if d.nodes.is_empty() {
        d.add_root(d.kind.new_text(true));
    }
}

/// A number of days as it's written (no decimals when whole).
fn fmt_days(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}").replace('.', ",")
    }
}

/// Takes «(3 días)», «(2 d)» or «(hito)» off the end of a Gantt task's text: its days.
fn take_days(text: &mut String) -> Option<f64> {
    let t = text.trim_end();
    if !t.ends_with(')') {
        return None;
    }
    let open = t.rfind('(')?;
    let inner = t[open + 1..t.len() - 1].trim().to_lowercase();
    let days = if inner == "hito" {
        0.0
    } else {
        let num: String = inner.chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.').collect();
        let unit = inner[num.len()..].trim();
        if num.is_empty() || !matches!(unit, "d" | "día" | "días" | "dia" | "dias") {
            return None;
        }
        num.replace(',', ".").parse::<f64>().ok()?
    };
    *text = t[..open].trim_end().to_string();
    Some(days)
}

/// Example diagrams (Graph's «Ejemplo» and the checks).
pub fn example(kind: DiagramKind) -> Diagram {
    let mut d = Diagram::new(kind);
    let src = match kind {
        DiagramKind::MindMap => "Lanzamiento\n  Producto\n    Funciones\n    Precio\n    Calidad\n  Mercado\n    Clientes\n    Competencia\n  Comunicación\n    Redes sociales\n    Prensa\n    Web\n  Equipo\n    Diseño\n    Desarrollo\n  Calendario\n    Beta\n    Lanzamiento final",
        DiagramKind::OrgChart => "Ana Ruiz / Dirección general\n  Luis Gómez / Operaciones\n    Marta Díaz / Logística\n    Pablo Sanz / Compras\n  Elena Vidal / Tecnología\n    Raúl Ortiz / Desarrollo\n    Sara Molina / Sistemas\n    Iván Prieto / Datos\n  Carmen León / Finanzas\n    Jorge Castro / Contabilidad",
        DiagramKind::Flow => "Inicio\n  Recibir el pedido\n    ¿Hay existencias?\n      Preparar el envío [Sí]\n        Enviar\n          Fin\n      Pedir al proveedor [No]\nPedir al proveedor -> ¿Hay existencias?",
        DiagramKind::Tree => "Biblioteca\n  Ficción\n    Novela\n    Cuento\n    Poesía\n  No ficción\n    Historia\n    Ciencia\n    Arte\n  Infantil\n    Álbumes\n    Primeros lectores",
        DiagramKind::Radial => "Proyecto\n  Objetivos\n    Calidad\n    Plazos\n  Personas\n    Equipo\n    Clientes\n  Recursos\n    Presupuesto\n    Herramientas\n  Riesgos\n    Técnicos\n    Mercado",
        DiagramKind::Network => "Diseño\n  Color\n  Tipografía\n  Retícula\nColor -> Tipografía\nRetícula -> Tipografía\nDiseño -> Imagen\nImagen -> Color",
        DiagramKind::Blocks => "Fuente de alimentación\n  Regulador\n    Microcontrolador\n      Controlador del motor\n        Motor\n      Pantalla\nSensor -> Microcontrolador\nMicrocontrolador -> Módulo wifi",
        DiagramKind::Dfd => "Cliente\n  Recibir pedido [Pedido]\n    D1 Pedidos [Pedido validado]\n    Preparar envío [Pedido validado]\n      Transportista [Orden de envío]\nD1 Pedidos -> Facturar: Detalle\nFacturar -> Cliente: Factura\nFacturar -> Banco: Cobro",
        DiagramKind::Ishikawa => "Retrasos en las entregas\n  Métodos\n    Rutas mal planificadas\n    Sin seguimiento\n  Máquinas\n    Vehículos averiados\n    Programa lento\n  Materiales\n    Embalaje insuficiente\n  Mano de obra\n    Falta de personal\n    Poca formación\n  Medición\n    Datos incompletos\n  Entorno\n    Tráfico\n    Clima",
        DiagramKind::Synoptic => "La célula\n  Partes\n    Membrana\n    Citoplasma\n    Núcleo\n  Tipos\n    Procariota\n    Eucariota\n      Animal\n      Vegetal\n  Funciones\n    Nutrición\n    Relación\n    Reproducción",
        DiagramKind::Pyramid => "Autorrealización\n  Reconocimiento\n  Afiliación\n  Seguridad\n  Necesidades básicas",
        DiagramKind::Funnel => "Visitas\n  Interesados\n  Clientes potenciales\n  Propuestas\n  Ventas",
        DiagramKind::Venn => "Perfiles\n  Diseño\n    Ilustración\n    Tipografía\n    Interfaces\n    Marketing\n    Producto\n  Programación\n    Algoritmos\n    Bases de datos\n    Analítica\n  Negocio\n    Ventas\n    Finanzas\nInterfaces -> Programación\nMarketing -> Negocio\nProducto -> Programación\nProducto -> Negocio\nAnalítica -> Negocio",
        DiagramKind::Er => "Cliente / id_cliente (PK) / nombre / correo\n  Pedido / id_pedido (PK) / id_cliente (FK) / fecha [realiza]\n    Línea de pedido / id_pedido (FK) / id_producto (FK) / cantidad [contiene]\nProducto / id_producto (PK) / nombre / precio",
        DiagramKind::Uml => "Persona / - nombre: Texto / - correo: Texto / + saludar()\n  Cliente / - puntos: Entero / + comprar(): Pedido\n  Empleado / - salario: Decimal / + trabajar()\n    Gerente / + aprobar(p: Pedido)\nPedido / - fecha: Fecha / + total(): Decimal",
        DiagramKind::Gantt => "Lanzamiento de la web\n  Planificación\n    Requisitos (3 días)\n    Presupuesto (2 días)\n  Diseño\n    Bocetos (4 días)\n    Maquetas (3 días)\n  Desarrollo\n    Programación (8 días)\n    Pruebas (4 días)\n  Publicación (hito)\nRequisitos -> Bocetos",
    };
    apply_outline(&mut d, src);
    // Links by an entity's or a class's name (their text has more lines).
    let by_name = |d: &Diagram, name: &str| d.nodes.iter().find(|n| n.text.lines().next() == Some(name)).map(|n| n.id);
    match kind {
        DiagramKind::Er => {
            if let (Some(a), Some(b)) = (by_name(&d, "Producto"), by_name(&d, "Línea de pedido")) {
                if d.add_link(a, b) {
                    if let Some(l) = d.links.last_mut() {
                        l.label = "aparece en".into();
                    }
                }
            }
        }
        DiagramKind::Uml => {
            if let (Some(a), Some(b)) = (by_name(&d, "Cliente"), by_name(&d, "Pedido")) {
                if d.add_link(a, b) {
                    if let Some(l) = d.links.last_mut() {
                        l.label = "hace".into();
                    }
                }
            }
        }
        DiagramKind::Gantt => {
            for (name, done) in [("Requisitos", 1.0), ("Presupuesto", 1.0), ("Bocetos", 0.6), ("Maquetas", 0.2)] {
                if let Some(n) = by_name(&d, name).and_then(|id| d.node_mut(id)) {
                    n.done = done;
                }
            }
        }
        _ => {}
    }
    d
}
