//! PressCraft's document: pages (or artboards) with layers of vector shapes, text frames, pixel
//! layers and adjustment layers; stories that flow through threaded text frames; paragraph and
//! character styles; swatches; master pages. One model serves the studios (Vector,
//! Layout, Pixel), as one document does in Affinity's unified app.
//!
//! Geometry is in points (1/72 in). Pixel layers carry their own pixel grid and a transform that
//! places those pixels on the page.

use kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub use crate::model_ext::*;

// ---------------------------------------------------------------------------------------------
// Colour

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Rgba = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const CLEAR: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    pub fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
    }
    pub fn hex(h: u32) -> Rgba {
        Rgba::rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
    }
    pub fn with_a(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }
    pub fn to_u8(self) -> [u8; 4] {
        let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        [c(self.r), c(self.g), c(self.b), c(self.a)]
    }
    pub fn from_u8(c: [u8; 4]) -> Rgba {
        Rgba { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: c[3] as f32 / 255.0 }
    }
    pub fn to_hex(self) -> String {
        let [r, g, b, _] = self.to_u8();
        format!("{r:02X}{g:02X}{b:02X}")
    }
    pub fn parse_hex(s: &str) -> Option<Rgba> {
        let s = s.trim().trim_start_matches('#');
        let v = u32::from_str_radix(s, 16).ok()?;
        match s.len() {
            6 => Some(Rgba::hex(v)),
            3 => {
                let (r, g, b) = ((v >> 8) & 15, (v >> 4) & 15, v & 15);
                Some(Rgba::rgb((r * 17) as u8, (g * 17) as u8, (b * 17) as u8))
            }
            _ => None,
        }
    }
    /// Naive device CMYK (0..1) of this colour, as print apps show it without a colour profile.
    pub fn to_cmyk(self) -> [f32; 4] {
        let k = 1.0 - self.r.max(self.g).max(self.b);
        if k >= 0.9999 {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let d = 1.0 - k;
        [(1.0 - self.r - k) / d, (1.0 - self.g - k) / d, (1.0 - self.b - k) / d, k]
    }
    pub fn from_cmyk(c: [f32; 4]) -> Rgba {
        Rgba { r: (1.0 - c[0]) * (1.0 - c[3]), g: (1.0 - c[1]) * (1.0 - c[3]), b: (1.0 - c[2]) * (1.0 - c[3]), a: 1.0 }
    }
    pub fn to_hsv(self) -> [f32; 3] {
        let (r, g, b) = (self.r, self.g, self.b);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d == 0.0 {
            0.0
        } else if max == r {
            60.0 * (((g - b) / d).rem_euclid(6.0))
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        let s = if max == 0.0 { 0.0 } else { d / max };
        [h, s, max]
    }
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Rgba {
        let c = v * s;
        let hp = (h.rem_euclid(360.0)) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as i32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        Rgba { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn lerp(self, o: Rgba, t: f32) -> Rgba {
        Rgba { r: self.r + (o.r - self.r) * t, g: self.g + (o.g - self.g) * t, b: self.b + (o.b - self.b) * t, a: self.a + (o.a - self.a) * t }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swatch {
    pub name: String,
    pub color: Rgba,
    /// Shown and exported as process CMYK (print documents).
    #[serde(default)]
    pub cmyk: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    pub stops: Vec<(f32, Rgba)>,
    /// Start and end in the object's own box, 0..1 (radial: centre and a point on the edge).
    pub start: [f64; 2],
    pub end: [f64; 2],
}

impl Gradient {
    pub fn linear(a: Rgba, b: Rgba) -> Gradient {
        Gradient { stops: vec![(0.0, a), (1.0, b)], start: [0.0, 0.5], end: [1.0, 0.5] }
    }
    pub fn radial(a: Rgba, b: Rgba) -> Gradient {
        Gradient { stops: vec![(0.0, a), (1.0, b)], start: [0.5, 0.5], end: [1.0, 0.5] }
    }
    pub fn color_at(&self, t: f32) -> Rgba {
        if self.stops.is_empty() {
            return Rgba::BLACK;
        }
        let mut prev = self.stops[0];
        if t <= prev.0 {
            return prev.1;
        }
        for &s in &self.stops[1..] {
            if t <= s.0 {
                let span = (s.0 - prev.0).max(1e-6);
                return prev.1.lerp(s.1, (t - prev.0) / span);
            }
            prev = s;
        }
        prev.1
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Paint {
    None,
    Solid(Rgba),
    Linear(Gradient),
    /// Elliptical: from the centre (start) to the edge (end).
    Radial(Gradient),
    /// Conical: the colours sweep round the centre (start), beginning towards `end`.
    Conical(Gradient),
    /// Square (rectangular): squares growing from the centre (start) to `end`.
    Square(Gradient),
    /// Shaped: follows the object's own outline, from the edge (first stop) to the middle.
    Shaped(Gradient),
    Mesh(Mesh),
    Pattern(PatternFill),
    Texture(TextureFill),
}

impl Paint {
    pub fn is_none(&self) -> bool {
        matches!(self, Paint::None)
    }
    /// A representative colour (for chips and thumbnails).
    pub fn main_color(&self) -> Option<Rgba> {
        match self {
            Paint::None => None,
            Paint::Solid(c) => Some(*c),
            Paint::Linear(g) | Paint::Radial(g) | Paint::Conical(g) | Paint::Square(g) | Paint::Shaped(g) => g.stops.first().map(|s| s.1),
            Paint::Mesh(m) => m.colors.first().copied(),
            Paint::Pattern(p) => Some(p.fg),
            Paint::Texture(t) => Some(t.a),
        }
    }
    /// The gradient of any gradient fill.
    pub fn gradient(&self) -> Option<&Gradient> {
        match self {
            Paint::Linear(g) | Paint::Radial(g) | Paint::Conical(g) | Paint::Square(g) | Paint::Shaped(g) => Some(g),
            _ => None,
        }
    }
    pub fn gradient_mut(&mut self) -> Option<&mut Gradient> {
        match self {
            Paint::Linear(g) | Paint::Radial(g) | Paint::Conical(g) | Paint::Square(g) | Paint::Shaped(g) => Some(g),
            _ => None,
        }
    }
    /// The colour at (u, v) of the object's box (0..1), for chips and previews (shaped gradients
    /// are shown as radial ones).
    pub fn sample(&self, u: f64, v: f64) -> Rgba {
        let g_at = |g: &Gradient, t: f64| g.color_at(t.clamp(0.0, 1.0) as f32);
        match self {
            Paint::None => Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 },
            Paint::Solid(c) => *c,
            Paint::Linear(g) => {
                let (dx, dy) = (g.end[0] - g.start[0], g.end[1] - g.start[1]);
                let l2 = (dx * dx + dy * dy).max(1e-9);
                g_at(g, ((u - g.start[0]) * dx + (v - g.start[1]) * dy) / l2)
            }
            Paint::Radial(g) | Paint::Shaped(g) => {
                let r = ((g.end[0] - g.start[0]).powi(2) + (g.end[1] - g.start[1]).powi(2)).sqrt().max(1e-9);
                g_at(g, ((u - g.start[0]).powi(2) + (v - g.start[1]).powi(2)).sqrt() / r)
            }
            Paint::Conical(g) => {
                let a0 = (g.end[1] - g.start[1]).atan2(g.end[0] - g.start[0]);
                let a = (v - g.start[1]).atan2(u - g.start[0]);
                g_at(g, (a - a0).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU)
            }
            Paint::Square(g) => {
                let r = ((g.end[0] - g.start[0]).abs().max((g.end[1] - g.start[1]).abs())).max(1e-9);
                g_at(g, (u - g.start[0]).abs().max((v - g.start[1]).abs()) / r)
            }
            Paint::Mesh(m) => m.color_at(u, v),
            Paint::Pattern(p) => {
                if ((u * 8.0).floor() as i64 + (v * 8.0).floor() as i64) % 2 == 0 {
                    p.fg
                } else {
                    p.bg
                }
            }
            Paint::Texture(t) => t.a.lerp(t.b, (((u * 9.0).sin() * (v * 7.0).cos() + 1.0) / 2.0) as f32),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Strokes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cap {
    Butt,
    Round,
    Square,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub paint: Paint,
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
    pub miter: f64,
    /// Dash and gap lengths in multiples of the width (empty: solid).
    pub dash: Vec<f64>,
    /// Inside, centred on or outside the outline (closed shapes).
    #[serde(default)]
    pub align: StrokeAlign,
    /// Arrowheads at the start and end of open paths.
    #[serde(default)]
    pub start_arrow: ArrowHead,
    #[serde(default)]
    pub end_arrow: ArrowHead,
    /// A calligraphic pen: the width changes with the direction of the line.
    #[serde(default)]
    pub nib: Option<Nib>,
    /// Variable width: the width at the start, middle and end, as fractions of `width`.
    #[serde(default)]
    pub profile: Option<[f64; 3]>,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        StrokeStyle { paint: Paint::None, width: 1.0, cap: Cap::Butt, join: Join::Miter, miter: 4.0, dash: vec![], align: StrokeAlign::Center, start_arrow: ArrowHead::None, end_arrow: ArrowHead::None, nib: None, profile: None }
    }
}

impl StrokeStyle {
    pub fn solid(c: Rgba, w: f64) -> Self {
        StrokeStyle { paint: Paint::Solid(c), width: w, ..Default::default() }
    }
    pub fn visible(&self) -> bool {
        !self.paint.is_none() && self.width > 0.0
    }
}

// ---------------------------------------------------------------------------------------------
// Transforms (serialised as six numbers)

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Xf(pub [f64; 6]);

impl Default for Xf {
    fn default() -> Self {
        Xf(Affine::IDENTITY.as_coeffs())
    }
}
impl Xf {
    pub fn a(&self) -> Affine {
        Affine::new(self.0)
    }
    pub fn set(&mut self, a: Affine) {
        self.0 = a.as_coeffs();
    }
    pub fn from(a: Affine) -> Xf {
        Xf(a.as_coeffs())
    }
    pub fn translate(x: f64, y: f64) -> Xf {
        Xf::from(Affine::translate((x, y)))
    }
}

// ---------------------------------------------------------------------------------------------
// Vector geometry

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PNode {
    pub p: [f64; 2],
    /// Incoming and outgoing Bézier handles (absolute, local); equal to `p` when there is none.
    pub cin: [f64; 2],
    pub cout: [f64; 2],
    pub smooth: bool,
}

impl PNode {
    pub fn corner(x: f64, y: f64) -> PNode {
        PNode { p: [x, y], cin: [x, y], cout: [x, y], smooth: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SubPath {
    pub nodes: Vec<PNode>,
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct VPath {
    pub subs: Vec<SubPath>,
}

impl VPath {
    pub fn to_bez(&self) -> BezPath {
        let mut b = BezPath::new();
        for s in &self.subs {
            if s.nodes.is_empty() {
                continue;
            }
            let p0 = s.nodes[0].p;
            b.move_to((p0[0], p0[1]));
            let n = s.nodes.len();
            let segs = if s.closed { n } else { n - 1 };
            for i in 0..segs {
                let a = &s.nodes[i];
                let c = &s.nodes[(i + 1) % n];
                if a.cout == a.p && c.cin == c.p {
                    b.line_to((c.p[0], c.p[1]));
                } else {
                    b.curve_to((a.cout[0], a.cout[1]), (c.cin[0], c.cin[1]), (c.p[0], c.p[1]));
                }
            }
            if s.closed {
                b.close_path();
            }
        }
        b
    }

    /// Converts any kurbo path into editable nodes.
    pub fn from_bez(b: &BezPath) -> VPath {
        use kurbo::PathEl;
        let mut subs: Vec<SubPath> = vec![];
        let mut cur: Option<SubPath> = None;
        let pt = |p: Point| [p.x, p.y];
        for el in b.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    if let Some(s) = cur.take() {
                        if !s.nodes.is_empty() {
                            subs.push(s);
                        }
                    }
                    cur = Some(SubPath { nodes: vec![PNode::corner(p.x, p.y)], closed: false });
                }
                PathEl::LineTo(p) => {
                    let s = cur.get_or_insert_with(SubPath::default);
                    s.nodes.push(PNode::corner(p.x, p.y));
                }
                PathEl::QuadTo(c, p) => {
                    let s = cur.get_or_insert_with(SubPath::default);
                    let last = s.nodes.last().map(|n| n.p).unwrap_or([0.0, 0.0]);
                    let c1 = [last[0] + 2.0 / 3.0 * (c.x - last[0]), last[1] + 2.0 / 3.0 * (c.y - last[1])];
                    let c2 = [p.x + 2.0 / 3.0 * (c.x - p.x), p.y + 2.0 / 3.0 * (c.y - p.y)];
                    if let Some(l) = s.nodes.last_mut() {
                        l.cout = c1;
                    }
                    s.nodes.push(PNode { p: pt(p), cin: c2, cout: pt(p), smooth: true });
                }
                PathEl::CurveTo(c1, c2, p) => {
                    let s = cur.get_or_insert_with(SubPath::default);
                    if let Some(l) = s.nodes.last_mut() {
                        l.cout = pt(c1);
                    }
                    s.nodes.push(PNode { p: pt(p), cin: pt(c2), cout: pt(p), smooth: true });
                }
                PathEl::ClosePath => {
                    if let Some(mut s) = cur.take() {
                        // A closing segment that ends on the first node folds into it.
                        if s.nodes.len() > 1 {
                            let f = s.nodes[0].p;
                            let l = *s.nodes.last().unwrap();
                            if (l.p[0] - f[0]).abs() < 1e-6 && (l.p[1] - f[1]).abs() < 1e-6 {
                                s.nodes.pop();
                                s.nodes[0].cin = l.cin;
                            }
                        }
                        s.closed = true;
                        subs.push(s);
                    }
                }
            }
        }
        if let Some(s) = cur.take() {
            if !s.nodes.is_empty() {
                subs.push(s);
            }
        }
        for s in &mut subs {
            for n in &mut s.nodes {
                let ci = (n.cin[0] - n.p[0], n.cin[1] - n.p[1]);
                let co = (n.cout[0] - n.p[0], n.cout[1] - n.p[1]);
                let cross = ci.0 * co.1 - ci.1 * co.0;
                let has = (ci.0 != 0.0 || ci.1 != 0.0) && (co.0 != 0.0 || co.1 != 0.0);
                n.smooth = has && cross.abs() < 1e-3 * (ci.0.hypot(ci.1) * co.0.hypot(co.1)).max(1e-9);
            }
        }
        VPath { subs }
    }
}

/// The Shape tool's other shapes (besides rectangle, ellipse, polygon and star). Each is drawn
/// inside its box (0,0)-(w,h) and has at most one setting, kept in `Geom::Preset::a`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShapeKind {
    Triangle,
    Diamond,
    Trapezoid,
    Arrow,
    Heart,
    Donut,
    Pie,
    Crescent,
    Cog,
    Callout,
    Cloud,
    Spiral,
    Cross,
    Lightning,
    Smiley,
    Burst,
    DoubleArrow,
    CalloutRound,
    CalloutCloud,
    FlowProcess,
    FlowDecision,
    FlowTerminator,
    FlowData,
    FlowDocument,
    FlowPredefined,
    FlowManualInput,
    FlowPreparation,
    FlowDatabase,
    FlowConnector,
    FlowOffPage,
    FlowDelay,
    FlowManualOp,
    FlowDisplay,
}

const SHAPE_NAMES: [(&str, &str); ShapeKind::COUNT] = [
    ("Triángulo", "shape:triangle"),
    ("Rombo", "shape:diamond"),
    ("Trapecio", "shape:trapezoid"),
    ("Flecha", "shape:arrow"),
    ("Corazón", "shape:heart"),
    ("Anillo", "shape:donut"),
    ("Sector circular", "shape:pie"),
    ("Media luna", "shape:crescent"),
    ("Engranaje", "shape:cog"),
    ("Bocadillo rectangular", "shape:callout"),
    ("Nube", "shape:cloud"),
    ("Espiral", "shape:spiral"),
    ("Cruz", "shape:cross"),
    ("Rayo", "shape:lightning"),
    ("Emoji", "shape:smiley"),
    ("Estallido", "shape:burst"),
    ("Flecha doble", "shape:double-arrow"),
    ("Bocadillo redondo", "shape:callout-round"),
    ("Bocadillo de nube", "shape:callout-cloud"),
    ("Proceso", "shape:flow-process"),
    ("Decisión", "shape:flow-decision"),
    ("Inicio o fin", "shape:flow-terminator"),
    ("Datos", "shape:flow-data"),
    ("Documento", "shape:flow-document"),
    ("Proceso predefinido", "shape:flow-predefined"),
    ("Entrada manual", "shape:flow-manual-input"),
    ("Preparación", "shape:flow-preparation"),
    ("Base de datos", "shape:flow-database"),
    ("Conector", "shape:flow-connector"),
    ("Conector a otra página", "shape:flow-off-page"),
    ("Retraso", "shape:flow-delay"),
    ("Operación manual", "shape:flow-manual-op"),
    ("Pantalla", "shape:flow-display"),
];

/// A shape's setting: label, default, smallest, largest, unit, whole numbers only.
pub struct ShapeParam {
    pub label: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub suffix: &'static str,
    pub whole: bool,
}

impl ShapeKind {
    pub const COUNT: usize = 33;
    pub const ALL: [ShapeKind; ShapeKind::COUNT] = [
        ShapeKind::Triangle,
        ShapeKind::Diamond,
        ShapeKind::Trapezoid,
        ShapeKind::Arrow,
        ShapeKind::Heart,
        ShapeKind::Donut,
        ShapeKind::Pie,
        ShapeKind::Crescent,
        ShapeKind::Cog,
        ShapeKind::Callout,
        ShapeKind::Cloud,
        ShapeKind::Spiral,
        ShapeKind::Cross,
        ShapeKind::Lightning,
        ShapeKind::Smiley,
        ShapeKind::Burst,
        ShapeKind::DoubleArrow,
        ShapeKind::CalloutRound,
        ShapeKind::CalloutCloud,
        ShapeKind::FlowProcess,
        ShapeKind::FlowDecision,
        ShapeKind::FlowTerminator,
        ShapeKind::FlowData,
        ShapeKind::FlowDocument,
        ShapeKind::FlowPredefined,
        ShapeKind::FlowManualInput,
        ShapeKind::FlowPreparation,
        ShapeKind::FlowDatabase,
        ShapeKind::FlowConnector,
        ShapeKind::FlowOffPage,
        ShapeKind::FlowDelay,
        ShapeKind::FlowManualOp,
        ShapeKind::FlowDisplay,
    ];
    pub fn idx(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        SHAPE_NAMES[self.idx()].0
    }
    /// The icon the tool, its flyout and the Layers panel show for this shape: drawn from the
    /// shape's own outline, so it always looks like what the tool makes.
    pub fn icon(self) -> &'static str {
        SHAPE_NAMES[self.idx()].1
    }
    /// The shape whose icon is called `icon`.
    pub fn from_icon(icon: &str) -> Option<ShapeKind> {
        SHAPE_NAMES.iter().position(|(_, i)| *i == icon).map(|i| ShapeKind::ALL[i])
    }
    /// A flowchart shape (the Flowchart tool's).
    pub fn is_flow(self) -> bool {
        self.idx() >= ShapeKind::FlowProcess.idx()
    }
    pub fn param(self) -> Option<ShapeParam> {
        let p = |label, default, min, max, suffix, whole| Some(ShapeParam { label, default, min, max, suffix, whole });
        match self {
            ShapeKind::Cross => p("Grosor", 34.0, 10.0, 90.0, " %", false),
            ShapeKind::Smiley => p("Sonrisa", 100.0, 0.0, 100.0, " %", false),
            ShapeKind::Burst => p("Puntas", 14.0, 6.0, 40.0, "", true),
            ShapeKind::DoubleArrow => p("Puntas", 25.0, 5.0, 45.0, " %", false),
            ShapeKind::CalloutRound | ShapeKind::CalloutCloud => p("Cola", 30.0, 15.0, 85.0, " %", false),
            ShapeKind::Lightning => None,
            k if k.is_flow() => None,
            ShapeKind::Triangle => p("Vértice", 50.0, 0.0, 100.0, " %", false),
            ShapeKind::Trapezoid => p("Inclinación", 22.0, 0.0, 49.0, " %", false),
            ShapeKind::Arrow => p("Punta", 40.0, 10.0, 90.0, " %", false),
            ShapeKind::Donut => p("Hueco", 50.0, 5.0, 95.0, " %", false),
            ShapeKind::Pie => p("Ángulo", 270.0, 1.0, 359.0, "°", false),
            ShapeKind::Crescent => p("Grosor", 38.0, 5.0, 95.0, " %", false),
            ShapeKind::Cog => p("Dientes", 10.0, 4.0, 40.0, "", true),
            ShapeKind::Callout => p("Cola", 28.0, 15.0, 85.0, " %", false),
            ShapeKind::Cloud => p("Ondas", 7.0, 4.0, 14.0, "", true),
            ShapeKind::Spiral => p("Vueltas", 3.0, 1.0, 12.0, "", false),
            _ => None,
        }
    }
    pub fn default_param(self) -> f64 {
        self.param().map(|p| p.default).unwrap_or(0.0)
    }
    /// Open shapes (the spiral) are drawn with a stroke and no fill.
    pub fn closed(self) -> bool {
        self != ShapeKind::Spiral
    }
    /// The outline inside the unit box (0,0)-(1,1), y down.
    pub fn unit_path(self, a: f64) -> BezPath {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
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
        // A closed ellipse as four cubic arcs, clockwise or not (holes go the other way).
        let ellipse = |b: &mut BezPath, cx: f64, cy: f64, rx: f64, ry: f64, reverse: bool| {
            let k = 0.552_284_75;
            let mut pts = [(cx + rx, cy), (cx, cy + ry), (cx - rx, cy), (cx, cy - ry)];
            let mut ctrl = [
                ((cx + rx, cy + k * ry), (cx + k * rx, cy + ry)),
                ((cx - k * rx, cy + ry), (cx - rx, cy + k * ry)),
                ((cx - rx, cy - k * ry), (cx - k * rx, cy - ry)),
                ((cx + k * rx, cy - ry), (cx + rx, cy - k * ry)),
            ];
            if reverse {
                pts = [pts[0], pts[3], pts[2], pts[1]];
                ctrl = [(ctrl[3].1, ctrl[3].0), (ctrl[2].1, ctrl[2].0), (ctrl[1].1, ctrl[1].0), (ctrl[0].1, ctrl[0].0)];
            }
            b.move_to(pts[0]);
            for i in 0..4 {
                b.curve_to(ctrl[i].0, ctrl[i].1, pts[(i + 1) % 4]);
            }
            b.close_path();
        };
        let at = |r: f64, t: f64| (0.5 + r * t.cos(), 0.5 + r * t.sin());
        match self {
            ShapeKind::Triangle => poly(&mut b, &[((a / 100.0).clamp(0.0, 1.0), 0.0), (1.0, 1.0), (0.0, 1.0)]),
            ShapeKind::Diamond => poly(&mut b, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            ShapeKind::Trapezoid => {
                let t = (a / 100.0).clamp(0.0, 0.49);
                poly(&mut b, &[(t, 0.0), (1.0 - t, 0.0), (1.0, 1.0), (0.0, 1.0)]);
            }
            ShapeKind::Arrow => {
                let x = 1.0 - (a / 100.0).clamp(0.05, 0.95);
                poly(&mut b, &[(0.0, 0.3), (x, 0.3), (x, 0.0), (1.0, 0.5), (x, 1.0), (x, 0.7), (0.0, 0.7)]);
            }
            ShapeKind::Heart => {
                b.move_to((0.5, 0.24));
                b.curve_to((0.5, 0.1), (0.38, 0.0), (0.25, 0.0));
                b.curve_to((0.1, 0.0), (0.0, 0.12), (0.0, 0.3));
                b.curve_to((0.0, 0.56), (0.25, 0.76), (0.5, 1.0));
                b.curve_to((0.75, 0.76), (1.0, 0.56), (1.0, 0.3));
                b.curve_to((1.0, 0.12), (0.9, 0.0), (0.75, 0.0));
                b.curve_to((0.62, 0.0), (0.5, 0.1), (0.5, 0.24));
                b.close_path();
            }
            ShapeKind::Donut => {
                let r = 0.5 * (a / 100.0).clamp(0.05, 0.95);
                ellipse(&mut b, 0.5, 0.5, 0.5, 0.5, false);
                ellipse(&mut b, 0.5, 0.5, r, r, true);
            }
            ShapeKind::Pie => {
                let sweep = a.clamp(1.0, 359.0).to_radians();
                b.move_to((0.5, 0.5));
                b.line_to(at(0.5, -FRAC_PI_2));
                let arc = kurbo::Arc::new((0.5, 0.5), (0.5, 0.5), -FRAC_PI_2, sweep, 0.0);
                arc.to_cubic_beziers(0.001, |p1, p2, p| b.curve_to(p1, p2, p));
                b.close_path();
            }
            ShapeKind::Crescent => {
                let r = 0.5;
                let d = (a / 100.0).clamp(0.05, 0.95);
                let h = (r * r - (d / 2.0) * (d / 2.0)).max(0.0).sqrt();
                let phi = h.atan2(d / 2.0);
                b.move_to((0.5 + d / 2.0, 0.5 - h));
                let outer = kurbo::Arc::new((0.5, 0.5), (r, r), -phi, -(TAU - 2.0 * phi), 0.0);
                outer.to_cubic_beziers(0.001, |p1, p2, p| b.curve_to(p1, p2, p));
                let inner = kurbo::Arc::new((0.5 + d, 0.5), (r, r), PI - phi, 2.0 * phi, 0.0);
                inner.to_cubic_beziers(0.001, |p1, p2, p| b.curve_to(p1, p2, p));
                b.close_path();
            }
            ShapeKind::Cog => {
                let n = (a.round() as usize).clamp(4, 40);
                let (outer, root) = (0.5, 0.39);
                let step = TAU / n as f64;
                let (wt, wr) = (step * 0.21, step * 0.31);
                let mut pts = vec![];
                for i in 0..n {
                    let t = -FRAC_PI_2 + i as f64 * step;
                    pts.extend([at(root, t - wr), at(outer, t - wt), at(outer, t + wt), at(root, t + wr)]);
                }
                poly(&mut b, &pts);
                ellipse(&mut b, 0.5, 0.5, 0.15, 0.15, true);
            }
            ShapeKind::Callout => {
                let (bot, rr, k) = (0.78, 0.12, 0.552_284_75);
                let tx = (a / 100.0).clamp(0.15, 0.85);
                let (xl, xr) = ((tx - 0.07).max(rr), (tx + 0.07).min(1.0 - rr));
                b.move_to((rr, 0.0));
                b.line_to((1.0 - rr, 0.0));
                b.curve_to((1.0 - rr + k * rr, 0.0), (1.0, rr - k * rr), (1.0, rr));
                b.line_to((1.0, bot - rr));
                b.curve_to((1.0, bot - rr + k * rr), (1.0 - rr + k * rr, bot), (1.0 - rr, bot));
                b.line_to((xr, bot));
                b.line_to(((tx - 0.1).max(0.0), 1.0));
                b.line_to((xl, bot));
                b.line_to((rr, bot));
                b.curve_to((rr - k * rr, bot), (0.0, bot - rr + k * rr), (0.0, bot - rr));
                b.line_to((0.0, rr));
                b.curve_to((0.0, rr - k * rr), (rr - k * rr, 0.0), (rr, 0.0));
                b.close_path();
            }
            ShapeKind::Cloud => {
                let n = (a.round() as usize).clamp(4, 14);
                let e = |t: f64, f: f64| (0.5 + 0.42 * f * t.cos(), 0.55 + 0.3 * f * t.sin());
                let step = TAU / n as f64;
                let t0 = FRAC_PI_2;
                b.move_to(e(t0, 1.0));
                for i in 0..n {
                    let (s, t) = (t0 + i as f64 * step, t0 + (i + 1) as f64 * step);
                    b.curve_to(e(s + step * 0.1, 1.5), e(t - step * 0.1, 1.5), e(t, 1.0));
                }
                b.close_path();
                b = fit_unit(b);
            }
            ShapeKind::Spiral => {
                let turns = a.clamp(1.0, 12.0);
                let steps = (turns * 24.0).ceil() as usize;
                let pts: Vec<(f64, f64)> = (0..=steps)
                    .map(|i| {
                        let t = i as f64 / steps as f64 * TAU * turns;
                        let r = 0.5 * t / (TAU * turns);
                        at(r, t - FRAC_PI_2)
                    })
                    .collect();
                let p = |i: isize| -> kurbo::Vec2 {
                    let j = i.clamp(0, pts.len() as isize - 1) as usize;
                    kurbo::Vec2::new(pts[j].0, pts[j].1)
                };
                b.move_to(pts[0]);
                for i in 0..pts.len() as isize - 1 {
                    let c1 = p(i) + (p(i + 1) - p(i - 1)) / 6.0;
                    let c2 = p(i + 1) - (p(i + 2) - p(i)) / 6.0;
                    b.curve_to(c1.to_point(), c2.to_point(), p(i + 1).to_point());
                }
                b = fit_unit(b);
            }
            other => b = crate::model_ext::more_shapes(other, a),
        }
        b
    }
}

/// Stretches a path so its bounds fill the unit box.
fn fit_unit(mut b: BezPath) -> BezPath {
    let r = b.bounding_box();
    if r.width() > 1e-9 && r.height() > 1e-9 {
        b.apply_affine(Affine::scale_non_uniform(1.0 / r.width(), 1.0 / r.height()) * Affine::translate((-r.x0, -r.y0)));
    }
    b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Geom {
    /// A rectangle from (0,0) to (w,h) with rounded corners.
    Rect { w: f64, h: f64, r: f64 },
    Ellipse { w: f64, h: f64 },
    /// A regular polygon or star inside (0,0)-(w,h); `inner` is the star's inner radius ratio.
    Polygon { w: f64, h: f64, sides: u32, star: bool, inner: f64 },
    /// One of the Shape tool's other shapes inside (0,0)-(w,h), with its setting `a`.
    Preset { kind: ShapeKind, w: f64, h: f64, a: f64 },
    Path(VPath),
    /// A table of text cells inside (0,0)-(w,h).
    Table(Box<TableData>),
    /// A connector line (straight, right-angled or curved) that follows the objects it joins.
    Connector(ConnectorData),
}

impl Geom {
    pub fn to_bez(&self) -> BezPath {
        let mut b = self.to_bez_raw();
        // kurbo leaves some closed shapes (ellipses, rounded rectangles) without a close.
        let open = match self {
            Geom::Path(_) | Geom::Connector(_) => true,
            Geom::Preset { kind, .. } => !kind.closed(),
            _ => false,
        };
        if !open && !matches!(b.elements().last(), Some(kurbo::PathEl::ClosePath)) && !b.elements().is_empty() {
            b.close_path();
        }
        b
    }
    /// The width and height of a shape drawn in a box (all but free paths and connectors).
    pub fn size_mut(&mut self) -> Option<(&mut f64, &mut f64)> {
        match self {
            Geom::Rect { w, h, .. } | Geom::Ellipse { w, h } | Geom::Polygon { w, h, .. } | Geom::Preset { w, h, .. } => Some((w, h)),
            Geom::Table(t) => Some((&mut t.w, &mut t.h)),
            Geom::Path(_) | Geom::Connector(_) => None,
        }
    }

    fn to_bez_raw(&self) -> BezPath {
        match self {
            Geom::Rect { w, h, r } => {
                let rr = r.min(w.abs() / 2.0).min(h.abs() / 2.0).max(0.0);
                let rect = Rect::new(0.0, 0.0, *w, *h);
                if rr > 0.0 {
                    kurbo::RoundedRect::from_rect(rect, rr).to_path(0.1)
                } else {
                    rect.to_path(0.1)
                }
            }
            Geom::Ellipse { w, h } => kurbo::Ellipse::from_rect(Rect::new(0.0, 0.0, *w, *h)).to_path(0.05),
            Geom::Polygon { w, h, sides, star, inner } => {
                let n = (*sides).max(3) as usize;
                let (cx, cy, rx, ry) = (w / 2.0, h / 2.0, w / 2.0, h / 2.0);
                let mut b = BezPath::new();
                let count = if *star { n * 2 } else { n };
                for i in 0..count {
                    let a = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / count as f64;
                    let k = if *star && i % 2 == 1 { *inner } else { 1.0 };
                    let p = (cx + rx * k * a.cos(), cy + ry * k * a.sin());
                    if i == 0 {
                        b.move_to(p);
                    } else {
                        b.line_to(p);
                    }
                }
                b.close_path();
                b
            }
            Geom::Preset { kind, w, h, a } => {
                let mut b = kind.unit_path(*a);
                b.apply_affine(Affine::scale_non_uniform(*w, *h));
                b
            }
            Geom::Path(p) => p.to_bez(),
            Geom::Table(t) => Rect::new(0.0, 0.0, t.w, t.h).to_path(0.1),
            Geom::Connector(c) => c.path(),
        }
    }
    pub fn kind_name(&self) -> &'static str {
        match self {
            Geom::Rect { .. } => "Rectángulo",
            Geom::Ellipse { .. } => "Elipse",
            Geom::Polygon { star: true, .. } => "Estrella",
            Geom::Polygon { .. } => "Polígono",
            Geom::Preset { kind, .. } => kind.name(),
            Geom::Path(_) => "Curva",
            Geom::Table(_) => "Tabla",
            Geom::Connector(c) => c.style.name(),
        }
    }
    /// The icon for this shape in the Layers panel: the same one its tool shows.
    pub fn icon(&self) -> &'static str {
        match self {
            Geom::Rect { .. } => "square",
            Geom::Ellipse { .. } => "circle",
            Geom::Polygon { star: true, .. } => "star",
            Geom::Polygon { .. } => "hexagon",
            Geom::Preset { kind, .. } => kind.icon(),
            Geom::Path(_) => "spline",
            Geom::Table(_) => "table",
            Geom::Connector(c) => c.style.icon(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeData {
    pub geom: Geom,
    pub fill: Paint,
    pub stroke: StrokeStyle,
    pub xf: Xf,
    /// An empty picture frame (Layout): drawn with a cross until something is placed in it.
    #[serde(default)]
    pub frame: bool,
}

impl ShapeData {
    pub fn local_bounds(&self) -> Rect {
        match &self.geom {
            Geom::Rect { w, h, .. } | Geom::Ellipse { w, h } | Geom::Polygon { w, h, .. } | Geom::Preset { w, h, .. } => Rect::new(0.0, 0.0, *w, *h).abs(),
            Geom::Table(t) => Rect::new(0.0, 0.0, t.w, t.h).abs(),
            Geom::Connector(c) => Rect::from_points((c.a[0], c.a[1]), (c.b[0], c.b[1])).inflate(0.5, 0.5),
            Geom::Path(p) => {
                let b = p.to_bez();
                if b.elements().is_empty() {
                    Rect::ZERO
                } else {
                    b.bounding_box()
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Text

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
    /// Justified, last line too.
    JustifyAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Caps {
    Normal,
    All,
    Small,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharFmt {
    pub family: String,
    pub style: String,
    pub size: f64,
    pub color: Rgba,
    /// Thousandths of an em added after each letter.
    pub tracking: f64,
    pub baseline: f64,
    pub underline: bool,
    pub strike: bool,
    pub caps: Caps,
    /// Superscript/subscript: -1, 0, 1.
    #[serde(default)]
    pub position: i8,
    /// The character style applied, if any (its name).
    #[serde(default)]
    pub char_style: Option<String>,
}

impl Default for CharFmt {
    fn default() -> Self {
        CharFmt {
            family: crate::text::DEFAULT_FAMILY.into(),
            style: "Regular".into(),
            size: 12.0,
            color: Rgba::BLACK,
            tracking: 0.0,
            baseline: 0.0,
            underline: false,
            strike: false,
            caps: Caps::Normal,
            position: 0,
            char_style: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Leading {
    /// Percent of the largest type size on the line.
    Auto(f64),
    Fixed(f64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParaFmt {
    pub align: Align,
    pub first_indent: f64,
    pub left_indent: f64,
    pub right_indent: f64,
    pub space_before: f64,
    pub space_after: f64,
    pub leading: Leading,
    /// Drop cap: lines deep, characters.
    pub drop_lines: u32,
    pub drop_chars: u32,
    /// "•" bullets or "1." numbers.
    pub list: ListKind,
    #[serde(default = "yes")]
    pub hyphenate: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListKind {
    None,
    Bullet,
    Number,
}

impl Default for ParaFmt {
    fn default() -> Self {
        ParaFmt {
            align: Align::Left,
            first_indent: 0.0,
            left_indent: 0.0,
            right_indent: 0.0,
            space_before: 0.0,
            space_after: 0.0,
            leading: Leading::Auto(120.0),
            drop_lines: 0,
            drop_chars: 0,
            list: ListKind::None,
            hyphenate: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// Length in characters (not bytes).
    pub len: usize,
    pub fmt: CharFmt,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Para {
    pub text: String,
    pub runs: Vec<Run>,
    pub style: String,
    pub fmt: ParaFmt,
}

impl Para {
    pub fn new(text: &str, style: &str, cf: CharFmt, pf: ParaFmt) -> Para {
        let n = text.chars().count();
        Para { text: text.to_string(), runs: vec![Run { len: n, fmt: cf }], style: style.into(), fmt: pf }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    /// The format of the character at `i` (or the one before it at the end).
    pub fn fmt_at(&self, i: usize) -> &CharFmt {
        let mut acc = 0;
        for r in &self.runs {
            if i < acc + r.len {
                return &r.fmt;
            }
            acc += r.len;
        }
        &self.runs.last().expect("a paragraph always keeps one run").fmt
    }
    /// The format typing at `i` gets: the character before it, else the first.
    pub fn typing_fmt(&self, i: usize) -> CharFmt {
        if i == 0 {
            self.fmt_at(0).clone()
        } else {
            self.fmt_at(i - 1).clone()
        }
    }
    pub fn normalize(&mut self) {
        let total = self.len();
        let keep = self.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
        self.runs.retain(|r| r.len > 0);
        let mut merged: Vec<Run> = vec![];
        for r in self.runs.drain(..) {
            if let Some(l) = merged.last_mut() {
                if l.fmt == r.fmt {
                    l.len += r.len;
                    continue;
                }
            }
            merged.push(r);
        }
        if merged.is_empty() {
            merged.push(Run { len: 0, fmt: keep });
        }
        let sum: usize = merged.iter().map(|r| r.len).sum();
        if sum != total {
            let last = merged.last_mut().unwrap();
            last.len = (last.len + total).saturating_sub(sum);
        }
        self.runs = merged;
    }
    pub fn byte_at(&self, ci: usize) -> usize {
        self.text.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(self.text.len())
    }
    pub fn insert(&mut self, at: usize, s: &str, fmt: CharFmt) {
        let n = s.chars().count();
        if n == 0 {
            return;
        }
        let b = self.byte_at(at);
        self.text.insert_str(b, s);
        // Split the run at `at` and put the new run there.
        let mut out: Vec<Run> = vec![];
        let mut acc = 0;
        let mut placed = false;
        for r in std::mem::take(&mut self.runs) {
            let (s0, e0) = (acc, acc + r.len);
            acc = e0;
            if !placed && at >= s0 && at <= e0 {
                let left = at - s0;
                if left > 0 {
                    out.push(Run { len: left, fmt: r.fmt.clone() });
                }
                out.push(Run { len: n, fmt: fmt.clone() });
                if r.len > left {
                    out.push(Run { len: r.len - left, fmt: r.fmt });
                }
                placed = true;
            } else {
                out.push(r);
            }
        }
        if !placed {
            out.push(Run { len: n, fmt });
        }
        self.runs = out;
        self.normalize();
    }
    pub fn delete(&mut self, from: usize, to: usize) {
        let (from, to) = (from.min(to), from.max(to));
        if from == to {
            return;
        }
        let (bf, bt) = (self.byte_at(from), self.byte_at(to));
        self.text.replace_range(bf..bt, "");
        let mut acc = 0;
        for r in &mut self.runs {
            let (s, e) = (acc, acc + r.len);
            let cut_s = from.max(s);
            let cut_e = to.min(e);
            acc = e;
            if cut_e > cut_s {
                r.len -= cut_e - cut_s;
            }
        }
        self.normalize();
    }
    /// Applies `f` to the format of characters from..to.
    pub fn format_range(&mut self, from: usize, to: usize, f: &dyn Fn(&mut CharFmt)) {
        let (from, to) = (from.min(to), from.max(to));
        let mut out: Vec<Run> = vec![];
        let mut acc = 0;
        for r in self.runs.drain(..) {
            let (s, e) = (acc, acc + r.len);
            acc = e;
            let a = from.max(s);
            let b = to.min(e);
            if b <= a {
                out.push(r);
                continue;
            }
            if a > s {
                out.push(Run { len: a - s, fmt: r.fmt.clone() });
            }
            let mut m = r.fmt.clone();
            f(&mut m);
            out.push(Run { len: b - a, fmt: m });
            if e > b {
                out.push(Run { len: e - b, fmt: r.fmt });
            }
        }
        if from == to && self.text.is_empty() {
            for r in &mut out {
                f(&mut r.fmt);
            }
        }
        self.runs = out;
        self.normalize();
    }
    /// Splits this paragraph at `at`; returns the second half.
    pub fn split(&mut self, at: usize) -> Para {
        let b = self.byte_at(at);
        let tail_text = self.text[b..].to_string();
        let tail_fmt = self.typing_fmt(at);
        self.text.truncate(b);
        let mut head: Vec<Run> = vec![];
        let mut tail: Vec<Run> = vec![];
        let mut acc = 0;
        for r in self.runs.drain(..) {
            let (s, e) = (acc, acc + r.len);
            acc = e;
            if e <= at {
                head.push(r);
            } else if s >= at {
                tail.push(r);
            } else {
                head.push(Run { len: at - s, fmt: r.fmt.clone() });
                tail.push(Run { len: e - at, fmt: r.fmt });
            }
        }
        if head.is_empty() {
            head.push(Run { len: 0, fmt: tail_fmt.clone() });
        }
        if tail.is_empty() {
            tail.push(Run { len: 0, fmt: tail_fmt });
        }
        self.runs = head;
        self.normalize();
        let mut p = Para { text: tail_text, runs: tail, style: self.style.clone(), fmt: self.fmt.clone() };
        p.normalize();
        p
    }
    pub fn append(&mut self, other: Para) {
        self.text.push_str(&other.text);
        if self.text.chars().count() == other.len() {
            self.runs = other.runs;
        } else {
            self.runs.extend(other.runs);
        }
        self.normalize();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Story {
    pub id: u64,
    pub paras: Vec<Para>,
    /// The text frames it flows through, in order (threading).
    pub frames: Vec<u64>,
}

impl Story {
    pub fn plain_text(&self) -> String {
        self.paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n")
    }
    pub fn char_count(&self) -> usize {
        self.paras.iter().map(|p| p.len() + 1).sum::<usize>().saturating_sub(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextKind {
    /// Area text in a frame (Layout's text frame).
    Frame,
    /// Point text that grows with what is typed (Vector's artistic text).
    Artistic,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextData {
    pub kind: TextKind,
    pub w: f64,
    pub h: f64,
    pub xf: Xf,
    pub story: u64,
    pub columns: u32,
    pub gutter: f64,
    pub inset: f64,
    pub valign: VAlign,
    pub fill: Paint,
    pub stroke: StrokeStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParaStyle {
    pub name: String,
    pub based_on: Option<String>,
    pub next: Option<String>,
    pub char: CharFmt,
    pub para: ParaFmt,
}

/// A character style: only the attributes it sets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CharStyle {
    pub name: String,
    pub family: Option<String>,
    pub style: Option<String>,
    pub size: Option<f64>,
    pub color: Option<Rgba>,
    pub tracking: Option<f64>,
    pub underline: Option<bool>,
    pub caps: Option<Caps>,
}

impl CharStyle {
    pub fn apply(&self, f: &mut CharFmt) {
        if let Some(v) = &self.family {
            f.family = v.clone();
        }
        if let Some(v) = &self.style {
            f.style = v.clone();
        }
        if let Some(v) = self.size {
            f.size = v;
        }
        if let Some(v) = self.color {
            f.color = v;
        }
        if let Some(v) = self.tracking {
            f.tracking = v;
        }
        if let Some(v) = self.underline {
            f.underline = v;
        }
        if let Some(v) = self.caps {
            f.caps = v;
        }
        f.char_style = Some(self.name.clone());
    }
}

// ---------------------------------------------------------------------------------------------
// Pixels

/// Premultiplied RGBA pixels, shared between undo steps until one of them changes them.
#[derive(Clone)]
pub struct Raster(pub Arc<tiny_skia::Pixmap>);

impl Raster {
    pub fn new(w: u32, h: u32) -> Raster {
        Raster(Arc::new(tiny_skia::Pixmap::new(w.max(1), h.max(1)).expect("pixmap size")))
    }
    pub fn w(&self) -> u32 {
        self.0.width()
    }
    pub fn h(&self) -> u32 {
        self.0.height()
    }
    pub fn make_mut(&mut self) -> &mut tiny_skia::Pixmap {
        Arc::make_mut(&mut self.0)
    }
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Raster({}x{})", self.w(), self.h())
    }
}

impl PartialEq for Raster {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Serialize for Raster {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use base64::Engine;
        let png = self.0.encode_png().map_err(serde::ser::Error::custom)?;
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(png))
    }
}

impl<'de> Deserialize<'de> for Raster {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use base64::Engine;
        let s = String::deserialize(d)?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(s).map_err(serde::de::Error::custom)?;
        let p = tiny_skia::Pixmap::decode_png(&bytes).map_err(serde::de::Error::custom)?;
        Ok(Raster(Arc::new(p)))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PixelData {
    pub raster: Raster,
    /// Places the pixels on the page (pixel → point).
    pub xf: Xf,
    /// Where the picture came from (placed or opened file).
    #[serde(default)]
    pub source: Option<String>,
}

impl PixelData {
    pub fn local_bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, self.raster.w() as f64, self.raster.h() as f64)
    }
}

/// A greyscale layer mask (255 shows, 0 hides), in its own pixel grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskData {
    pub raster: Raster,
    pub xf: Xf,
    pub enabled: bool,
}

// ---------------------------------------------------------------------------------------------
// Adjustments

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Adj {
    BrightnessContrast { brightness: f32, contrast: f32 },
    Levels { in_black: f32, in_white: f32, gamma: f32, out_black: f32, out_white: f32 },
    Curves { points: Vec<[f32; 2]> },
    Exposure { exposure: f32, offset: f32, gamma: f32 },
    Vibrance { vibrance: f32, saturation: f32 },
    HueSaturation { hue: f32, saturation: f32, lightness: f32, colorize: bool },
    ColorBalance { shadows: [f32; 3], midtones: [f32; 3], highlights: [f32; 3] },
    BlackWhite { reds: f32, yellows: f32, greens: f32, cyans: f32, blues: f32, magentas: f32 },
    PhotoFilter { color: Rgba, density: f32 },
    ChannelMixer { r: [f32; 3], g: [f32; 3], b: [f32; 3] },
    Invert,
    Posterize { levels: u32 },
    Threshold { level: f32 },
    GradientMap { gradient: Gradient },
    ShadowsHighlights { shadows: f32, highlights: f32 },
    SelectiveColor { reds: [f32; 4], greens: [f32; 4], blues: [f32; 4], neutrals: [f32; 4] },
}

impl Adj {
    pub fn name(&self) -> &'static str {
        match self {
            Adj::BrightnessContrast { .. } => "Brillo/contraste",
            Adj::Levels { .. } => "Niveles",
            Adj::Curves { .. } => "Curvas",
            Adj::Exposure { .. } => "Exposición",
            Adj::Vibrance { .. } => "Intensidad",
            Adj::HueSaturation { .. } => "Tono/saturación",
            Adj::ColorBalance { .. } => "Equilibrio de color",
            Adj::BlackWhite { .. } => "Blanco y negro",
            Adj::PhotoFilter { .. } => "Filtro de fotografía",
            Adj::ChannelMixer { .. } => "Mezclador de canales",
            Adj::Invert => "Invertir",
            Adj::Posterize { .. } => "Posterizar",
            Adj::Threshold { .. } => "Umbral",
            Adj::GradientMap { .. } => "Mapa de degradado",
            Adj::ShadowsHighlights { .. } => "Sombras/iluminaciones",
            Adj::SelectiveColor { .. } => "Corrección selectiva",
        }
    }
    /// Every adjustment with neutral settings, in menu order.
    pub fn all() -> Vec<Adj> {
        vec![
            Adj::BrightnessContrast { brightness: 0.0, contrast: 0.0 },
            Adj::Levels { in_black: 0.0, in_white: 1.0, gamma: 1.0, out_black: 0.0, out_white: 1.0 },
            Adj::Curves { points: vec![[0.0, 0.0], [0.25, 0.25], [0.75, 0.75], [1.0, 1.0]] },
            Adj::Exposure { exposure: 0.0, offset: 0.0, gamma: 1.0 },
            Adj::Vibrance { vibrance: 0.0, saturation: 0.0 },
            Adj::HueSaturation { hue: 0.0, saturation: 0.0, lightness: 0.0, colorize: false },
            Adj::ColorBalance { shadows: [0.0; 3], midtones: [0.0; 3], highlights: [0.0; 3] },
            Adj::BlackWhite { reds: 40.0, yellows: 60.0, greens: 40.0, cyans: 60.0, blues: 20.0, magentas: 80.0 },
            Adj::PhotoFilter { color: Rgba::hex(0xEC8A00), density: 25.0 },
            Adj::ChannelMixer { r: [100.0, 0.0, 0.0], g: [0.0, 100.0, 0.0], b: [0.0, 0.0, 100.0] },
            Adj::Invert,
            Adj::Posterize { levels: 4 },
            Adj::Threshold { level: 128.0 },
            Adj::GradientMap { gradient: Gradient::linear(Rgba::BLACK, Rgba::WHITE) },
            Adj::ShadowsHighlights { shadows: 35.0, highlights: 0.0 },
            Adj::SelectiveColor { reds: [0.0; 4], greens: [0.0; 4], blues: [0.0; 4], neutrals: [0.0; 4] },
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// Layer effects (Photoshop's layer styles, Affinity's Layer Effects, Illustrator's Appearance)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShadowFx {
    pub on: bool,
    pub color: Rgba,
    pub opacity: f32,
    pub blur: f64,
    pub dx: f64,
    pub dy: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effects {
    pub drop_shadow: ShadowFx,
    pub inner_shadow: ShadowFx,
    pub outer_glow: ShadowFx,
    pub outline: Option<(Rgba, f64)>,
    pub color_overlay: Option<Rgba>,
    pub gaussian_blur: f64,
}

impl Default for Effects {
    fn default() -> Self {
        Effects {
            drop_shadow: ShadowFx { on: false, color: Rgba::BLACK, opacity: 0.45, blur: 8.0, dx: 4.0, dy: 5.0 },
            inner_shadow: ShadowFx { on: false, color: Rgba::BLACK, opacity: 0.5, blur: 6.0, dx: 2.0, dy: 3.0 },
            outer_glow: ShadowFx { on: false, color: Rgba::hex(0xFFE27A), opacity: 0.8, blur: 10.0, dx: 0.0, dy: 0.0 },
            outline: None,
            color_overlay: None,
            gaussian_blur: 0.0,
        }
    }
}

impl Effects {
    pub fn any(&self) -> bool {
        self.drop_shadow.on || self.inner_shadow.on || self.outer_glow.on || self.outline.is_some() || self.color_overlay.is_some() || self.gaussian_blur > 0.0
    }
}

// ---------------------------------------------------------------------------------------------
// Layers

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Blend {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Add,
}

impl Blend {
    pub const ALL: [Blend; 17] = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Screen,
        Blend::Overlay,
        Blend::Darken,
        Blend::Lighten,
        Blend::ColorDodge,
        Blend::ColorBurn,
        Blend::HardLight,
        Blend::SoftLight,
        Blend::Difference,
        Blend::Exclusion,
        Blend::Hue,
        Blend::Saturation,
        Blend::Color,
        Blend::Luminosity,
        Blend::Add,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiplicar",
            Blend::Screen => "Trama",
            Blend::Overlay => "Superponer",
            Blend::Darken => "Oscurecer",
            Blend::Lighten => "Aclarar",
            Blend::ColorDodge => "Sobreexponer color",
            Blend::ColorBurn => "Subexponer color",
            Blend::HardLight => "Luz fuerte",
            Blend::SoftLight => "Luz suave",
            Blend::Difference => "Diferencia",
            Blend::Exclusion => "Exclusión",
            Blend::Hue => "Tono",
            Blend::Saturation => "Saturación",
            Blend::Color => "Color",
            Blend::Luminosity => "Luminosidad",
            Blend::Add => "Añadir",
        }
    }
    pub fn skia(self) -> tiny_skia::BlendMode {
        use tiny_skia::BlendMode as B;
        match self {
            Blend::Normal => B::SourceOver,
            Blend::Multiply => B::Multiply,
            Blend::Screen => B::Screen,
            Blend::Overlay => B::Overlay,
            Blend::Darken => B::Darken,
            Blend::Lighten => B::Lighten,
            Blend::ColorDodge => B::ColorDodge,
            Blend::ColorBurn => B::ColorBurn,
            Blend::HardLight => B::HardLight,
            Blend::SoftLight => B::SoftLight,
            Blend::Difference => B::Difference,
            Blend::Exclusion => B::Exclusion,
            Blend::Hue => B::Hue,
            Blend::Saturation => B::Saturation,
            Blend::Color => B::Color,
            Blend::Luminosity => B::Luminosity,
            Blend::Add => B::Plus,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WrapMode {
    None,
    /// Text flows around the object's bounding box.
    Box,
    /// Text jumps over the object (nothing beside it).
    Jump,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// A layer or group: its children are drawn in page coordinates.
    Group,
    Shape(ShapeData),
    Text(TextData),
    Pixel(PixelData),
    Adjust(Adj),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub kind: Kind,
    /// Groups: their members. Shapes and pixels: content clipped to them (a picture in a frame).
    pub children: Vec<Node>,
    pub effects: Effects,
    pub mask: Option<MaskData>,
    pub wrap: WrapMode,
    pub wrap_offset: f64,
    pub expanded: bool,
    /// Live vector effects: fading transparency, extrusion, envelope, perspective.
    #[serde(default)]
    pub vfx: VectorFx,
}

impl Node {
    pub fn new(id: u64, name: &str, kind: Kind) -> Node {
        Node {
            id,
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            blend: Blend::Normal,
            kind,
            children: vec![],
            effects: Effects::default(),
            mask: None,
            wrap: WrapMode::None,
            wrap_offset: 8.0,
            expanded: true,
            vfx: VectorFx::default(),
        }
    }
    pub fn is_group(&self) -> bool {
        matches!(self.kind, Kind::Group)
    }
    pub fn kind_label(&self) -> &'static str {
        match &self.kind {
            Kind::Group => "Grupo",
            Kind::Shape(s) if s.frame => "Marco de imagen",
            Kind::Shape(s) => s.geom.kind_name(),
            Kind::Text(t) if t.kind == TextKind::Frame => "Marco de texto",
            Kind::Text(_) => "Texto artístico",
            Kind::Pixel(_) => "Píxel",
            Kind::Adjust(a) => a.name(),
        }
    }
    /// The node's own transform (groups have none).
    pub fn xf(&self) -> Option<Affine> {
        match &self.kind {
            Kind::Shape(s) => Some(s.xf.a()),
            Kind::Text(t) => Some(t.xf.a()),
            Kind::Pixel(p) => Some(p.xf.a()),
            _ => None,
        }
    }
    pub fn set_xf(&mut self, a: Affine) {
        match &mut self.kind {
            Kind::Shape(s) => s.xf.set(a),
            Kind::Text(t) => t.xf.set(a),
            Kind::Pixel(p) => p.xf.set(a),
            _ => {}
        }
    }
    /// Box in the node's own coordinates.
    pub fn local_bounds(&self) -> Option<Rect> {
        match &self.kind {
            Kind::Shape(s) => Some(s.local_bounds()),
            Kind::Text(t) => Some(Rect::new(0.0, 0.0, t.w, t.h)),
            Kind::Pixel(p) => Some(p.local_bounds()),
            _ => None,
        }
    }
    /// Bounds on the page (axis-aligned), including children for groups.
    pub fn page_bounds(&self) -> Option<Rect> {
        match &self.kind {
            Kind::Group => {
                let mut r: Option<Rect> = None;
                for c in &self.children {
                    if let Some(b) = c.page_bounds() {
                        r = Some(r.map(|x| x.union(b)).unwrap_or(b));
                    }
                }
                r
            }
            Kind::Adjust(_) => None,
            _ => {
                let lb = self.local_bounds()?;
                let xf = self.xf()?;
                // Envelopes and perspective move the outline; an extrusion adds its sides.
                let mut b = xf.transform_rect_bbox(self.vfx.warped_box(lb));
                if let Some(e) = &self.vfx.extrude {
                    let (s, c) = e.angle.to_radians().sin_cos();
                    b = b.union(b + kurbo::Vec2::new(c * e.depth, s * e.depth));
                }
                Some(b)
            }
        }
    }
    /// Applies `a` (page space) to this node and everything in it.
    pub fn transform_by(&mut self, a: Affine) {
        if let Some(x) = self.xf() {
            self.set_xf(a * x);
        }
        if let Some(m) = &mut self.mask {
            m.xf.set(a * m.xf.a());
        }
        for c in &mut self.children {
            c.transform_by(a);
        }
    }
    pub fn walk(&self, f: &mut dyn FnMut(&Node)) {
        f(self);
        for c in &self.children {
            c.walk(f);
        }
    }
    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Node)) {
        f(self);
        for c in &mut self.children {
            c.walk_mut(f);
        }
    }
    pub fn reassign_ids(&mut self, next: &mut u64) {
        self.id = *next;
        *next += 1;
        for c in &mut self.children {
            c.reassign_ids(next);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Pages and the document

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    pub vertical: bool,
    pub pos: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: u64,
    pub name: String,
    pub w: f64,
    pub h: f64,
    pub layers: Vec<Node>,
    /// Index into `Document::masters`.
    pub master: Option<usize>,
    /// Paper colour; None is transparent (shown as a checkerboard).
    pub bg: Option<Rgba>,
    /// Top, inside (left), bottom, outside (right).
    pub margins: [f64; 4],
    pub columns: u32,
    pub gutter: f64,
    pub guides: Vec<Guide>,
}

impl Page {
    pub fn new(id: u64, name: &str, w: f64, h: f64) -> Page {
        Page { id, name: name.into(), w, h, layers: vec![], master: None, bg: Some(Rgba::WHITE), margins: [36.0; 4], columns: 1, gutter: 12.0, guides: vec![] }
    }
    pub fn rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w, self.h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocKind {
    Layout,
    /// The Pixel studio's documents (called "Photo" in files saved before the rename).
    #[serde(alias = "Photo")]
    Pixel,
    Vector,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    Pt,
    Mm,
    Cm,
    In,
    Px,
    Pica,
}

impl Unit {
    pub const ALL: [Unit; 6] = [Unit::Mm, Unit::Cm, Unit::Pt, Unit::Pica, Unit::In, Unit::Px];
    pub fn name(self) -> &'static str {
        match self {
            Unit::Pt => "Puntos",
            Unit::Mm => "Milímetros",
            Unit::Cm => "Centímetros",
            Unit::In => "Pulgadas",
            Unit::Px => "Píxeles",
            Unit::Pica => "Picas",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Unit::Pt => "pt",
            Unit::Mm => "mm",
            Unit::Cm => "cm",
            Unit::In => "in",
            Unit::Px => "px",
            Unit::Pica => "pc",
        }
    }
    /// Points per unit (pixels at the document's resolution).
    pub fn pts(self, dpi: f64) -> f64 {
        match self {
            Unit::Pt => 1.0,
            Unit::Mm => 72.0 / 25.4,
            Unit::Cm => 72.0 / 2.54,
            Unit::In => 72.0,
            Unit::Px => 72.0 / dpi.max(1.0),
            Unit::Pica => 12.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMode {
    Rgb,
    Cmyk,
    Gray,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub title: String,
    pub kind: DocKind,
    pub pages: Vec<Page>,
    pub masters: Vec<Page>,
    pub facing: bool,
    pub bleed: f64,
    pub dpi: f64,
    pub color_mode: ColorMode,
    pub unit: Unit,
    pub stories: Vec<Story>,
    pub para_styles: Vec<ParaStyle>,
    pub char_styles: Vec<CharStyle>,
    pub swatches: Vec<Swatch>,
    pub next_id: u64,
    pub start_number: u32,
}

/// Where a node lives: a page (or master) and the index path down the layer tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodePath {
    pub master: bool,
    pub page: usize,
    pub idx: Vec<usize>,
}

impl Document {
    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
    pub fn page_list(&self, master: bool) -> &Vec<Page> {
        if master {
            &self.masters
        } else {
            &self.pages
        }
    }
    pub fn page_list_mut(&mut self, master: bool) -> &mut Vec<Page> {
        if master {
            &mut self.masters
        } else {
            &mut self.pages
        }
    }
    pub fn find(&self, id: u64) -> Option<NodePath> {
        fn rec(nodes: &[Node], id: u64, path: &mut Vec<usize>) -> bool {
            for (i, n) in nodes.iter().enumerate() {
                path.push(i);
                if n.id == id || rec(&n.children, id, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
        for master in [false, true] {
            for (pi, p) in self.page_list(master).iter().enumerate() {
                let mut path = vec![];
                if rec(&p.layers, id, &mut path) {
                    return Some(NodePath { master, page: pi, idx: path });
                }
            }
        }
        None
    }
    pub fn node(&self, p: &NodePath) -> Option<&Node> {
        let page = self.page_list(p.master).get(p.page)?;
        let mut cur = page.layers.get(*p.idx.first()?)?;
        for &i in &p.idx[1..] {
            cur = cur.children.get(i)?;
        }
        Some(cur)
    }
    pub fn node_mut(&mut self, p: &NodePath) -> Option<&mut Node> {
        let page = self.page_list_mut(p.master).get_mut(p.page)?;
        let mut cur = page.layers.get_mut(*p.idx.first()?)?;
        for &i in &p.idx[1..] {
            cur = cur.children.get_mut(i)?;
        }
        Some(cur)
    }
    pub fn get(&self, id: u64) -> Option<&Node> {
        let p = self.find(id)?;
        self.node(&p)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Node> {
        let p = self.find(id)?;
        self.node_mut(&p)
    }
    /// The list holding the node at `p` and its index there.
    pub fn siblings_mut(&mut self, p: &NodePath) -> Option<(&mut Vec<Node>, usize)> {
        let (last, parent) = p.idx.split_last()?;
        let page = self.page_list_mut(p.master).get_mut(p.page)?;
        if parent.is_empty() {
            return Some((&mut page.layers, *last));
        }
        let mut cur = page.layers.get_mut(parent[0])?;
        for &i in &parent[1..] {
            cur = cur.children.get_mut(i)?;
        }
        Some((&mut cur.children, *last))
    }
    pub fn remove(&mut self, id: u64) -> Option<Node> {
        let p = self.find(id)?;
        let (list, i) = self.siblings_mut(&p)?;
        Some(list.remove(i))
    }
    pub fn story(&self, id: u64) -> Option<&Story> {
        self.stories.iter().find(|s| s.id == id)
    }
    pub fn story_mut(&mut self, id: u64) -> Option<&mut Story> {
        self.stories.iter_mut().find(|s| s.id == id)
    }
    pub fn para_style(&self, name: &str) -> Option<&ParaStyle> {
        self.para_styles.iter().find(|s| s.name == name)
    }
    /// Pages laid out on the pasteboard: the origin of each page (points).
    pub fn page_origins(&self) -> Vec<Point> {
        let gap = 48.0;
        let mut out = vec![];
        match self.kind {
            DocKind::Layout if self.facing => {
                // Page 1 alone on the right, then spreads of two.
                let mut y = 0.0;
                let w0 = self.pages.first().map(|p| p.w).unwrap_or(0.0);
                let mut i = 0;
                while i < self.pages.len() {
                    if i == 0 {
                        out.push(Point::new(w0, y));
                        y += self.pages[0].h + gap;
                        i += 1;
                    } else {
                        out.push(Point::new(0.0, y));
                        let mut h = self.pages[i].h;
                        if i + 1 < self.pages.len() {
                            out.push(Point::new(self.pages[i].w, y));
                            h = h.max(self.pages[i + 1].h);
                        }
                        y += h + gap;
                        i += 2;
                    }
                }
            }
            DocKind::Layout => {
                let mut y = 0.0;
                for p in &self.pages {
                    out.push(Point::new(0.0, y));
                    y += p.h + gap;
                }
            }
            _ => {
                // Artboards side by side.
                let mut x = 0.0;
                for p in &self.pages {
                    out.push(Point::new(x, 0.0));
                    x += p.w + gap * 2.0;
                }
            }
        }
        out
    }
    pub fn pasteboard_bounds(&self) -> Rect {
        let o = self.page_origins();
        let mut r: Option<Rect> = None;
        for (i, p) in self.pages.iter().enumerate() {
            let pr = Rect::new(o[i].x, o[i].y, o[i].x + p.w, o[i].y + p.h);
            r = Some(r.map(|x| x.union(pr)).unwrap_or(pr));
        }
        r.unwrap_or(Rect::new(0.0, 0.0, 100.0, 100.0))
    }
    /// Is the page on the left of its spread (facing pages)?
    pub fn is_left_page(&self, i: usize) -> bool {
        self.facing && i % 2 == 1
    }
    /// The page number shown for page `i`.
    pub fn page_number(&self, i: usize) -> u32 {
        self.start_number + i as u32
    }
    pub fn all_nodes(&self, f: &mut dyn FnMut(&Node)) {
        for p in self.pages.iter().chain(self.masters.iter()) {
            for l in &p.layers {
                l.walk(f);
            }
        }
    }
}

/// The default swatches every document starts with.
pub fn default_swatches() -> Vec<Swatch> {
    let s = |n: &str, h: u32, cmyk: bool| Swatch { name: n.into(), color: Rgba::hex(h), cmyk };
    vec![
        Swatch { name: "[Ninguno]".into(), color: Rgba::CLEAR, cmyk: false },
        s("[Papel]", 0xFFFFFF, true),
        s("[Negro]", 0x000000, true),
        s("Registro", 0x1A1A1A, true),
        s("Cian", 0x00A0E3, true),
        s("Magenta", 0xE4007C, true),
        s("Amarillo", 0xFFED00, true),
        s("Rojo", 0xE30613, true),
        s("Verde", 0x009640, true),
        s("Azul", 0x312783, true),
        s("Naranja", 0xF39200, true),
        s("Violeta", 0x7B5CFF, false),
        s("Grafito", 0x3A3A3C, false),
        s("Arena", 0xE9DFCF, false),
        s("Océano", 0x0A84FF, false),
        s("Menta", 0x30D158, false),
        s("Coral", 0xFF6B5A, false),
        s("Oro", 0xD4A82A, false),
    ]
}
