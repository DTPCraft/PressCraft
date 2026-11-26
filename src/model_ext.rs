//! More of the document model: fills beyond solid colours and two-point gradients (mesh, pattern
//! and texture fills), live vector effects (fading transparency, extrusion, envelope,
//! perspective), tables, connector lines, and the extra shapes of the Shape and Flowchart tools.
//! `model.rs` re-exports everything here.

use crate::model::{Align, Gradient, Paint, Raster, Rgba, ShapeKind, VPath};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Fills

/// A mesh fill: a grid of colours blended smoothly across the object's box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Nodes across and down (at least 2 × 2).
    pub cols: usize,
    pub rows: usize,
    /// The nodes' colours, row by row.
    pub colors: Vec<Rgba>,
}

impl Mesh {
    pub fn new(cols: usize, rows: usize, a: Rgba, b: Rgba) -> Mesh {
        let (cols, rows) = (cols.clamp(2, 8), rows.clamp(2, 8));
        let mut colors = vec![];
        for r in 0..rows {
            for c in 0..cols {
                let t = (c as f32 / (cols - 1) as f32 + r as f32 / (rows - 1) as f32) / 2.0;
                colors.push(a.lerp(b, t));
            }
        }
        Mesh { cols, rows, colors }
    }
    pub fn node(&self, c: usize, r: usize) -> Rgba {
        self.colors.get(r * self.cols + c).copied().unwrap_or(Rgba::WHITE)
    }
    /// The colour at (u, v) in the box (0..1), blended from the four nearest nodes.
    pub fn color_at(&self, u: f64, v: f64) -> Rgba {
        let x = u.clamp(0.0, 1.0) * (self.cols - 1) as f64;
        let y = v.clamp(0.0, 1.0) * (self.rows - 1) as f64;
        let (c0, r0) = ((x.floor() as usize).min(self.cols - 2), (y.floor() as usize).min(self.rows - 2));
        let (fx, fy) = ((x - c0 as f64) as f32, (y - r0 as f64) as f32);
        // Smoothstep makes the joins between cells soft, as a mesh fill's curves are.
        let s = |t: f32| t * t * (3.0 - 2.0 * t);
        let top = self.node(c0, r0).lerp(self.node(c0 + 1, r0), s(fx));
        let bot = self.node(c0, r0 + 1).lerp(self.node(c0 + 1, r0 + 1), s(fx));
        top.lerp(bot, s(fy))
    }
    /// Changes the grid, keeping the colours where they were.
    pub fn resized(&self, cols: usize, rows: usize) -> Mesh {
        let (cols, rows) = (cols.clamp(2, 8), rows.clamp(2, 8));
        let mut colors = vec![];
        for r in 0..rows {
            for c in 0..cols {
                colors.push(self.color_at(c as f64 / (cols - 1) as f64, r as f64 / (rows - 1) as f64));
            }
        }
        Mesh { cols, rows, colors }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatternKind {
    Stripes,
    Dots,
    Checker,
    Grid,
    Diagonal,
    Crosshatch,
    Waves,
    Bricks,
    Hexagons,
    Zigzag,
    Scales,
    Stars,
    Triangles,
    Diamonds,
    Crosses,
    Hearts,
    Herringbone,
    Weave,
    Plaid,
    Houndstooth,
    Circles,
    Leaves,
}

impl PatternKind {
    pub const ALL: [PatternKind; 22] = [
        PatternKind::Stripes,
        PatternKind::Dots,
        PatternKind::Checker,
        PatternKind::Grid,
        PatternKind::Diagonal,
        PatternKind::Crosshatch,
        PatternKind::Waves,
        PatternKind::Bricks,
        PatternKind::Hexagons,
        PatternKind::Zigzag,
        PatternKind::Scales,
        PatternKind::Stars,
        PatternKind::Triangles,
        PatternKind::Diamonds,
        PatternKind::Crosses,
        PatternKind::Hearts,
        PatternKind::Herringbone,
        PatternKind::Weave,
        PatternKind::Plaid,
        PatternKind::Houndstooth,
        PatternKind::Circles,
        PatternKind::Leaves,
    ];
    pub fn name(self) -> &'static str {
        match self {
            PatternKind::Stripes => "Rayas",
            PatternKind::Dots => "Lunares",
            PatternKind::Checker => "Damero",
            PatternKind::Grid => "Cuadrícula",
            PatternKind::Diagonal => "Diagonales",
            PatternKind::Crosshatch => "Trama cruzada",
            PatternKind::Waves => "Ondas",
            PatternKind::Bricks => "Ladrillos",
            PatternKind::Hexagons => "Panal",
            PatternKind::Zigzag => "Zigzag",
            PatternKind::Scales => "Escamas",
            PatternKind::Stars => "Estrellas",
            PatternKind::Triangles => "Triángulos",
            PatternKind::Diamonds => "Rombos",
            PatternKind::Crosses => "Cruces",
            PatternKind::Hearts => "Corazones",
            PatternKind::Herringbone => "Espiga",
            PatternKind::Weave => "Cestería",
            PatternKind::Plaid => "Escocés",
            PatternKind::Houndstooth => "Pata de gallo",
            PatternKind::Circles => "Círculos",
            PatternKind::Leaves => "Hojas",
        }
    }
}

/// A two-colour motif repeated across the object, or a tile made from objects (Illustrator's
/// and CorelDRAW's patterns from a selection).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternFill {
    pub kind: PatternKind,
    pub fg: Rgba,
    pub bg: Rgba,
    /// The motif's size in points.
    pub scale: f64,
    /// Rotation in degrees.
    pub angle: f64,
    /// A tile drawn from objects instead of the motif (its width is `scale`).
    #[serde(default)]
    pub tile: Option<PatternTile>,
    /// Where the pattern starts, in points (moved on the canvas).
    #[serde(default)]
    pub offset: [f64; 2],
}

impl PatternFill {
    pub fn new(kind: PatternKind, fg: Rgba, bg: Rgba) -> PatternFill {
        PatternFill { kind, fg, bg, scale: 16.0, angle: 0.0, tile: None, offset: [0.0; 2] }
    }
}

/// One shape of a pattern tile, a motif or a symbol drawn without the document: its outline in
/// its own box, its fill and its stroke (paint and width).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotifShape {
    pub path: VPath,
    pub fill: Paint,
    #[serde(default)]
    pub stroke: Option<(Paint, f64)>,
}

/// A pattern's tile made from objects: shapes in a `w` × `h` box (or a picture), repeated.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PatternTile {
    pub name: String,
    pub w: f64,
    pub h: f64,
    pub shapes: Vec<MotifShape>,
    pub image: Option<Raster>,
}

/// The shape of the dots of a dot fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DotShape {
    #[default]
    Circle,
    Square,
    Diamond,
    Ring,
    Star,
    Heart,
    Line,
}

impl DotShape {
    pub const ALL: [DotShape; 7] = [DotShape::Circle, DotShape::Square, DotShape::Diamond, DotShape::Ring, DotShape::Star, DotShape::Heart, DotShape::Line];
    pub fn name(self) -> &'static str {
        match self {
            DotShape::Circle => "Círculos",
            DotShape::Square => "Cuadrados",
            DotShape::Diamond => "Rombos",
            DotShape::Ring => "Anillos",
            DotShape::Star => "Estrellas",
            DotShape::Heart => "Corazones",
            DotShape::Line => "Líneas",
        }
    }
}

/// Dots on a grid (CorelDRAW's halftone screens, Illustrator's dot patterns): their shape, size and
/// step, the grid's angle, rows shifted half a step, and a fade that shrinks them across the
/// object (a halftone gradient).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DotsFill {
    pub shape: DotShape,
    pub fg: Rgba,
    pub bg: Rgba,
    /// The dots' size in points.
    pub size: f64,
    /// The grid's step in points.
    pub spacing: f64,
    pub angle: f64,
    pub stagger: bool,
    /// 0: every dot the same; 1: they shrink to nothing across the object.
    pub fade: f64,
    pub fade_angle: f64,
    pub offset: [f64; 2],
}

impl Default for DotsFill {
    fn default() -> Self {
        DotsFill { shape: DotShape::Circle, fg: Rgba::BLACK, bg: Rgba::WHITE, size: 6.0, spacing: 10.0, angle: 45.0, stagger: true, fade: 0.0, fade_angle: 0.0, offset: [0.0; 2] }
    }
}

/// The patterns of a procedural fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProcKind {
    #[default]
    Fractal,
    Turbulence,
    Marble,
    Wood,
    Cells,
    Cracks,
    Spots,
    Camouflage,
    Rays,
    Spiral,
    Rings,
    Plasma,
    Fabric,
    Bark,
}

impl ProcKind {
    pub const ALL: [ProcKind; 14] = [
        ProcKind::Fractal,
        ProcKind::Turbulence,
        ProcKind::Marble,
        ProcKind::Wood,
        ProcKind::Cells,
        ProcKind::Cracks,
        ProcKind::Spots,
        ProcKind::Camouflage,
        ProcKind::Rays,
        ProcKind::Spiral,
        ProcKind::Rings,
        ProcKind::Plasma,
        ProcKind::Fabric,
        ProcKind::Bark,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ProcKind::Fractal => "Ruido fractal",
            ProcKind::Turbulence => "Turbulencia",
            ProcKind::Marble => "Mármol veteado",
            ProcKind::Wood => "Vetas de madera",
            ProcKind::Cells => "Celdas",
            ProcKind::Cracks => "Grietas",
            ProcKind::Spots => "Manchas",
            ProcKind::Camouflage => "Camuflaje",
            ProcKind::Rays => "Rayos",
            ProcKind::Spiral => "Espiral",
            ProcKind::Rings => "Ondas concéntricas",
            ProcKind::Plasma => "Plasma",
            ProcKind::Fabric => "Tejido",
            ProcKind::Bark => "Corteza",
        }
    }
}

/// A procedural fill (CorelDRAW's texture and PostScript fills): a pattern computed from its
/// settings, its values mapped to the colours of a gradient.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcFill {
    pub kind: ProcKind,
    pub colors: Gradient,
    /// The pattern's size in points.
    pub scale: f64,
    /// Octaves of detail, 1..=8.
    pub detail: u32,
    /// 0..=2 (1: as computed).
    pub contrast: f64,
    pub angle: f64,
    pub seed: u32,
    pub offset: [f64; 2],
}

impl Default for ProcFill {
    fn default() -> Self {
        ProcFill { kind: ProcKind::Fractal, colors: Gradient::linear(Rgba::hex(0x1D3557), Rgba::hex(0xF1FAEE)), scale: 80.0, detail: 5, contrast: 1.0, angle: 0.0, seed: 11, offset: [0.0; 2] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextureKind {
    Clouds,
    Marble,
    Wood,
    Granite,
    Waves,
    Cells,
    Sand,
    Paper,
    Cloth,
    Leather,
    Cork,
    Concrete,
    Rust,
    Terrazzo,
}

impl TextureKind {
    pub const ALL: [TextureKind; 14] = [
        TextureKind::Clouds,
        TextureKind::Marble,
        TextureKind::Wood,
        TextureKind::Granite,
        TextureKind::Waves,
        TextureKind::Cells,
        TextureKind::Sand,
        TextureKind::Paper,
        TextureKind::Cloth,
        TextureKind::Leather,
        TextureKind::Cork,
        TextureKind::Concrete,
        TextureKind::Rust,
        TextureKind::Terrazzo,
    ];
    pub fn name(self) -> &'static str {
        match self {
            TextureKind::Clouds => "Nubes",
            TextureKind::Marble => "Mármol",
            TextureKind::Wood => "Madera",
            TextureKind::Granite => "Granito",
            TextureKind::Waves => "Agua",
            TextureKind::Cells => "Células",
            TextureKind::Sand => "Arena",
            TextureKind::Paper => "Papel",
            TextureKind::Cloth => "Tela",
            TextureKind::Leather => "Cuero",
            TextureKind::Cork => "Corcho",
            TextureKind::Concrete => "Hormigón",
            TextureKind::Rust => "Óxido",
            TextureKind::Terrazzo => "Terrazo",
        }
    }
}

/// A procedural texture computed from noise (no picture is stored).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureFill {
    pub kind: TextureKind,
    pub a: Rgba,
    pub b: Rgba,
    /// The texture's grain in points.
    pub scale: f64,
    pub seed: u32,
    /// Where the texture starts, in points (moved on the canvas).
    #[serde(default)]
    pub offset: [f64; 2],
}

impl TextureFill {
    pub fn new(kind: TextureKind, a: Rgba, b: Rgba) -> TextureFill {
        TextureFill { kind, a, b, scale: 60.0, seed: 7, offset: [0.0; 2] }
    }
}

// ---------------------------------------------------------------------------------------------
// Outlines

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArrowHead {
    #[default]
    None,
    Triangle,
    Open,
    Circle,
    Square,
    Diamond,
    Bar,
}

/// A marker of its own at an end of a line or on its nodes (the arrowhead editor's, CorelDRAW's
/// way): an outline in units of the line's width with its tip at (0, 0) pointing along +x, and how
/// it sits: its size, offset along and across the line, turn, stretch, thickness and slant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marker {
    pub name: String,
    pub path: VPath,
    pub size: f64,
    pub dx: f64,
    pub dy: f64,
    /// Degrees.
    pub angle: f64,
    pub stretch: f64,
    pub thick: f64,
    /// Degrees.
    pub skew: f64,
    /// Mirrored across the line.
    pub flip: bool,
    /// Drawn as a line instead of filled.
    pub outline: bool,
}

impl Default for Marker {
    fn default() -> Self {
        Marker { name: String::new(), path: VPath::default(), size: 1.0, dx: 0.0, dy: 0.0, angle: 0.0, stretch: 1.0, thick: 1.0, skew: 0.0, flip: false, outline: false }
    }
}

impl Marker {
    /// Line-width units → the line's own units, for a tip at `tip` pointing along `dir`.
    pub fn transform(&self, tip: Point, dir: kurbo::Vec2, width: f64) -> Affine {
        let w = width.max(0.25);
        let ang = dir.y.atan2(dir.x);
        let skew = Affine::new([1.0, 0.0, self.skew.to_radians().tan(), 1.0, 0.0, 0.0]);
        let flip = if self.flip { Affine::scale_non_uniform(1.0, -1.0) } else { Affine::IDENTITY };
        Affine::translate(tip.to_vec2()) * Affine::rotate(ang) * Affine::translate((self.dx * w, self.dy * w)) * Affine::rotate(self.angle.to_radians()) * skew * flip * Affine::scale_non_uniform(self.size * self.stretch * w, self.size * self.thick * w)
    }
}

/// How a motif goes along a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MotifMode {
    /// Copies one after another (Illustrator's pattern brush).
    #[default]
    Repeat,
    /// One copy bent along the whole line (an art brush).
    Stretch,
    /// Copies scattered along it, sizes and turns varied (a scatter brush, CorelDRAW's sprayer).
    Scatter,
}

/// Vector or pixel motifs along a line instead of (or over) the line itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Motif {
    pub name: String,
    /// A vector motif in its own `w` × `h` box.
    pub shapes: Vec<MotifShape>,
    /// A picture instead.
    pub image: Option<Raster>,
    pub w: f64,
    pub h: f64,
    pub mode: MotifMode,
    /// The motif's height in line widths.
    pub size: f64,
    /// The gap between copies, as a share of a copy's length.
    pub spacing: f64,
    /// Copies turn with the line.
    pub rotate: bool,
    /// Scatter: how far copies stray from the line (in their heights) and how much their size and
    /// turn vary (0..1).
    pub scatter: f64,
    pub jitter: f64,
    pub seed: u32,
    /// The line is drawn under the motifs too.
    pub keep_line: bool,
    /// The motif takes the line's colour (Illustrator's tints) instead of its own.
    pub tint: bool,
}

impl Default for Motif {
    fn default() -> Self {
        Motif { name: String::new(), shapes: vec![], image: None, w: 1.0, h: 1.0, mode: MotifMode::Repeat, size: 1.0, spacing: 0.1, rotate: true, scatter: 0.0, jitter: 0.0, seed: 3, keep_line: false, tint: true }
    }
}

fn shape_of(b: BezPath) -> MotifShape {
    MotifShape { path: VPath::from_bez(&b), fill: Paint::Solid(Rgba::BLACK), stroke: None }
}

fn svg_shape(d: &str) -> MotifShape {
    shape_of(BezPath::from_svg(d).unwrap_or_default())
}

/// A leaf, 2 × 1 (the «Hojas» brush).
pub fn leaf_shape() -> MotifShape {
    svg_shape("M0 0.5 C0.6 -0.12 1.4 -0.12 2 0.5 C1.4 1.12 0.6 1.12 0 0.5 Z")
}

/// A five-pointed star, 1 × 1.
pub fn star_shape() -> MotifShape {
    let mut b = BezPath::new();
    for i in 0..10 {
        let t = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::PI / 5.0;
        let r = if i % 2 == 0 { 0.5 } else { 0.21 };
        let p = Point::new(0.5 + r * t.cos(), 0.5 + r * t.sin());
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close_path();
    shape_of(b)
}

/// A chain link, 2 × 1 (a ring: outline and hole).
pub fn link_shape() -> MotifShape {
    let mut b = kurbo::RoundedRect::new(0.05, 0.12, 1.95, 0.88, 0.38).to_path(0.01);
    for el in kurbo::RoundedRect::new(0.42, 0.36, 1.58, 0.64, 0.14).to_path(0.01).elements() {
        b.push(*el);
    }
    shape_of(b)
}

/// A round dot, 1 × 1.
pub fn dot_shape() -> MotifShape {
    shape_of(kurbo::Circle::new((0.5, 0.5), 0.42).to_path(0.01))
}

/// Two bands crossing, 2 × 1 (a braid when repeated).
pub fn braid_shapes() -> Vec<MotifShape> {
    vec![svg_shape("M0 0.08 C0.7 0.08 1.3 0.62 2 0.62 L2 0.92 C1.3 0.92 0.7 0.38 0 0.38 Z"), svg_shape("M0 0.62 C0.7 0.62 1.3 0.08 2 0.08 L2 0.38 C1.3 0.38 0.7 0.92 0 0.92 Z")]
}

/// A hand-drawn arrow, 6 × 1 (bent along a whole line).
pub fn arrow_body_shape() -> MotifShape {
    svg_shape("M0 0.46 C1.5 0.43 3 0.42 4.55 0.4 L4.4 0.08 L6 0.5 L4.4 0.92 L4.55 0.6 C3 0.58 1.5 0.57 0 0.54 Z")
}

impl Marker {
    /// A built-in arrowhead as a marker of its own (to edit in the arrowhead editor).
    pub fn from_arrow(kind: ArrowHead) -> Marker {
        let b = crate::strokes::arrow_head(kind, Point::ZERO, kurbo::Vec2::new(1.0, 0.0), 1.0);
        Marker { name: kind.name().to_string(), path: VPath::from_bez(&b), ..Default::default() }
    }
}

impl ArrowHead {
    pub const ALL: [ArrowHead; 7] = [ArrowHead::None, ArrowHead::Triangle, ArrowHead::Open, ArrowHead::Circle, ArrowHead::Square, ArrowHead::Diamond, ArrowHead::Bar];
    pub fn name(self) -> &'static str {
        match self {
            ArrowHead::None => "Ninguna",
            ArrowHead::Triangle => "Flecha",
            ArrowHead::Open => "Flecha abierta",
            ArrowHead::Circle => "Círculo",
            ArrowHead::Square => "Cuadrado",
            ArrowHead::Diamond => "Rombo",
            ArrowHead::Bar => "Barra",
        }
    }
}

/// A calligraphic pen: the angle of its nib (degrees) and how thin it gets across (0..1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nib {
    pub angle: f64,
    pub thin: f64,
}

// ---------------------------------------------------------------------------------------------
// Vector effects (live: the object keeps its own geometry)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fade {
    pub radial: bool,
    /// Opacity at the start and at the end (0..1).
    pub from: f32,
    pub to: f32,
    /// In the object's box (0..1).
    pub start: [f64; 2],
    pub end: [f64; 2],
}

impl Default for Fade {
    fn default() -> Self {
        Fade { radial: false, from: 1.0, to: 0.0, start: [0.0, 0.5], end: [1.0, 0.5] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extrude {
    /// How far the sides go, in points, and in which direction (degrees, 0 = right, 90 = down).
    pub depth: f64,
    pub angle: f64,
    pub color: Rgba,
    /// How much darker the faces turned away from the light get (0..1).
    pub shade: f32,
}

impl Default for Extrude {
    fn default() -> Self {
        Extrude { depth: 24.0, angle: 45.0, color: Rgba::hex(0x3B2A7A), shade: 0.45 }
    }
}

pub const ENVELOPE_IDENTITY: [[f64; 2]; 8] = [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0], [0.0, 1.0], [0.0, 0.5]];
pub const PERSPECTIVE_IDENTITY: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VectorFx {
    pub fade: Option<Fade>,
    pub extrude: Option<Extrude>,
    /// Envelope: where the box's corners and side midpoints go, in box units (TL, T, TR, R, BR,
    /// B, BL, L); the sides bend through their midpoints.
    pub envelope: Option<[[f64; 2]; 8]>,
    /// Perspective: where the box's corners go, in box units (TL, TR, BR, BL).
    pub perspective: Option<[[f64; 2]; 4]>,
}

impl VectorFx {
    pub fn any(&self) -> bool {
        self.fade.is_some() || self.extrude.is_some() || self.warps()
    }
    pub fn warps(&self) -> bool {
        self.envelope.is_some() || self.perspective.is_some()
    }
    /// Where (u, v) of the box (0..1) goes after the envelope and the perspective, in box units.
    pub fn warp_uv(&self, u: f64, v: f64) -> (f64, f64) {
        let (mut x, mut y) = (u, v);
        if let Some(e) = &self.envelope {
            let p = |i: usize| Point::new(e[i][0], e[i][1]);
            // Quadratic sides through their midpoints, blended as a Coons patch.
            let quad = |a: Point, m: Point, b: Point, t: f64| {
                let c = Point::new(2.0 * m.x - (a.x + b.x) / 2.0, 2.0 * m.y - (a.y + b.y) / 2.0);
                let s = 1.0 - t;
                Point::new(s * s * a.x + 2.0 * s * t * c.x + t * t * b.x, s * s * a.y + 2.0 * s * t * c.y + t * t * b.y)
            };
            let (tl, tm, tr, rm, br, bm, bl, lm) = (p(0), p(1), p(2), p(3), p(4), p(5), p(6), p(7));
            let top = quad(tl, tm, tr, x);
            let bottom = quad(bl, bm, br, x);
            let left = quad(tl, lm, bl, y);
            let right = quad(tr, rm, br, y);
            let corners = Point::new(
                (1.0 - x) * (1.0 - y) * tl.x + x * (1.0 - y) * tr.x + (1.0 - x) * y * bl.x + x * y * br.x,
                (1.0 - x) * (1.0 - y) * tl.y + x * (1.0 - y) * tr.y + (1.0 - x) * y * bl.y + x * y * br.y,
            );
            let nx = (1.0 - y) * top.x + y * bottom.x + (1.0 - x) * left.x + x * right.x - corners.x;
            let ny = (1.0 - y) * top.y + y * bottom.y + (1.0 - x) * left.y + x * right.y - corners.y;
            x = nx;
            y = ny;
        }
        if let Some(q) = &self.perspective {
            let h = homography(q);
            let w = h[6] * x + h[7] * y + 1.0;
            let (nx, ny) = ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w);
            x = nx;
            y = ny;
        }
        (x, y)
    }
    /// A path bent by the envelope and perspective, inside its box `b` (local units).
    pub fn warp_path(&self, path: &BezPath, b: Rect) -> BezPath {
        if !self.warps() || b.width() <= 1e-9 || b.height() <= 1e-9 {
            return path.clone();
        }
        let tol = (b.width().max(b.height()) * 0.0015).max(0.01);
        let map = |p: Point| {
            let (u, v) = self.warp_uv((p.x - b.x0) / b.width(), (p.y - b.y0) / b.height());
            Point::new(b.x0 + u * b.width(), b.y0 + v * b.height())
        };
        let mut out = BezPath::new();
        kurbo::flatten(path.elements().iter().copied(), tol, |el| match el {
            PathEl::MoveTo(p) => out.move_to(map(p)),
            PathEl::LineTo(p) => out.line_to(map(p)),
            PathEl::ClosePath => out.close_path(),
            _ => {}
        });
        out
    }
    /// The box after warping (bounds of its edges), in local units.
    pub fn warped_box(&self, b: Rect) -> Rect {
        if !self.warps() {
            return b;
        }
        let mut r: Option<Rect> = None;
        for i in 0..=16 {
            let t = i as f64 / 16.0;
            for (u, v) in [(t, 0.0), (t, 1.0), (0.0, t), (1.0, t)] {
                let (x, y) = self.warp_uv(u, v);
                let p = Point::new(b.x0 + x * b.width(), b.y0 + y * b.height());
                let pr = Rect::from_points(p, p);
                r = Some(r.map(|q| q.union(pr)).unwrap_or(pr));
            }
        }
        r.unwrap_or(b)
    }
}

/// The projective map from the unit square to the quad `q` (TL, TR, BR, BL): a..h of
/// x' = (a x + b y + c) / (g x + h y + 1), y' = (d x + e y + f) / (g x + h y + 1).
pub fn homography(q: &[[f64; 2]; 4]) -> [f64; 8] {
    let (x0, y0, x1, y1, x2, y2, x3, y3) = (q[0][0], q[0][1], q[1][0], q[1][1], q[2][0], q[2][1], q[3][0], q[3][1]);
    let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let (g, h) = if dx3.abs() < 1e-12 && dy3.abs() < 1e-12 {
        (0.0, 0.0)
    } else {
        let den = dx1 * dy2 - dx2 * dy1;
        if den.abs() < 1e-12 {
            (0.0, 0.0)
        } else {
            ((dx3 * dy2 - dx2 * dy3) / den, (dx1 * dy3 - dx3 * dy1) / den)
        }
    };
    [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h]
}

// ---------------------------------------------------------------------------------------------
// Tables

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableData {
    pub w: f64,
    pub h: f64,
    pub rows: usize,
    pub cols: usize,
    /// Column widths and row heights as fractions of the table (each list adds up to 1).
    pub col_w: Vec<f64>,
    pub row_h: Vec<f64>,
    /// The cells' text, row by row.
    pub cells: Vec<String>,
    pub family: String,
    pub style: String,
    pub size: f64,
    pub color: Rgba,
    pub align: Align,
    pub header: bool,
    pub header_fill: Rgba,
    pub header_color: Rgba,
    /// Every other body row tinted.
    pub stripe: Option<Rgba>,
    pub fill: Rgba,
    pub border: Rgba,
    pub border_w: f64,
    pub pad: f64,
}

impl TableData {
    pub fn new(w: f64, h: f64, rows: usize, cols: usize) -> TableData {
        let (rows, cols) = (rows.clamp(1, 200), cols.clamp(1, 50));
        let mut cells = vec![String::new(); rows * cols];
        for c in 0..cols {
            cells[c] = format!("Columna {}", c + 1);
        }
        TableData {
            w,
            h,
            rows,
            cols,
            col_w: vec![1.0 / cols as f64; cols],
            row_h: vec![1.0 / rows as f64; rows],
            cells,
            family: "Avenir Next".into(),
            style: "Regular".into(),
            size: 10.0,
            color: Rgba::hex(0x1D1D1F),
            align: Align::Left,
            header: true,
            header_fill: Rgba::hex(0x5A22B8),
            header_color: Rgba::WHITE,
            stripe: Some(Rgba::hex(0xF1ECFB)),
            fill: Rgba::WHITE,
            border: Rgba::hex(0xBDB3D6),
            border_w: 0.75,
            pad: 4.0,
        }
    }
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.cells.get(r * self.cols + c).map(|s| s.as_str()).unwrap_or("")
    }
    pub fn set_cell(&mut self, r: usize, c: usize, text: &str) {
        if r < self.rows && c < self.cols {
            self.cells[r * self.cols + c] = text.to_string();
        }
    }
    pub fn col_x(&self, c: usize) -> f64 {
        self.col_w.iter().take(c).sum::<f64>() * self.w
    }
    pub fn row_y(&self, r: usize) -> f64 {
        self.row_h.iter().take(r).sum::<f64>() * self.h
    }
    pub fn cell_rect(&self, r: usize, c: usize) -> Rect {
        Rect::new(self.col_x(c), self.row_y(r), self.col_x(c + 1), self.row_y(r + 1))
    }
    /// The cell under a point in the table's own coordinates.
    pub fn cell_at(&self, p: Point) -> Option<(usize, usize)> {
        if p.x < 0.0 || p.y < 0.0 || p.x > self.w || p.y > self.h {
            return None;
        }
        let c = (0..self.cols).find(|&c| p.x <= self.col_x(c + 1)).unwrap_or(self.cols - 1);
        let r = (0..self.rows).find(|&r| p.y <= self.row_y(r + 1)).unwrap_or(self.rows - 1);
        Some((r, c))
    }
    fn even(v: &mut Vec<f64>, n: usize) {
        *v = vec![1.0 / n as f64; n];
    }
    pub fn insert_row(&mut self, at: usize) {
        let at = at.min(self.rows);
        for c in (0..self.cols).rev() {
            self.cells.insert(at * self.cols, String::new());
            let _ = c;
        }
        self.rows += 1;
        Self::even(&mut self.row_h, self.rows);
    }
    pub fn delete_row(&mut self, at: usize) {
        if self.rows <= 1 || at >= self.rows {
            return;
        }
        self.cells.drain(at * self.cols..(at + 1) * self.cols);
        self.rows -= 1;
        Self::even(&mut self.row_h, self.rows);
    }
    pub fn insert_col(&mut self, at: usize) {
        let at = at.min(self.cols);
        for r in (0..self.rows).rev() {
            self.cells.insert(r * self.cols + at, String::new());
        }
        self.cols += 1;
        Self::even(&mut self.col_w, self.cols);
    }
    pub fn delete_col(&mut self, at: usize) {
        if self.cols <= 1 || at >= self.cols {
            return;
        }
        for r in (0..self.rows).rev() {
            self.cells.remove(r * self.cols + at);
        }
        self.cols -= 1;
        Self::even(&mut self.col_w, self.cols);
    }
    /// Sets the size to `rows` × `cols`, keeping what fits.
    pub fn resize_grid(&mut self, rows: usize, cols: usize) {
        while self.rows < rows {
            self.insert_row(self.rows);
        }
        while self.rows > rows.max(1) {
            self.delete_row(self.rows - 1);
        }
        while self.cols < cols {
            self.insert_col(self.cols);
        }
        while self.cols > cols.max(1) {
            self.delete_col(self.cols - 1);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Connectors

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConnStyle {
    Straight,
    Elbow,
    Curved,
}

impl ConnStyle {
    pub fn name(self) -> &'static str {
        match self {
            ConnStyle::Straight => "Conector recto",
            ConnStyle::Elbow => "Conector en ángulo recto",
            ConnStyle::Curved => "Conector curvo",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            ConnStyle::Straight => "connector-straight",
            ConnStyle::Elbow => "connector-elbow",
            ConnStyle::Curved => "connector-curved",
        }
    }
}

/// A line from `a` to `b` (the shape's own coordinates) that follows the objects it joins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectorData {
    pub style: ConnStyle,
    pub a: [f64; 2],
    pub b: [f64; 2],
    #[serde(default)]
    pub from: Option<u64>,
    #[serde(default)]
    pub to: Option<u64>,
}

impl ConnectorData {
    pub fn path(&self) -> BezPath {
        let (a, b) = (Point::new(self.a[0], self.a[1]), Point::new(self.b[0], self.b[1]));
        let mut p = BezPath::new();
        p.move_to(a);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        match self.style {
            ConnStyle::Straight => p.line_to(b),
            ConnStyle::Elbow => {
                if dx.abs() >= dy.abs() {
                    let mx = a.x + dx / 2.0;
                    p.line_to((mx, a.y));
                    p.line_to((mx, b.y));
                } else {
                    let my = a.y + dy / 2.0;
                    p.line_to((a.x, my));
                    p.line_to((b.x, my));
                }
                p.line_to(b);
            }
            ConnStyle::Curved => {
                if dx.abs() >= dy.abs() {
                    p.curve_to((a.x + dx / 2.0, a.y), (a.x + dx / 2.0, b.y), (b.x, b.y));
                } else {
                    p.curve_to((a.x, a.y + dy / 2.0), (b.x, a.y + dy / 2.0), (b.x, b.y));
                }
            }
        }
        p
    }
}

impl crate::model::Document {
    /// Moves the ends of connectors attached to objects onto those objects' edges (after the
    /// objects moved); an end whose object is gone stays where it was.
    pub fn update_connectors(&mut self) {
        use crate::model::{Geom, Kind, Node};
        use std::collections::HashMap;
        fn collect(n: &Node, map: &mut HashMap<u64, Rect>) {
            if !matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Connector(_))) {
                if let Some(b) = n.page_bounds() {
                    map.insert(n.id, b);
                }
            }
            for c in &n.children {
                collect(c, map);
            }
        }
        fn fix(n: &mut Node, map: &HashMap<u64, Rect>) {
            if let Kind::Shape(s) = &mut n.kind {
                if let Geom::Connector(c) = &mut s.geom {
                    if c.from.is_some() || c.to.is_some() {
                        let xf = s.xf.a();
                        let inv = xf.inverse();
                        let (pa, pb) = (xf * Point::new(c.a[0], c.a[1]), xf * Point::new(c.b[0], c.b[1]));
                        let ra = c.from.and_then(|id| map.get(&id)).copied();
                        let rb = c.to.and_then(|id| map.get(&id)).copied();
                        if ra.is_none() {
                            c.from = None;
                        }
                        if rb.is_none() {
                            c.to = None;
                        }
                        let (ta, tb) = (ra.map(|r| r.center()).unwrap_or(pa), rb.map(|r| r.center()).unwrap_or(pb));
                        let na = ra.map(|r| box_exit(r, tb)).unwrap_or(pa);
                        let nb = rb.map(|r| box_exit(r, ta)).unwrap_or(pb);
                        let (la, lb) = (inv * na, inv * nb);
                        c.a = [la.x, la.y];
                        c.b = [lb.x, lb.y];
                    }
                }
            }
            for ch in &mut n.children {
                fix(ch, map);
            }
        }
        for pages in [&mut self.pages, &mut self.masters] {
            for page in pages.iter_mut() {
                let mut map = HashMap::new();
                for l in &page.layers {
                    collect(l, &mut map);
                }
                for l in &mut page.layers {
                    fix(l, &map);
                }
            }
        }
    }
}

/// Where the line from `r`'s centre towards `toward` leaves `r`.
pub fn box_exit(r: Rect, toward: Point) -> Point {
    let c = r.center();
    let d = toward - c;
    if d.hypot() < 1e-9 {
        return c;
    }
    let tx = if d.x.abs() > 1e-12 { (r.width() / 2.0) / d.x.abs() } else { f64::INFINITY };
    let ty = if d.y.abs() > 1e-12 { (r.height() / 2.0) / d.y.abs() } else { f64::INFINITY };
    let t = tx.min(ty).min(1.0);
    c + d * t
}

// ---------------------------------------------------------------------------------------------
// The Shape and Flowchart tools' extra shapes (unit box, y down)

pub(crate) fn more_shapes(k: ShapeKind, a: f64) -> BezPath {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let mut b = BezPath::new();
    let poly = |b: &mut BezPath, pts: &[(f64, f64)]| {
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                b.move_to(*p);
            } else {
                b.line_to(*p);
            }
        }
        b.close_path();
    };
    let ellipse = |b: &mut BezPath, r: Rect, reverse: bool| {
        let e = kurbo::Ellipse::from_rect(r).to_path(0.002);
        let e = if reverse { e.reverse_subpaths() } else { e };
        for el in e.elements() {
            b.push(*el);
        }
        if !matches!(b.elements().last(), Some(PathEl::ClosePath)) {
            b.close_path();
        }
    };
    let k_ = 0.552_284_75;
    match k {
        ShapeKind::Cross => {
            let t = (a / 100.0).clamp(0.1, 0.9) / 2.0;
            let (l, r) = (0.5 - t, 0.5 + t);
            poly(&mut b, &[(l, 0.0), (r, 0.0), (r, l), (1.0, l), (1.0, r), (r, r), (r, 1.0), (l, 1.0), (l, r), (0.0, r), (0.0, l), (l, l)]);
        }
        ShapeKind::Lightning => poly(&mut b, &[(0.58, 0.0), (0.12, 0.56), (0.45, 0.56), (0.32, 1.0), (0.88, 0.38), (0.54, 0.38), (0.72, 0.0)]),
        ShapeKind::Smiley => {
            ellipse(&mut b, Rect::new(0.0, 0.0, 1.0, 1.0), false);
            ellipse(&mut b, Rect::new(0.28, 0.26, 0.4, 0.44), true);
            ellipse(&mut b, Rect::new(0.6, 0.26, 0.72, 0.44), true);
            // The smile (a hole), from the setting: 0 sad, 50 straight, 100 smiling.
            let s = (a / 100.0).clamp(0.0, 1.0) * 2.0 - 1.0;
            let (y, d) = (0.64, 0.16 * s);
            b.move_to((0.26, y));
            b.curve_to((0.38, y + d), (0.62, y + d), (0.74, y));
            b.curve_to((0.62, y + d + 0.12), (0.38, y + d + 0.12), (0.26, y));
            b.close_path();
        }
        ShapeKind::Burst => {
            let n = (a.round() as usize).clamp(6, 40);
            let mut pts = vec![];
            for i in 0..n * 2 {
                let t = -FRAC_PI_2 + i as f64 * TAU / (n * 2) as f64;
                // Uneven spikes, the same every time.
                let jag = 0.78 + 0.22 * (((i * 7919) % 13) as f64 / 12.0);
                let r = if i % 2 == 0 { 0.5 * jag } else { 0.5 * 0.62 * (0.9 + 0.1 * ((i * 31 % 7) as f64 / 6.0)) };
                pts.push((0.5 + r * t.cos(), 0.5 + r * t.sin()));
            }
            poly(&mut b, &pts);
            b = fit(b);
        }
        ShapeKind::DoubleArrow => {
            let h = (a / 100.0).clamp(0.05, 0.45);
            poly(&mut b, &[(0.0, 0.5), (h, 0.0), (h, 0.3), (1.0 - h, 0.3), (1.0 - h, 0.0), (1.0, 0.5), (1.0 - h, 1.0), (1.0 - h, 0.7), (h, 0.7), (h, 1.0)]);
        }
        ShapeKind::CalloutRound => {
            let tx = (a / 100.0).clamp(0.15, 0.85);
            let e = kurbo::Ellipse::from_rect(Rect::new(0.0, 0.0, 1.0, 0.8));
            // The ellipse from just right of the tail round to just left of it, then the tail.
            let (c, rx, ry) = (Point::new(0.5, 0.4), 0.5, 0.4);
            let ang = |x: f64| ((x - c.x) / rx).clamp(-1.0, 1.0).acos();
            let (a0, a1) = (ang((tx + 0.08).min(0.95)), ang((tx - 0.08).max(0.05)));
            let start = Point::new(c.x + rx * a0.cos(), c.y + ry * a0.sin());
            b.move_to(start);
            let arc = kurbo::Arc::new(c, (rx, ry), a0, -(TAU - (a1 - a0)), 0.0);
            arc.to_cubic_beziers(0.001, |p1, p2, p| b.curve_to(p1, p2, p));
            b.line_to(((tx - 0.14).max(0.0), 1.0));
            b.close_path();
            let _ = e;
        }
        ShapeKind::CalloutCloud => {
            let mut cloud = ShapeKind::Cloud.unit_path(7.0);
            cloud.apply_affine(Affine::translate((0.0, 0.0)) * Affine::scale_non_uniform(1.0, 0.76));
            for el in cloud.elements() {
                b.push(*el);
            }
            let tx = (a / 100.0).clamp(0.1, 0.9);
            for (i, r) in [0.06, 0.04, 0.025].iter().enumerate() {
                let cx = tx - 0.05 * i as f64;
                let cy = 0.8 + 0.07 * i as f64;
                ellipse(&mut b, Rect::new(cx - r, cy - r, cx + r, cy + r), false);
            }
        }
        ShapeKind::FlowProcess => poly(&mut b, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        ShapeKind::FlowDecision => poly(&mut b, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        ShapeKind::FlowTerminator => {
            let r = kurbo::RoundedRect::new(0.0, 0.0, 1.0, 1.0, 0.5).to_path(0.002);
            for el in r.elements() {
                b.push(*el);
            }
        }
        ShapeKind::FlowData => poly(&mut b, &[(0.2, 0.0), (1.0, 0.0), (0.8, 1.0), (0.0, 1.0)]),
        ShapeKind::FlowDocument => {
            b.move_to((0.0, 0.0));
            b.line_to((1.0, 0.0));
            b.line_to((1.0, 0.85));
            b.curve_to((0.75, 0.7), (0.5, 0.78), (0.42, 0.88));
            b.curve_to((0.3, 1.02), (0.12, 1.02), (0.0, 0.9));
            b.close_path();
            b = fit(b);
        }
        ShapeKind::FlowPredefined => {
            poly(&mut b, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
            // The inner side lines, as thin bars.
            poly(&mut b, &[(0.1, 0.0), (0.12, 0.0), (0.12, 1.0), (0.1, 1.0)]);
            poly(&mut b, &[(0.88, 0.0), (0.9, 0.0), (0.9, 1.0), (0.88, 1.0)]);
        }
        ShapeKind::FlowManualInput => poly(&mut b, &[(0.0, 0.3), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        ShapeKind::FlowPreparation => poly(&mut b, &[(0.2, 0.0), (0.8, 0.0), (1.0, 0.5), (0.8, 1.0), (0.2, 1.0), (0.0, 0.5)]),
        ShapeKind::FlowDatabase => {
            let e = 0.12;
            b.move_to((0.0, e));
            b.curve_to((0.0, e - e * k_), (0.5 - 0.5 * k_, 0.0), (0.5, 0.0));
            b.curve_to((0.5 + 0.5 * k_, 0.0), (1.0, e - e * k_), (1.0, e));
            b.line_to((1.0, 1.0 - e));
            b.curve_to((1.0, 1.0 - e + e * k_), (0.5 + 0.5 * k_, 1.0), (0.5, 1.0));
            b.curve_to((0.5 - 0.5 * k_, 1.0), (0.0, 1.0 - e + e * k_), (0.0, 1.0 - e));
            b.close_path();
            // The lid's front edge.
            b.move_to((0.0, e));
            b.curve_to((0.0, e + e * k_), (0.5 - 0.5 * k_, 2.0 * e), (0.5, 2.0 * e));
            b.curve_to((0.5 + 0.5 * k_, 2.0 * e), (1.0, e + e * k_), (1.0, e));
            b.curve_to((1.0, e + e * k_ + 0.02), (0.5 + 0.5 * k_, 2.0 * e + 0.02), (0.5, 2.0 * e + 0.02));
            b.curve_to((0.5 - 0.5 * k_, 2.0 * e + 0.02), (0.0, e + e * k_ + 0.02), (0.0, e));
            b.close_path();
        }
        ShapeKind::FlowConnector => ellipse(&mut b, Rect::new(0.0, 0.0, 1.0, 1.0), false),
        ShapeKind::FlowOffPage => poly(&mut b, &[(0.0, 0.0), (1.0, 0.0), (1.0, 0.65), (0.5, 1.0), (0.0, 0.65)]),
        ShapeKind::FlowDelay => {
            b.move_to((0.0, 0.0));
            b.line_to((0.5, 0.0));
            b.curve_to((0.5 + 0.5 * k_, 0.0), (1.0, 0.5 - 0.5 * k_), (1.0, 0.5));
            b.curve_to((1.0, 0.5 + 0.5 * k_), (0.5 + 0.5 * k_, 1.0), (0.5, 1.0));
            b.line_to((0.0, 1.0));
            b.close_path();
        }
        ShapeKind::FlowManualOp => poly(&mut b, &[(0.0, 0.0), (1.0, 0.0), (0.8, 1.0), (0.2, 1.0)]),
        ShapeKind::FlowDisplay => {
            b.move_to((0.0, 0.5));
            b.line_to((0.2, 0.0));
            b.line_to((0.8, 0.0));
            b.curve_to((0.92, 0.0), (1.0, 0.25), (1.0, 0.5));
            b.curve_to((1.0, 0.75), (0.92, 1.0), (0.8, 1.0));
            b.line_to((0.2, 1.0));
            b.close_path();
        }
        other => b = crate::shapes2::figure(other, a),
    }
    b
}

/// Stretches a path so its bounds fill the unit box.
pub(crate) fn fit(mut b: BezPath) -> BezPath {
    let r = b.bounding_box();
    if r.width() > 1e-9 && r.height() > 1e-9 {
        b.apply_affine(Affine::scale_non_uniform(1.0 / r.width(), 1.0 / r.height()) * Affine::translate((-r.x0, -r.y0)));
    }
    b
}
