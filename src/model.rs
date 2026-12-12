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
    /// A spot colour (tinta plana): an ink of its own, printed on its own plate when the
    /// document is separated, with its own screen.
    #[serde(default)]
    pub spot: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    pub stops: Vec<(f32, Rgba)>,
    /// Start and end in the object's own box, 0..1 (radial: centre and a point on the edge).
    pub start: [f64; 2],
    pub end: [f64; 2],
    /// Between each colour and the next: where their half-and-half mix falls (0..1 of the way;
    /// 0.5 halfway) — how far each colour's ink reaches (Illustrator's and Affinity's
    /// midpoints). Missing ones are 0.5.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mids: Vec<f32>,
}

impl Gradient {
    pub fn linear(a: Rgba, b: Rgba) -> Gradient {
        Gradient { mids: vec![], stops: vec![(0.0, a), (1.0, b)], start: [0.0, 0.5], end: [1.0, 0.5] }
    }
    /// The midpoint between colour `i` and the next (0.5 when not set).
    pub fn mid(&self, i: usize) -> f32 {
        self.mids.get(i).copied().unwrap_or(0.5).clamp(0.02, 0.98)
    }
    /// Sets the midpoint after colour `i`.
    pub fn set_mid(&mut self, i: usize, m: f32) {
        while self.mids.len() <= i {
            self.mids.push(0.5);
        }
        self.mids[i] = m.clamp(0.02, 0.98);
    }
    /// How far from colour a to colour b at `u` (0..1 of the way) with the midpoint `m`.
    pub fn ease(u: f32, m: f32) -> f32 {
        if (m - 0.5).abs() < 1e-4 {
            return u;
        }
        u.clamp(0.0, 1.0).powf(0.5f32.ln() / m.clamp(0.02, 0.98).ln())
    }
    pub fn color_at(&self, t: f32) -> Rgba {
        if self.stops.is_empty() {
            return Rgba::BLACK;
        }
        let mut prev = self.stops[0];
        if t <= prev.0 {
            return prev.1;
        }
        for (i, &s) in self.stops[1..].iter().enumerate() {
            if t <= s.0 {
                let span = (s.0 - prev.0).max(1e-6);
                return prev.1.lerp(s.1, Gradient::ease((t - prev.0) / span, self.mid(i)));
            }
            prev = s;
        }
        prev.1
    }
    /// The stops a renderer that mixes colours evenly draws: the colours, with more between
    /// any two whose midpoint isn't halfway (so the mix follows it).
    pub fn render_stops(&self) -> Vec<(f32, Rgba)> {
        let mut out: Vec<(f32, Rgba)> = vec![];
        for (i, &s) in self.stops.iter().enumerate() {
            if i > 0 {
                let (p, m) = (self.stops[i - 1], self.mid(i - 1));
                if (m - 0.5).abs() > 1e-3 {
                    for k in 1..12 {
                        let u = k as f32 / 12.0;
                        out.push((p.0 + (s.0 - p.0) * u, p.1.lerp(s.1, Gradient::ease(u, m))));
                    }
                }
            }
            out.push(s);
        }
        out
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
    /// Dots on a grid, plain or fading (a halftone).
    Dots(DotsFill),
    /// A pattern computed from settings, coloured by a gradient.
    Procedural(ProcFill),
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
            Paint::Dots(d) => Some(d.fg),
            Paint::Procedural(p) => p.colors.stops.first().map(|s| s.1),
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
            Paint::Dots(d) => {
                let (fu, fv) = ((u * 6.0).fract() - 0.5, (v * 6.0).fract() - 0.5);
                if (fu * fu + fv * fv).sqrt() < 0.3 {
                    d.fg
                } else {
                    d.bg
                }
            }
            Paint::Procedural(p) => p.colors.color_at((((u * 7.0).sin() * (v * 5.0).cos() + 1.0) / 2.0) as f32),
        }
    }
    /// Where a pattern, texture, dot or procedural fill starts (moved on the canvas).
    pub fn offset_mut(&mut self) -> Option<&mut [f64; 2]> {
        match self {
            Paint::Pattern(p) => Some(&mut p.offset),
            Paint::Texture(t) => Some(&mut t.offset),
            Paint::Dots(d) => Some(&mut d.offset),
            Paint::Procedural(p) => Some(&mut p.offset),
            _ => None,
        }
    }
    /// The size (points) and turn (degrees, when it has one) of a pattern-like fill, for its
    /// handles on the canvas.
    pub fn tile_mut(&mut self) -> Option<(&mut f64, Option<&mut f64>)> {
        match self {
            Paint::Pattern(p) => Some((&mut p.scale, Some(&mut p.angle))),
            Paint::Dots(d) => Some((&mut d.spacing, Some(&mut d.angle))),
            Paint::Procedural(p) => Some((&mut p.scale, Some(&mut p.angle))),
            Paint::Texture(t) => Some((&mut t.scale, None)),
            _ => None,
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
    /// Variable width as saved before width points: start, middle and end (read as three points).
    #[serde(default)]
    pub profile: Option<[f64; 3]>,
    /// Variable width: its control points along the line, as many as wanted.
    #[serde(default)]
    pub widths: Vec<WidthPoint>,
    /// Markers of its own (the arrowhead editor's) at the start and end, over the built-in
    /// arrowheads, and on every node between them (Inkscape's mid markers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_marker: Option<Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_marker: Option<Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mid_marker: Option<Marker>,
    /// A rough, dry-brush edge (0: smooth; 1: very rough).
    #[serde(default)]
    pub rough: f64,
    /// Motifs along the line (art, pattern and scatter brushes), vector or pixel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motif: Option<Motif>,
    /// More lines beside the first (InDesign's striped strokes): up to three, each with its own
    /// colour, width, dashes and gap to the next; together they sit inside, on or outside the
    /// outline as the first one says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<StrokeLine>,
    /// The gap between the first line and the next one.
    #[serde(default = "default_line_gap")]
    pub line_gap: f64,
    /// The line drawn as a pattern: waves, zigzag, saw teeth, diamonds or slanted bars.
    #[serde(default)]
    pub pattern: LinePattern,
    /// How far apart its dashes, dots or pattern repeats are (1: as designed; 2: twice as far).
    #[serde(default = "default_spacing")]
    pub spacing: f64,
    /// How high the pattern swings across the line (1: as designed; 0 is read as 1).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub pattern_height: f64,
}

fn is_zero_f64(v: &f64) -> bool {
    *v == 0.0
}

fn default_line_gap() -> f64 {
    2.0
}

fn default_spacing() -> f64 {
    1.0
}

/// A line drawn as a pattern along its path (CorelDRAW's and Illustrator's decorated lines).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LinePattern {
    #[default]
    None,
    Wave,
    Zigzag,
    Saw,
    Diamonds,
    SlashRight,
    SlashLeft,
    Scallops,
}

impl LinePattern {
    pub const ALL: [LinePattern; 8] = [LinePattern::None, LinePattern::Wave, LinePattern::Zigzag, LinePattern::Saw, LinePattern::Diamonds, LinePattern::SlashRight, LinePattern::SlashLeft, LinePattern::Scallops];
    pub fn name(self) -> &'static str {
        match self {
            LinePattern::None => "Línea",
            LinePattern::Wave => "Ondas",
            LinePattern::Zigzag => "Zigzag",
            LinePattern::Saw => "Sierra",
            LinePattern::Diamonds => "Diamantes",
            LinePattern::SlashRight => "Barras a la derecha",
            LinePattern::SlashLeft => "Barras a la izquierda",
            LinePattern::Scallops => "Festones",
        }
    }
    /// How far the pattern reaches across the line, in line widths (each side).
    pub fn reach(self) -> f64 {
        match self {
            LinePattern::None => 0.5,
            LinePattern::Wave | LinePattern::Zigzag | LinePattern::Saw | LinePattern::Scallops => 3.0,
            LinePattern::Diamonds => 1.6,
            LinePattern::SlashRight | LinePattern::SlashLeft => 3.0,
        }
    }
}

/// One more line of a stroke of several lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrokeLine {
    pub color: Rgba,
    pub width: f64,
    /// Dash and gap lengths in multiples of its width (empty: solid).
    pub dash: Vec<f64>,
    /// The gap to the next line.
    pub gap: f64,
}

impl Default for StrokeLine {
    fn default() -> Self {
        StrokeLine { color: Rgba::hex(0x1D1D1F), width: 1.0, dash: vec![], gap: 2.0 }
    }
}

impl StrokeStyle {
    /// The most lines a stroke has besides its first.
    pub const MAX_LINES: usize = 3;
    /// Every line of the stroke, the first one first: paint, width, dashes and gap to the next.
    pub fn all_lines(&self) -> Vec<(Paint, f64, Vec<f64>, f64)> {
        let mut v = vec![(self.paint.clone(), self.width, self.dash.clone(), self.line_gap.max(0.0))];
        for l in self.lines.iter().take(Self::MAX_LINES) {
            v.push((Paint::Solid(l.color), l.width.max(0.0), l.dash.clone(), l.gap.max(0.0)));
        }
        v
    }
    /// How wide all its lines are together, with their gaps.
    pub fn band_width(&self) -> f64 {
        let lines = self.all_lines();
        let n = lines.len();
        lines.iter().enumerate().map(|(i, l)| l.1 + if i + 1 < n { l.3 } else { 0.0 }).sum()
    }
}

/// A control point of a variable-width line: where along it (0 its start, 1 its end) and how
/// wide it is there, as a fraction of the line's width.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidthPoint {
    pub t: f64,
    pub w: f64,
}

impl WidthPoint {
    pub const fn new(t: f64, w: f64) -> WidthPoint {
        WidthPoint { t, w }
    }
}

/// The width between control points, eased from one to the next (a smooth swelling, as
/// Illustrator's width tool draws it); before the first and after the last it stays.
pub fn width_at(points: &[WidthPoint], t: f64) -> f64 {
    let Some(first) = points.first() else { return 1.0 };
    if t <= first.t {
        return first.w;
    }
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t <= b.t {
            let u = if b.t - a.t > 1e-9 { (t - a.t) / (b.t - a.t) } else { 1.0 };
            let s = u * u * (3.0 - 2.0 * u);
            return a.w + (b.w - a.w) * s;
        }
    }
    points.last().map(|p| p.w).unwrap_or(1.0)
}

impl StrokeStyle {
    /// The variable width's control points in order along the line, or None for an even width
    /// (an old three-value profile is read as three points).
    pub fn width_points(&self) -> Option<Vec<WidthPoint>> {
        if !self.widths.is_empty() {
            let mut v = self.widths.clone();
            v.sort_by(|a, b| a.t.total_cmp(&b.t));
            return Some(v);
        }
        self.profile.map(|[s, m, e]| vec![WidthPoint::new(0.0, s), WidthPoint::new(0.5, m), WidthPoint::new(1.0, e)])
    }
}

/// A named dash pattern of the document's library (dashes and gaps, in line widths).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedDash {
    pub name: String,
    pub dash: Vec<f64>,
}

/// A named width profile of the document's library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedProfile {
    pub name: String,
    pub widths: Vec<WidthPoint>,
}

/// A brush for lines (CorelDRAW's artistic media, Illustrator's brushes): how the line swells,
/// its pen, ends, corners and dashes; the colour and base width stay the line's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushPreset {
    pub name: String,
    pub widths: Vec<WidthPoint>,
    pub nib: Option<Nib>,
    pub cap: Cap,
    pub join: Join,
    pub dash: Vec<f64>,
    #[serde(default)]
    pub rough: f64,
    #[serde(default)]
    pub motif: Option<Motif>,
    #[serde(default)]
    pub mid_marker: Option<Marker>,
}

impl BrushPreset {
    fn plain(name: &str, widths: Vec<WidthPoint>, nib: Option<Nib>, dash: Vec<f64>) -> BrushPreset {
        BrushPreset { name: name.into(), widths, nib, cap: Cap::Round, join: Join::Round, dash, rough: 0.0, motif: None, mid_marker: None }
    }
    /// This brush on a line style (colour and width kept).
    pub fn apply(&self, st: &StrokeStyle) -> StrokeStyle {
        StrokeStyle { widths: self.widths.clone(), profile: None, nib: self.nib, cap: self.cap, join: self.join, dash: self.dash.clone(), rough: self.rough, motif: self.motif.clone(), mid_marker: self.mid_marker.clone(), ..st.clone() }
    }
    /// A brush made from a line style.
    pub fn from_stroke(name: &str, st: &StrokeStyle) -> BrushPreset {
        BrushPreset { name: name.into(), widths: st.width_points().unwrap_or_default(), nib: st.nib, cap: st.cap, join: st.join, dash: st.dash.clone(), rough: st.rough, motif: st.motif.clone(), mid_marker: st.mid_marker.clone() }
    }
}

/// The line styles, width profiles and brushes a document keeps besides the built-in ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrokeLibrary {
    pub dashes: Vec<NamedDash>,
    pub profiles: Vec<NamedProfile>,
    pub brushes: Vec<BrushPreset>,
    /// Pattern tiles made from objects.
    pub patterns: Vec<PatternTile>,
    /// Arrowheads made in the arrowhead editor.
    pub arrows: Vec<Marker>,
    /// Motifs made from objects, for lines.
    pub motifs: Vec<Motif>,
    /// Corner kinds made in the corner editor, for rectangles.
    pub corners: Vec<CustomCorner>,
}

/// The built-in dash patterns (dashes and gaps in line widths; 0.01 draws a dot with round ends).
pub fn builtin_dashes() -> Vec<NamedDash> {
    [("Continuo", vec![]), ("Guiones", vec![4.0, 2.0]), ("Puntos", vec![0.01, 2.0]), ("Guion y punto", vec![5.0, 2.0, 0.01, 2.0]), ("Guion largo", vec![9.0, 3.0]), ("Puntos espaciados", vec![0.01, 4.0]), ("Guion, dos puntos", vec![6.0, 2.0, 0.01, 2.0, 0.01, 2.0])].into_iter().map(|(n, d)| NamedDash { name: n.into(), dash: d }).collect()
}

/// The built-in width profiles.
pub fn builtin_profiles() -> Vec<NamedProfile> {
    let p = |t: f64, w: f64| WidthPoint::new(t, w);
    [
        ("Uniforme", vec![p(0.0, 1.0), p(1.0, 1.0)]),
        ("Afilado en los extremos", vec![p(0.0, 0.15), p(0.5, 1.0), p(1.0, 0.15)]),
        ("Afilado al final", vec![p(0.0, 1.0), p(1.0, 0.08)]),
        ("Afilado al inicio", vec![p(0.0, 0.08), p(1.0, 1.0)]),
        ("Hinchado", vec![p(0.0, 0.35), p(0.5, 1.6), p(1.0, 0.35)]),
        ("Cintura", vec![p(0.0, 1.2), p(0.5, 0.3), p(1.0, 1.2)]),
        ("Pincelada", vec![p(0.0, 0.1), p(0.18, 1.15), p(0.7, 0.8), p(1.0, 0.05)]),
    ]
    .into_iter()
    .map(|(n, w)| NamedProfile { name: n.into(), widths: w })
    .collect()
}

/// The built-in brushes.
pub fn builtin_brushes() -> Vec<BrushPreset> {
    let p = |t: f64, w: f64| WidthPoint::new(t, w);
    let plain = BrushPreset::plain;
    let rough = |b: BrushPreset, r: f64| BrushPreset { rough: r, ..b };
    vec![
        plain("Pincel cónico", vec![p(0.0, 0.12), p(0.5, 1.0), p(1.0, 0.12)], None, vec![]),
        plain("Tinta", vec![p(0.0, 0.3), p(0.15, 1.1), p(0.6, 0.7), p(1.0, 0.15)], None, vec![]),
        plain("Rotulador", vec![], None, vec![]),
        plain("Plumilla caligráfica", vec![], Some(Nib { angle: 40.0, thin: 0.15 }), vec![]),
        plain("Pincel redondo", vec![p(0.0, 0.05), p(0.2, 0.9), p(0.7, 1.0), p(1.0, 0.05)], None, vec![]),
        plain("Pincel plano", vec![], Some(Nib { angle: 0.0, thin: 0.3 }), vec![]),
        plain("Caligrafía 30°", vec![p(0.0, 0.6), p(0.5, 1.0), p(1.0, 0.6)], Some(Nib { angle: 30.0, thin: 0.1 }), vec![]),
        plain("Cola de cometa", vec![p(0.0, 1.0), p(1.0, 0.02)], None, vec![]),
        plain("Lágrima", vec![p(0.0, 0.02), p(0.85, 1.0), p(1.0, 0.6)], None, vec![]),
        plain("Hinchado", vec![p(0.0, 0.3), p(0.5, 1.6), p(1.0, 0.3)], None, vec![]),
        rough(plain("Pincel seco", vec![p(0.0, 0.2), p(0.3, 1.0), p(1.0, 0.4)], None, vec![]), 0.55),
        rough(plain("Carboncillo", vec![p(0.0, 0.5), p(0.5, 1.0), p(1.0, 0.5)], None, vec![]), 0.8),
        rough(plain("Lápiz de grafito", vec![], None, vec![]), 0.35),
        rough(plain("Tiza", vec![p(0.0, 0.7), p(1.0, 0.9)], None, vec![]), 1.0),
        rough(plain("Tinta china mojada", vec![p(0.0, 0.4), p(0.1, 1.2), p(0.8, 0.9), p(1.0, 0.1)], None, vec![]), 0.2),
    ]
}

/// The built-in motifs for lines (Trazado ▸ Motivo a lo largo del trazado), kept apart from the
/// brushes.
pub fn builtin_motifs() -> Vec<Motif> {
    vec![
        Motif { name: "Hojas".into(), shapes: vec![crate::model_ext::leaf_shape()], w: 2.0, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.15, rotate: true, keep_line: true, ..Default::default() },
        Motif { name: "Estrellas dispersas".into(), shapes: vec![crate::model_ext::star_shape()], w: 1.0, h: 1.0, mode: MotifMode::Scatter, size: 3.0, spacing: 0.6, rotate: true, scatter: 1.2, jitter: 0.6, ..Default::default() },
        Motif { name: "Cadena".into(), shapes: vec![crate::model_ext::link_shape()], w: 2.0, h: 1.0, mode: MotifMode::Repeat, size: 2.5, spacing: -0.12, rotate: true, ..Default::default() },
        Motif { name: "Puntos de colores".into(), shapes: vec![crate::model_ext::dot_shape()], w: 1.0, h: 1.0, mode: MotifMode::Scatter, size: 2.0, spacing: 0.4, rotate: false, scatter: 0.8, jitter: 0.7, ..Default::default() },
        Motif { name: "Cinta trenzada".into(), shapes: crate::model_ext::braid_shapes(), w: 2.0, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, ..Default::default() },
        Motif { name: "Flecha dibujada".into(), shapes: vec![crate::model_ext::arrow_body_shape()], w: 6.0, h: 1.0, mode: MotifMode::Stretch, size: 3.0, keep_ends: Some([0.3, 4.3]), ..Default::default() },
        Motif { name: "Cuerda".into(), shapes: crate::model_ext::rope_shapes(), w: 0.42, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Encestado".into(), shapes: crate::model_ext::basket_shapes(), w: 2.0, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Greca".into(), shapes: crate::model_ext::greek_key_shapes(), w: 1.0, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Perlas".into(), shapes: crate::model_ext::pearl_shapes(), w: 1.5, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Laurel".into(), shapes: crate::model_ext::laurel_shapes(), w: 1.2, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Cremallera".into(), shapes: crate::model_ext::zipper_shapes(), w: 0.8, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Alambre de espino".into(), shapes: crate::model_ext::barbed_shapes(), w: 1.6, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Pespunte".into(), shapes: crate::model_ext::stitch_shapes(), w: 1.0, h: 1.0, mode: MotifMode::Repeat, size: 2.0, spacing: 0.15, rotate: true, tint: false, ..Default::default() },
        Motif { name: "Ola".into(), shapes: crate::model_ext::wave_scroll_shapes(), w: 1.2, h: 1.0, mode: MotifMode::Repeat, size: 3.0, spacing: 0.0, rotate: true, tint: false, ..Default::default() },
    ]
}

impl Default for StrokeStyle {
    fn default() -> Self {
        StrokeStyle { paint: Paint::None, width: 1.0, cap: Cap::Butt, join: Join::Miter, miter: 4.0, dash: vec![], align: StrokeAlign::Center, start_arrow: ArrowHead::None, end_arrow: ArrowHead::None, nib: None, profile: None, widths: vec![], start_marker: None, end_marker: None, mid_marker: None, rough: 0.0, motif: None, lines: vec![], line_gap: 2.0, pattern: LinePattern::None, spacing: 1.0, pattern_height: 0.0 }
    }
}

impl StrokeStyle {
    pub fn solid(c: Rgba, w: f64) -> Self {
        StrokeStyle { paint: Paint::Solid(c), width: w, ..Default::default() }
    }
    pub fn visible(&self) -> bool {
        !self.paint.is_none() && self.width > 0.0
    }
    /// Its dashes with their gaps spaced out as `spacing` says (line widths).
    pub fn dash_spaced(&self) -> Vec<f64> {
        let k = if self.spacing.is_finite() { self.spacing.clamp(0.1, 10.0) } else { 1.0 };
        self.dash.iter().enumerate().map(|(i, d)| if i % 2 == 1 { d * k } else { *d }).collect()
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
    /// Symmetric (with `smooth`): both handles keep the same length, one mirroring the other.
    #[serde(default)]
    pub sym: bool,
    /// Where a curve meets a straight stretch (FreeHand's connector point): the curve's handle
    /// keeps the line's direction, so the curve runs into the line smoothly; the handle towards
    /// the line is hidden. Choosing a type in the palette turns it into that type.
    #[serde(default)]
    pub connector: bool,
}

impl PNode {
    pub fn corner(x: f64, y: f64) -> PNode {
        PNode { p: [x, y], cin: [x, y], cout: [x, y], smooth: false, sym: false, connector: false }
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
                    s.nodes.push(PNode { p: pt(p), cin: c2, cout: pt(p), smooth: true, sym: false, connector: false });
                }
                PathEl::CurveTo(c1, c2, p) => {
                    let s = cur.get_or_insert_with(SubPath::default);
                    if let Some(l) = s.nodes.last_mut() {
                        l.cout = pt(c1);
                    }
                    s.nodes.push(PNode { p: pt(p), cin: pt(c2), cout: pt(p), smooth: true, sym: false, connector: false });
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
    // Formas y figuras (2026-11-20): Affinity's range of shapes, in Pixelmator's collections.
    RightTriangle,
    Parallelogram,
    Semicircle,
    QuarterCircle,
    Segment,
    Arc,
    Tear,
    Leaf,
    Frame,
    Corner,
    RoundCorner,
    XMark,
    Check,
    Cylinder,
    Cube,
    DoubleStar,
    SquareStar,
    Seal,
    Sun,
    Flower,
    Gem,
    Chevron,
    HomePlate,
    QuadArrow,
    CurvedArrow,
    UTurnArrow,
    CircularArrow,
    CalloutEllipse,
    Bookmark,
    Tag,
    Shield,
    Flag,
    Pin,
    House,
    Ribbon,
    Cat,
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
    ("Conector a otro Lienzo", "shape:flow-off-page"),
    ("Retraso", "shape:flow-delay"),
    ("Operación manual", "shape:flow-manual-op"),
    ("Pantalla", "shape:flow-display"),
    ("Triángulo rectángulo", "shape:right-triangle"),
    ("Paralelogramo", "shape:parallelogram"),
    ("Semicírculo", "shape:semicircle"),
    ("Cuarto de círculo", "shape:quarter-circle"),
    ("Segmento circular", "shape:segment"),
    ("Arco", "shape:arc"),
    ("Lágrima", "shape:tear"),
    ("Hoja", "shape:leaf"),
    ("Marco", "shape:frame"),
    ("Esquina", "shape:corner"),
    ("Esquina redondeada", "shape:round-corner"),
    ("Aspa", "shape:x-mark"),
    ("Visto", "shape:check"),
    ("Cilindro", "shape:cylinder"),
    ("Cubo", "shape:cube"),
    ("Estrella doble", "shape:double-star"),
    ("Estrella cuadrada", "shape:square-star"),
    ("Sello", "shape:seal"),
    ("Sol", "shape:sun"),
    ("Flor", "shape:flower"),
    ("Gema", "shape:gem"),
    ("Galón", "shape:chevron"),
    ("Pentágono de flecha", "shape:home-plate"),
    ("Flecha de cuatro puntas", "shape:quad-arrow"),
    ("Flecha curva", "shape:curved-arrow"),
    ("Flecha en U", "shape:u-turn-arrow"),
    ("Flecha circular", "shape:circular-arrow"),
    ("Bocadillo elíptico", "shape:callout-ellipse"),
    ("Marcador", "shape:bookmark"),
    ("Etiqueta", "shape:tag"),
    ("Escudo", "shape:shield"),
    ("Bandera", "shape:flag"),
    ("Marcador de mapa", "shape:pin"),
    ("Casa", "shape:house"),
    ("Cinta", "shape:ribbon"),
    ("Gato", "shape:cat"),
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
    pub const COUNT: usize = 69;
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
        ShapeKind::RightTriangle,
        ShapeKind::Parallelogram,
        ShapeKind::Semicircle,
        ShapeKind::QuarterCircle,
        ShapeKind::Segment,
        ShapeKind::Arc,
        ShapeKind::Tear,
        ShapeKind::Leaf,
        ShapeKind::Frame,
        ShapeKind::Corner,
        ShapeKind::RoundCorner,
        ShapeKind::XMark,
        ShapeKind::Check,
        ShapeKind::Cylinder,
        ShapeKind::Cube,
        ShapeKind::DoubleStar,
        ShapeKind::SquareStar,
        ShapeKind::Seal,
        ShapeKind::Sun,
        ShapeKind::Flower,
        ShapeKind::Gem,
        ShapeKind::Chevron,
        ShapeKind::HomePlate,
        ShapeKind::QuadArrow,
        ShapeKind::CurvedArrow,
        ShapeKind::UTurnArrow,
        ShapeKind::CircularArrow,
        ShapeKind::CalloutEllipse,
        ShapeKind::Bookmark,
        ShapeKind::Tag,
        ShapeKind::Shield,
        ShapeKind::Flag,
        ShapeKind::Pin,
        ShapeKind::House,
        ShapeKind::Ribbon,
        ShapeKind::Cat,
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
        (ShapeKind::FlowProcess.idx()..=ShapeKind::FlowDisplay.idx()).contains(&self.idx())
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
            ShapeKind::Parallelogram => p("Inclinación", 25.0, 0.0, 80.0, " %", false),
            ShapeKind::Segment => p("Ángulo", 140.0, 20.0, 340.0, "°", false),
            ShapeKind::Arc => p("Ángulo", 180.0, 20.0, 350.0, "°", false),
            ShapeKind::Frame => p("Grosor", 15.0, 2.0, 45.0, " %", false),
            ShapeKind::Corner | ShapeKind::RoundCorner => p("Grosor", 30.0, 5.0, 90.0, " %", false),
            ShapeKind::XMark => p("Grosor", 24.0, 8.0, 60.0, " %", false),
            ShapeKind::DoubleStar => p("Puntas", 8.0, 3.0, 30.0, "", true),
            ShapeKind::SquareStar => p("Puntas", 6.0, 3.0, 30.0, "", true),
            ShapeKind::Seal => p("Ondas", 14.0, 6.0, 40.0, "", true),
            ShapeKind::Sun => p("Rayos", 12.0, 6.0, 36.0, "", true),
            ShapeKind::Flower => p("Pétalos", 6.0, 3.0, 16.0, "", true),
            ShapeKind::Chevron => p("Punta", 40.0, 10.0, 90.0, " %", false),
            ShapeKind::HomePlate => p("Punta", 30.0, 5.0, 90.0, " %", false),
            ShapeKind::CalloutEllipse => p("Cola", 30.0, 15.0, 85.0, " %", false),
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

/// Whether a preset shape has no settings beyond its first (they aren't written then).
fn no_extras(x: &[f64; 4]) -> bool {
    x.iter().all(|v| *v == 0.0)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Geom {
    /// A rectangle from (0,0) to (w,h) with rounded corners: `r` all of them, or `rc` each one
    /// (top left, top right, bottom right, bottom left), as Affinity's corners.
    Rect {
        w: f64,
        h: f64,
        r: f64,
        #[serde(default)]
        rc: Option<[f64; 4]>,
        /// How each corner is cut (None: all rounded).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ck: Option<[CornerKind; 4]>,
    },
    Ellipse { w: f64, h: f64 },
    /// A regular polygon or star inside (0,0)-(w,h); `inner` is the star's inner radius ratio
    /// (how sharp its points are), `round` how far along each side its corners are rounded
    /// (0..0.5) and `twist` how far its inner points turn towards the next point (-1..1).
    Polygon {
        w: f64,
        h: f64,
        sides: u32,
        star: bool,
        inner: f64,
        #[serde(default)]
        round: f64,
        #[serde(default)]
        twist: f64,
    },
    /// One of the Shape tool's other shapes inside (0,0)-(w,h), with its setting `a` and, for
    /// the triangle and the gear, more of them in `x` (0: its default): a triangle's kind and
    /// the rounding of its corners; a gear's pitch, clearance and root circles and its tooth face.
    Preset {
        kind: ShapeKind,
        w: f64,
        h: f64,
        a: f64,
        #[serde(default, skip_serializing_if = "no_extras")]
        x: [f64; 4],
    },
    Path(VPath),
    /// A table of text cells inside (0,0)-(w,h).
    Table(Box<TableData>),
    /// A diagram that lays itself out (Graph: mind maps, org charts, flows...), in its own
    /// units round its root.
    Diagram(Box<crate::graph::Diagram>),
    /// A chart drawn from its own table of numbers (Chart) inside (0,0)-(w,h); the object's fill
    /// and stroke are its background and border.
    Chart(Box<crate::chart::Chart>),
    /// A package's dieline drawn from its measurements (Pack), in its own units; the object's
    /// fill is its printed area.
    Pack(Box<crate::pack::Package>),
    /// A barcode or 2D code made from its data (Code), in its own units; the object's fill
    /// paints its bars or modules over its own background.
    Code(Box<crate::codes::Code>),
    /// A formula laid out from its source (Math), in its own units; the object's fill paints it.
    Math(Box<crate::mathobj::Formula>),
    /// A dimension line (Cotas): what it measures, its lines and its value, in its own units;
    /// the object's fill paints it.
    Dim(Box<crate::dims::Dimension>),
}

impl Geom {
    pub fn to_bez(&self) -> BezPath {
        let mut b = self.to_bez_raw();
        // kurbo leaves some closed shapes (ellipses, rounded rectangles) without a close.
        let open = match self {
            Geom::Path(_) => true,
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
            Geom::Chart(c) => Some((&mut c.w, &mut c.h)),
            Geom::Path(_) | Geom::Diagram(_) | Geom::Pack(_) | Geom::Code(_) | Geom::Math(_) | Geom::Dim(_) => None,
        }
    }

    fn to_bez_raw(&self) -> BezPath {
        match self {
            Geom::Rect { w, h, ck: Some(kinds), .. } if kinds.iter().any(|k| *k != CornerKind::Rounded) && self.rect_radii().is_some_and(|r| r.iter().any(|v| *v > 0.0)) => {
                cornered_rect(Rect::new(0.0, 0.0, *w, *h), self.rect_radii().unwrap_or([0.0; 4]), *kinds)
            }
            Geom::Rect { w, h, .. } => {
                let rect = Rect::new(0.0, 0.0, *w, *h);
                let [tl, tr, br, bl] = self.rect_radii().unwrap_or([0.0; 4]);
                if tl + tr + br + bl > 0.0 {
                    kurbo::RoundedRect::from_rect(rect.abs(), kurbo::RoundedRectRadii::new(tl, tr, br, bl)).to_path(0.1)
                } else {
                    rect.to_path(0.1)
                }
            }
            Geom::Ellipse { w, h } => kurbo::Ellipse::from_rect(Rect::new(0.0, 0.0, *w, *h)).to_path(0.05),
            Geom::Polygon { round, .. } => {
                let pts = self.polygon_points();
                let n = pts.len();
                let mut b = BezPath::new();
                let round = round.clamp(0.0, 0.5);
                if round <= 1e-6 {
                    for (i, p) in pts.iter().enumerate() {
                        if i == 0 {
                            b.move_to(*p);
                        } else {
                            b.line_to(*p);
                        }
                    }
                } else {
                    // Each corner cut `round` of the way along its sides and curved through it.
                    for i in 0..n {
                        let (prev, v, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
                        let a = v + (prev - v) * round;
                        let z = v + (next - v) * round;
                        if i == 0 {
                            b.move_to(a);
                        } else {
                            b.line_to(a);
                        }
                        b.quad_to(v, z);
                    }
                }
                b.close_path();
                b
            }
            // The triangle and the gear are drawn in their own size (their rounding and circles
            // keep their shape whatever the box).
            Geom::Preset { kind: ShapeKind::Triangle, w, h, a, x } => crate::figures::triangle_path(*w, *h, *a / 100.0, x[0].round().clamp(0.0, 2.0) as u8, x[1]),
            Geom::Preset { kind: ShapeKind::Cog, w, h, a, x } => crate::figures::gear_path(*w, *h, *a, x),
            Geom::Preset { kind, w, h, a, .. } => {
                let mut b = kind.unit_path(*a);
                b.apply_affine(Affine::scale_non_uniform(*w, *h));
                b
            }
            Geom::Path(p) => p.to_bez(),
            Geom::Table(t) => Rect::new(0.0, 0.0, t.w, t.shown_h()).to_path(0.1),
            Geom::Diagram(d) => d.bounds().to_path(0.1),
            Geom::Pack(p) => match &p.built {
                Some(n) if !n.area.elements().is_empty() => n.area.clone(),
                _ => p.bounds().to_path(0.1),
            },
            Geom::Code(c) => match &c.built {
                Some(b) if !b.path.elements().is_empty() => b.path.clone(),
                _ => c.bounds().to_path(0.1),
            },
            Geom::Math(f) => match &f.built {
                Some(b) if !b.path.elements().is_empty() => b.path.clone(),
                _ => f.bounds().to_path(0.1),
            },
            Geom::Dim(d) => match &d.built {
                Some(b) if !b.path.elements().is_empty() => b.path.clone(),
                _ => d.bounds().to_path(0.1),
            },
            Geom::Chart(c) => {
                let r = Rect::new(0.0, 0.0, c.w, c.h);
                let k = c.corner.clamp(0.0, c.w.abs().min(c.h.abs()) / 2.0);
                if k > 0.0 {
                    kurbo::RoundedRect::from_rect(r.abs(), k).to_path(0.1)
                } else {
                    r.to_path(0.1)
                }
            }
        }
    }
    /// A rectangle's corner radii (top left, top right, bottom right, bottom left), each no more
    /// than half the shorter side.
    pub fn rect_radii(&self) -> Option<[f64; 4]> {
        let Geom::Rect { w, h, r, rc, .. } = self else { return None };
        let most = (w.abs() / 2.0).min(h.abs() / 2.0).max(0.0);
        Some(rc.unwrap_or([*r; 4]).map(|v| v.clamp(0.0, most)))
    }
    /// A polygon's or star's corners, from the top clockwise (a star's inner points turned by
    /// its twist).
    pub fn polygon_points(&self) -> Vec<kurbo::Point> {
        let Geom::Polygon { w, h, sides, star, inner, twist, .. } = self else { return vec![] };
        let n = (*sides).max(3) as usize;
        let (cx, cy, rx, ry) = (w / 2.0, h / 2.0, w / 2.0, h / 2.0);
        let count = if *star { n * 2 } else { n };
        let step = std::f64::consts::TAU / count as f64;
        (0..count)
            .map(|i| {
                let inner_pt = *star && i % 2 == 1;
                let a = -std::f64::consts::FRAC_PI_2 + i as f64 * step + if inner_pt { twist.clamp(-1.0, 1.0) * step } else { 0.0 };
                let k = if inner_pt { *inner } else { 1.0 };
                kurbo::Point::new(cx + rx * k * a.cos(), cy + ry * k * a.sin())
            })
            .collect()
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
            Geom::Diagram(_) => "mode-graph",
            Geom::Chart(c) => c.kind.icon(),
            Geom::Pack(p) => p.kind.icon(),
            Geom::Code(_) => "code-tool",
            Geom::Math(_) => "formula",
            Geom::Dim(_) => "dimension",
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
            Geom::Table(t) => Rect::new(0.0, 0.0, t.w, t.shown_h()).abs(),
            Geom::Diagram(d) => d.bounds(),
            // A chart's box is what it shows (its titles, axes, legend...) unless its background
            // or border is drawn: then it's the whole frame.
            Geom::Chart(c) => {
                let frame = Rect::new(0.0, 0.0, c.w, c.h).abs();
                if !self.fill.is_none() || self.stroke.visible() {
                    frame
                } else {
                    c.built.as_ref().map(|b| b.content).filter(|r| r.width() > 0.0 && r.height() > 0.0).unwrap_or(frame)
                }
            }
            Geom::Pack(p) => p.bounds(),
            Geom::Code(c) => c.bounds(),
            Geom::Math(f) => f.bounds(),
            Geom::Dim(d) => d.bounds(),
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
    /// Justified, last line to the left.
    Justify,
    /// Justified, last line too.
    JustifyAll,
    /// Justified, last line centred.
    JustifyCenter,
    /// Justified, last line to the right.
    JustifyRight,
    /// Towards the spine (InDesign and Affinity): left on right-hand pages, right on left-hand ones.
    ToSpine,
    /// Away from the spine.
    AwayFromSpine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
    /// The lines spread over the frame's height (vertical justification).
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Caps {
    Normal,
    All,
    /// Small capitals: the font's own (OpenType smcp) or lowercase set as smaller capitals.
    Small,
    /// Everything in small capitals (capitals too: c2sc).
    AllSmall,
}

/// How letters are spaced in pairs (InDesign's and Affinity's kerning).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Kerning {
    /// The font's own pairs.
    #[default]
    Metrics,
    /// Worked out from the letters' shapes (for fonts with poor pairs, and mixed fonts).
    Optical,
    /// None.
    None,
}

/// The figures a font draws (OpenType lnum, onum, tnum, pnum).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Figures {
    #[default]
    Default,
    TabularLining,
    ProportionalOldstyle,
    ProportionalLining,
    TabularOldstyle,
}

/// The OpenType features of a piece of text (Affinity's Typography panel, InDesign's OpenType
/// menu).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtFeatures {
    /// Standard ligatures (fi, fl...).
    pub liga: bool,
    /// Discretionary ligatures (ct, st...).
    pub dlig: bool,
    /// Contextual alternates.
    pub calt: bool,
    /// Swashes.
    pub swsh: bool,
    /// Fractions (1/2 → ½).
    pub frac: bool,
    /// Ordinals (1o → 1º).
    pub ordn: bool,
    /// Slashed zero.
    pub zero: bool,
    /// Stylistic alternates.
    pub salt: bool,
    /// Stylistic sets on: bit 0 is ss01 … bit 19 ss20.
    pub ss: u32,
    pub figures: Figures,
}

impl Default for OtFeatures {
    fn default() -> Self {
        OtFeatures { liga: true, dlig: false, calt: true, swsh: false, frac: false, ordn: false, zero: false, salt: false, ss: 0, figures: Figures::Default }
    }
}

fn hundred() -> f64 {
    100.0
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
    /// How letter pairs are spaced.
    #[serde(default)]
    pub kerning: Kerning,
    /// Manual kerning after this character (thousandths of an em), set at the caret.
    #[serde(default)]
    pub kern: f64,
    /// Horizontal and vertical scale, percent.
    #[serde(default = "hundred")]
    pub hscale: f64,
    #[serde(default = "hundred")]
    pub vscale: f64,
    /// Slant (a false italic), degrees.
    #[serde(default)]
    pub skew: f64,
    /// OpenType features.
    #[serde(default)]
    pub ot: OtFeatures,
    /// The language (ISO code: es, en, pt...) for hyphenation and the font's local forms; empty:
    /// Spanish.
    #[serde(default)]
    pub lang: String,
    /// Never broken at the end of a line (InDesign's No Break).
    #[serde(default)]
    pub nobreak: bool,
    /// A colour behind the letters (a highlighter, as word processors mark text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Rgba>,
    /// Underline options (InDesign's Underline Options): weight, offset, colour, double.
    #[serde(default, skip_serializing_if = "LineOpts::is_default")]
    pub under: LineOpts,
    /// Strike-through options.
    #[serde(default, skip_serializing_if = "LineOpts::is_default")]
    pub strike_opts: LineOpts,
    /// A hyperlink: where the text takes the reader (a web address or "mailto:"), live in PDFs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// How an underline or a strike-through is drawn (InDesign's Underline and Strikethrough
/// Options): its weight, how far it moves from the font's own place, its colour and whether it's
/// doubled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LineOpts {
    /// Points; 0: the font's own.
    pub weight: f64,
    /// Points moved down (underline) or up (strike-through) from the font's place.
    pub offset: f64,
    /// Its own colour; none: the text's.
    pub color: Option<Rgba>,
    pub double: bool,
}

impl LineOpts {
    pub fn is_default(&self) -> bool {
        *self == LineOpts::default()
    }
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
            kerning: Kerning::Metrics,
            kern: 0.0,
            hscale: 100.0,
            vscale: 100.0,
            skew: 0.0,
            ot: OtFeatures::default(),
            lang: String::new(),
            nobreak: false,
            highlight: None,
            under: LineOpts::default(),
            strike_opts: LineOpts::default(),
            link: None,
        }
    }
}

/// Where a paragraph starts (InDesign's Keep Options).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ParaStart {
    #[default]
    Anywhere,
    NextColumn,
    NextFrame,
    /// On the next Lienzo (page).
    NextPage,
    /// On the next odd (right-hand) Lienzo.
    OddPage,
    /// On the next even (left-hand) Lienzo.
    EvenPage,
}

/// Which lines of a paragraph sit on the document's baseline grid (InDesign's Align to Grid).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GridAlign {
    #[default]
    None,
    All,
    First,
}

/// A border round a paragraph (InDesign's Paragraph Border, Affinity's decorations): the weight
/// of each side (top, right, bottom, left; 0: none), its colour and the room round the text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParaBorder {
    pub weight: [f64; 4],
    pub color: Rgba,
    pub pad: [f64; 4],
}

impl Default for ParaBorder {
    fn default() -> Self {
        ParaBorder { weight: [1.0; 4], color: Rgba::BLACK, pad: [4.0, 6.0, 4.0, 6.0] }
    }
}

/// What a nested style counts (InDesign's Nested Styles, Affinity's Initial Words).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum NestUnit {
    #[default]
    Words,
    Chars,
    Letters,
    Digits,
    Sentences,
    Tabs,
    /// Up to one of these characters.
    Char(String),
}

impl NestUnit {
    pub fn name(&self) -> &'static str {
        match self {
            NestUnit::Words => "palabras",
            NestUnit::Chars => "caracteres",
            NestUnit::Letters => "letras",
            NestUnit::Digits => "cifras",
            NestUnit::Sentences => "frases",
            NestUnit::Tabs => "tabulaciones",
            NestUnit::Char(_) => "el carácter",
        }
    }
}

/// A character style on the start of a paragraph: through (or up to) so many words, characters,
/// sentences, tabs or a given character; each nested style goes on where the one before ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NestedStyle {
    pub style: String,
    pub count: u32,
    pub unit: NestUnit,
    /// Through the delimiter (else up to it).
    pub through: bool,
}

/// A character style on every piece of the paragraph a pattern matches (InDesign's GREP Styles).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GrepStyle {
    pub style: String,
    pub pattern: String,
}

/// How words are split at the end of lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hyphenation {
    /// Words with at least this many letters.
    pub min_word: u32,
    /// Letters kept before and after the hyphen.
    pub before: u32,
    pub after: u32,
    /// Hyphenated lines in a row, at most (0: no limit).
    pub limit: u32,
    /// Words in capitals too.
    pub caps: bool,
}

impl Default for Hyphenation {
    fn default() -> Self {
        Hyphenation { min_word: 5, before: 2, after: 2, limit: 3, caps: true }
    }
}

/// How justified lines take their space (InDesign's Justification): word and letter spacing and
/// glyph scaling, each minimum, desired and maximum (percent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Justification {
    pub word: [f64; 3],
    pub letter: [f64; 3],
    pub glyph: [f64; 3],
    /// A line of one word: where it goes.
    pub single: Align,
}

impl Default for Justification {
    fn default() -> Self {
        Justification { word: [80.0, 100.0, 133.0], letter: [0.0, 0.0, 0.0], glyph: [100.0, 100.0, 100.0], single: Align::Left }
    }
}

/// How a paragraph's lines are chosen: line by line, or the whole paragraph at once (the
/// Knuth–Plass way, InDesign's Paragraph Composer: even spacing, fewer hyphens).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Composer {
    SingleLine,
    #[default]
    Paragraph,
}

/// A rule above or below a paragraph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParaRule {
    pub weight: f64,
    pub color: Rgba,
    /// From the baseline (above: up from the first line's; below: down from the last's).
    pub offset: f64,
    pub left: f64,
    pub right: f64,
    /// As wide as the column (else as the text).
    pub column: bool,
}

impl Default for ParaRule {
    fn default() -> Self {
        ParaRule { weight: 1.0, color: Rgba::BLACK, offset: 6.0, left: 0.0, right: 0.0, column: true }
    }
}

/// A colour behind a paragraph (InDesign's Paragraph Shading).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shading {
    pub color: Rgba,
    /// Room round the text: top, right, bottom, left.
    pub pad: [f64; 4],
}

impl Default for Shading {
    fn default() -> Self {
        Shading { color: Rgba::hex(0xEDE7FF), pad: [2.0, 4.0, 2.0, 4.0] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TabAlign {
    #[default]
    Left,
    Center,
    Right,
    /// On the decimal point (or comma).
    Decimal,
}

/// A tab stop: where text after a tab goes (from the column's left edge), how it lines up there,
/// and the leader that fills the gap (". " for dotted leaders).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TabStop {
    pub pos: f64,
    pub align: TabAlign,
    #[serde(default)]
    pub leader: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NumStyle {
    #[default]
    Arabic,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
}

/// How a list's marks look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListStyle {
    pub bullet: String,
    pub numbers: NumStyle,
    /// After the number (".", ")", "—").
    pub sep: String,
    pub start: u32,
    /// Room the mark takes (0: as the type size calls for).
    pub indent: f64,
    /// The numbers of the levels above go first (1.2, 1.2.1...).
    pub chain: bool,
}

impl Default for ListStyle {
    fn default() -> Self {
        ListStyle { bullet: "•".into(), numbers: NumStyle::Arabic, sep: ".".into(), start: 1, indent: 0.0, chain: false }
    }
}

fn default_tab() -> f64 {
    36.0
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
    /// Right indent of the last line.
    #[serde(default)]
    pub last_indent: f64,
    /// Keep options: with the next paragraph's first lines, all lines together, at least this
    /// many lines at the start of a column, where it starts.
    #[serde(default)]
    pub keep_next: u32,
    #[serde(default)]
    pub keep_together: bool,
    #[serde(default)]
    pub keep_start: u32,
    #[serde(default)]
    pub start: ParaStart,
    #[serde(default)]
    pub hyph: Hyphenation,
    #[serde(default)]
    pub justify: Justification,
    #[serde(default)]
    pub composer: Composer,
    #[serde(default)]
    pub rule_above: Option<ParaRule>,
    #[serde(default)]
    pub rule_below: Option<ParaRule>,
    #[serde(default)]
    pub shading: Option<Shading>,
    #[serde(default)]
    pub tabs: Vec<TabStop>,
    /// Tab stops where none is set: every so many points.
    #[serde(default = "default_tab")]
    pub tab_every: f64,
    #[serde(default)]
    pub list_style: ListStyle,
    /// Punctuation hangs outside the column (optical margin alignment).
    #[serde(default)]
    pub hang: bool,
    /// The list level (0: the first): deeper levels indent further and count on their own.
    #[serde(default)]
    pub list_level: u32,
    /// The list's numbering starts again here.
    #[serde(default)]
    pub restart: bool,
    /// Its lines sit on the document's baseline grid.
    #[serde(default)]
    pub grid: GridAlign,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<ParaBorder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nested: Vec<NestedStyle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grep: Vec<GrepStyle>,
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
            last_indent: 0.0,
            keep_next: 0,
            keep_together: false,
            keep_start: 0,
            start: ParaStart::Anywhere,
            hyph: Hyphenation::default(),
            justify: Justification::default(),
            composer: Composer::Paragraph,
            rule_above: None,
            rule_below: None,
            shading: None,
            tabs: vec![],
            tab_every: 36.0,
            list_style: ListStyle::default(),
            hang: false,
            list_level: 0,
            restart: false,
            grid: GridAlign::None,
            border: None,
            nested: vec![],
            grep: vec![],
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
    /// An object anchored in the text as this paragraph (a table): it takes the paragraph's
    /// place in the flow and moves with the text, from frame to frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<u64>,
}

impl Para {
    pub fn new(text: &str, style: &str, cf: CharFmt, pf: ParaFmt) -> Para {
        let n = text.chars().count();
        Para { text: text.to_string(), runs: vec![Run { len: n, fmt: cf }], style: style.into(), fmt: pf, anchor: None }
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
        // An empty paragraph takes the format too (what's typed in it later uses it).
        if self.len() == 0 {
            for r in &mut self.runs {
                f(&mut r.fmt);
            }
            return;
        }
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
        let mut p = Para { text: tail_text, runs: tail, style: self.style.clone(), fmt: self.fmt.clone(), anchor: None };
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Story {
    pub id: u64,
    pub paras: Vec<Para>,
    /// The text frames it flows through, in order (threading).
    pub frames: Vec<u64>,
    /// Its footnotes and endnotes. Each is marked in the text by a character of its own
    /// (`note_char`), which shows the note's number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
}

/// A footnote (at the foot of the column its mark is in) or an endnote (after the story).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Note {
    pub id: u32,
    #[serde(default)]
    pub end: bool,
    pub paras: Vec<Para>,
}

/// Notes' marks are characters of Unicode's private use plane 15: U+F0000 plus the note's id.
pub const NOTE_BASE: u32 = 0xF0000;

pub fn note_char(id: u32) -> char {
    char::from_u32(NOTE_BASE + id.min(0xFFFD)).unwrap_or('\u{F0000}')
}

pub fn note_of(c: char) -> Option<u32> {
    let v = c as u32;
    (NOTE_BASE..NOTE_BASE + 0xFFFE).contains(&v).then(|| v - NOTE_BASE)
}

/// Text variables (InDesign's, Affinity's fields): characters of the private use area the text
/// shows as what they stand for.
pub const FIELD_PAGE: char = '\u{E010}';
pub const FIELD_PAGES: char = '\u{E011}';
pub const FIELD_DATE: char = '\u{E012}';
pub const FIELD_TITLE: char = '\u{E013}';

impl Story {
    pub fn new(id: u64, paras: Vec<Para>, frames: Vec<u64>) -> Story {
        Story { id, paras, frames, notes: vec![] }
    }
    /// A note's id for a new mark.
    pub fn next_note_id(&self) -> u32 {
        self.notes.iter().map(|n| n.id + 1).max().unwrap_or(1)
    }
    pub fn note(&self, id: u32) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }
    /// The notes whose marks are in the text, in the order of their marks (footnotes and
    /// endnotes each numbered on their own).
    pub fn note_order(&self) -> Vec<u32> {
        let mut v = vec![];
        for p in &self.paras {
            for c in p.text.chars() {
                if let Some(id) = note_of(c) {
                    if !v.contains(&id) && self.note(id).is_some() {
                        v.push(id);
                    }
                }
            }
        }
        v
    }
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
    /// InDesign's Text Frame Options beyond columns, gutter and inset.
    #[serde(default)]
    pub opts: FrameOpts,
}

/// Where a frame's first line sits (InDesign's First Baseline Offset).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum FirstBaseline {
    /// The tallest letter's top touches the frame's inset.
    #[default]
    Ascent,
    CapHeight,
    XHeight,
    /// One line of leading down.
    Leading,
    /// This many points down.
    Fixed(f64),
}

/// A text frame's own settings (InDesign's Text Frame Options, Affinity's Text Frame panel).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FrameOpts {
    /// Insets per side (top, right, bottom, left); none: `inset` all round.
    pub insets: Option<[f64; 4]>,
    pub first_baseline: FirstBaseline,
    /// The frame's height follows its text (Auto-Size).
    pub autosize: bool,
    /// A line between columns: weight and colour.
    pub col_rule: Option<(f64, Rgba)>,
    /// The columns end at the same depth (in the story's last frame).
    pub balance: bool,
    /// Artistic text set along a path instead of in lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<TextPath>,
    /// Form's automatic text frame: its story adds Lienzos (each with one of these frames) while
    /// its text overflows, and drops the empty ones it added at its end.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

/// Text along a path (Illustrator's Type on a Path, Affinity's path text, CorelDRAW's Fit Text
/// To Path): the letters follow the path from its start bracket to its end bracket.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextPath {
    /// The path, in the text's own coordinates.
    pub path: VPath,
    /// Where the text may start and end along it (0..1 of its length).
    pub start: f64,
    pub end: f64,
    /// The letters run the other way, on the other side of the path.
    pub flip: bool,
    /// Which part of the letters sits on the path.
    pub align: PathAlign,
    /// How far from the path the letters sit (points, away from it on their side).
    pub offset: f64,
    /// How each letter follows the path.
    pub effect: PathEffect,
    /// Extra room between letters along tight curves (points).
    pub spacing: f64,
    /// The text read as in a mirror along the path (CorelDRAW's Mirror Text Horizontally).
    pub mirror_h: bool,
    /// The letters upside down across the path (CorelDRAW's Mirror Text Vertically).
    pub mirror_v: bool,
}

impl Default for TextPath {
    fn default() -> Self {
        TextPath { path: VPath::default(), start: 0.0, end: 1.0, flip: false, align: PathAlign::Baseline, offset: 0.0, effect: PathEffect::Rainbow, spacing: 0.0, mirror_h: false, mirror_v: false }
    }
}

/// The part of the letters that sits on a path (Illustrator's Align to Path).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PathAlign {
    #[default]
    Baseline,
    Ascender,
    Descender,
    Center,
}

impl PathAlign {
}

/// How each letter follows a path (Illustrator's path type effects, CorelDRAW's text orientation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PathEffect {
    /// Each letter turns with the path.
    #[default]
    Rainbow,
    /// Letters stay upright and lean with the path.
    Skew,
    /// Their tops and feet stay level; their sides follow the path.
    Ribbon,
    /// Upright letters stepping along the path.
    Stair,
    /// Each letter points away from the path's centre.
    Gravity,
}

impl PathEffect {
    pub const ALL: [PathEffect; 5] = [PathEffect::Rainbow, PathEffect::Skew, PathEffect::Ribbon, PathEffect::Stair, PathEffect::Gravity];
    pub fn name(self) -> &'static str {
        match self {
            PathEffect::Rainbow => "Arcoíris",
            PathEffect::Skew => "Sesgo",
            PathEffect::Ribbon => "Cinta 3D",
            PathEffect::Stair => "Escalera",
            PathEffect::Gravity => "Gravedad",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            PathEffect::Rainbow => "Cada letra gira con el trazado",
            PathEffect::Skew => "Las letras siguen de pie y se inclinan con el trazado",
            PathEffect::Ribbon => "Sus partes de arriba y de abajo quedan horizontales; sus lados siguen el trazado",
            PathEffect::Stair => "Letras de pie que suben y bajan con el trazado, como peldaños",
            PathEffect::Gravity => "Cada letra apunta lejos del centro del trazado",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParaStyle {
    pub name: String,
    pub based_on: Option<String>,
    pub next: Option<String>,
    pub char: CharFmt,
    pub para: ParaFmt,
}

/// A character style: only the attributes it sets (the rest stays as the text has it), and the
/// style it's based on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CharStyle {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    pub family: Option<String>,
    pub style: Option<String>,
    pub size: Option<f64>,
    pub color: Option<Rgba>,
    pub tracking: Option<f64>,
    pub underline: Option<bool>,
    pub caps: Option<Caps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kerning: Option<Kerning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hscale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vscale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skew: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nobreak: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ot: Option<OtFeatures>,
    /// Some(None) takes a highlight away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Option<Rgba>>,
}

impl CharStyle {
    /// A style that sets everything a format has.
    pub fn from_fmt(name: &str, f: &CharFmt) -> CharStyle {
        CharStyle {
            name: name.to_string(),
            based_on: None,
            family: Some(f.family.clone()),
            style: Some(f.style.clone()),
            size: Some(f.size),
            color: Some(f.color),
            tracking: Some(f.tracking),
            underline: Some(f.underline),
            caps: Some(f.caps),
            strike: Some(f.strike),
            position: Some(f.position),
            baseline: Some(f.baseline),
            kerning: Some(f.kerning),
            hscale: Some(f.hscale),
            vscale: Some(f.vscale),
            skew: Some(f.skew),
            lang: Some(f.lang.clone()),
            nobreak: Some(f.nobreak),
            ot: Some(f.ot.clone()),
            highlight: Some(f.highlight),
        }
    }
    /// What it sets with what its parents set (its own values first).
    pub fn resolved(&self, all: &[CharStyle]) -> CharStyle {
        let mut out = self.clone();
        let mut seen = vec![self.name.clone()];
        let mut parent = self.based_on.clone();
        while let Some(pn) = parent {
            if seen.contains(&pn) {
                break;
            }
            seen.push(pn.clone());
            let Some(p) = all.iter().find(|c| c.name == pn) else { break };
            macro_rules! fill {
                ($($x:ident),*) => {
                    $( if out.$x.is_none() { out.$x = p.$x.clone(); } )*
                };
            }
            fill!(family, style, size, color, tracking, underline, caps, strike, position, baseline, kerning, hscale, vscale, skew, lang, nobreak, ot, highlight);
            parent = p.based_on.clone();
        }
        out
    }
    /// How many attributes it sets.
    pub fn count(&self) -> usize {
        [self.family.is_some(), self.style.is_some(), self.size.is_some(), self.color.is_some(), self.tracking.is_some(), self.underline.is_some(), self.caps.is_some(), self.strike.is_some(), self.position.is_some(), self.baseline.is_some(), self.kerning.is_some(), self.hscale.is_some(), self.vscale.is_some(), self.skew.is_some(), self.lang.is_some(), self.nobreak.is_some(), self.ot.is_some(), self.highlight.is_some()].iter().filter(|b| **b).count()
    }
    pub fn apply(&self, f: &mut CharFmt) {
        if let Some(v) = self.strike {
            f.strike = v;
        }
        if let Some(v) = self.position {
            f.position = v;
        }
        if let Some(v) = self.baseline {
            f.baseline = v;
        }
        if let Some(v) = self.kerning {
            f.kerning = v;
        }
        if let Some(v) = self.hscale {
            f.hscale = v;
        }
        if let Some(v) = self.vscale {
            f.vscale = v;
        }
        if let Some(v) = self.skew {
            f.skew = v;
        }
        if let Some(v) = &self.lang {
            f.lang = v.clone();
        }
        if let Some(v) = self.nobreak {
            f.nobreak = v;
        }
        if let Some(v) = &self.ot {
            f.ot = v.clone();
        }
        if let Some(v) = self.highlight {
            f.highlight = v;
        }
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

/// Light and shade on an object's edges (Affinity's and Photoshop's Bevel and Emboss).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BevelFx {
    pub on: bool,
    /// How far in from the edge it reaches (points).
    pub size: f64,
    /// Where the light comes from (degrees; 90 from above, 0 from the right).
    pub angle: f64,
    /// How strong the light and the shade are (0..1).
    pub depth: f32,
    pub highlight: Rgba,
    pub shadow: Rgba,
    /// Emboss: the edge also rises out of what is around it, shaded outside too.
    pub emboss: bool,
}

impl Default for BevelFx {
    fn default() -> Self {
        BevelFx { on: false, size: 6.0, angle: 120.0, depth: 0.7, highlight: Rgba::WHITE, shadow: Rgba::BLACK, emboss: false }
    }
}

/// A gradient laid over an object's own colours (Affinity's Gradient Overlay).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientOverlay {
    pub colors: Gradient,
    /// Degrees (0 left to right, 90 bottom to top).
    pub angle: f64,
    pub opacity: f32,
}

fn default_inner_glow() -> ShadowFx {
    ShadowFx { on: false, color: Rgba::WHITE, opacity: 0.75, blur: 8.0, dx: 0.0, dy: 0.0 }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effects {
    pub drop_shadow: ShadowFx,
    pub inner_shadow: ShadowFx,
    pub outer_glow: ShadowFx,
    pub outline: Option<(Rgba, f64)>,
    pub color_overlay: Option<Rgba>,
    pub gaussian_blur: f64,
    /// Light round the inside of the edge.
    #[serde(default = "default_inner_glow")]
    pub inner_glow: ShadowFx,
    #[serde(default)]
    pub bevel: BevelFx,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient_overlay: Option<GradientOverlay>,
    /// A blur in one direction: (distance in points, degrees).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_blur: Option<(f64, f64)>,
    /// Film grain over the object (0..1).
    #[serde(default)]
    pub grain: f32,
    /// The effects in the order they were turned on, the last first (how the palettes list
    /// them): 0 drop shadow, 1 inner shadow, 2 outer glow, 3 outline, 4 colour overlay, 5 blur,
    /// 6 inner glow, 7 bevel and emboss, 8 gradient overlay, 9 motion blur, 13 grain,
    /// 10 transparency, 11 extrusion, 12 envelope or perspective.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<u8>,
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
            inner_glow: default_inner_glow(),
            bevel: BevelFx::default(),
            gradient_overlay: None,
            motion_blur: None,
            grain: 0.0,
            order: vec![],
        }
    }
}

impl Effects {
    /// Whether effect `k` (see `order`) is on, for an object with these vector effects.
    pub fn is_on(&self, k: u8, n_opacity: f32, vfx: &VectorFx) -> bool {
        match k {
            0 => self.drop_shadow.on,
            1 => self.inner_shadow.on,
            2 => self.outer_glow.on,
            3 => self.outline.is_some(),
            4 => self.color_overlay.is_some(),
            5 => self.gaussian_blur > 0.0,
            6 => self.inner_glow.on,
            7 => self.bevel.on,
            8 => self.gradient_overlay.is_some(),
            9 => self.motion_blur.is_some(),
            13 => self.grain > 0.0,
            10 => n_opacity < 1.0 || vfx.fade.is_some(),
            11 => vfx.extrude.is_some(),
            12 => vfx.warps(),
            _ => false,
        }
    }

    /// Puts the effects turned on since `before` first in `order` and takes out those turned off.
    pub fn note_changes(&mut self, before: (&Effects, f32, &VectorFx), now: (f32, &VectorFx)) {
        for k in [0u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 13, 10, 11, 12] {
            let (was, is) = (before.0.is_on(k, before.1, before.2), self.is_on(k, now.0, now.1));
            if is && !was {
                self.order.retain(|x| *x != k);
                self.order.insert(0, k);
            } else if was && !is {
                self.order.retain(|x| *x != k);
            }
        }
    }

    /// `keys` in the order the palettes show them: those on, the last turned on first, then the
    /// others as they come.
    pub fn listed(&self, keys: &[u8], n_opacity: f32, vfx: &VectorFx) -> Vec<u8> {
        let mut out: Vec<u8> = self.order.iter().copied().filter(|k| keys.contains(k) && self.is_on(*k, n_opacity, vfx)).collect();
        for k in keys {
            if !out.contains(k) {
                out.push(*k);
            }
        }
        out
    }
}

impl Effects {
    pub fn any(&self) -> bool {
        self.drop_shadow.on || self.inner_shadow.on || self.outer_glow.on || self.outline.is_some() || self.color_overlay.is_some() || self.gaussian_blur > 0.0 || self.inner_glow.on || self.bevel.on || self.gradient_overlay.is_some() || self.motion_blur.is_some() || self.grain > 0.0
    }
}

// ---------------------------------------------------------------------------------------------
// Layers

impl Default for Blend {
    fn default() -> Self {
        Blend::Normal
    }
}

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
            Blend::Screen => "Pantalla",
            Blend::Overlay => "Cubrir",
            Blend::Darken => "Oscurecer",
            Blend::Lighten => "Aclarar",
            Blend::ColorDodge => "Sobreexponer (Dodge)",
            Blend::ColorBurn => "Quemar (Burn)",
            Blend::HardLight => "Luz dura",
            Blend::SoftLight => "Luz suave",
            Blend::Difference => "Diferencia",
            Blend::Exclusion => "Exclusión",
            Blend::Hue => "Matiz",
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
    /// The blend mode of its fill alone and of its stroke alone, over what's under the object.
    #[serde(default)]
    pub fill_blend: Blend,
    #[serde(default)]
    pub stroke_blend: Blend,
    /// How opaque its own fill and its own stroke are (0..1), each on its own.
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    pub fill_opacity: f32,
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    pub stroke_opacity: f32,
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
    /// More fills and strokes over the object's own (Affinity's Appearance), drawn in order: the
    /// last one added is on top and comes first in the palette's list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appearance: Vec<Appearance>,
    /// Each of those fills' and strokes' own opacity and blend mode (by its place in
    /// `appearance`; one missing is plain).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appearance_mix: Vec<Mix>,
    /// The names given to its own fill and stroke and to each added one (by its place in
    /// `appearance`); none: «Relleno n» / «Trazado n» by its place in the stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appearance_names: Vec<Option<String>>,
    /// How blurred its own stroke is (points).
    #[serde(default, skip_serializing_if = "no_blur")]
    pub stroke_blur: f32,
    /// A symbol's instance: which symbol and how it is placed (its contents are the symbol's,
    /// copied here and redone when the symbol changes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<SymbolLink>,
    /// Advanced repeat: the object drawn again in live copies (round a circle, in a grid,
    /// mirrored or in a line) that follow it as it changes; «Expandir» makes them objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Stitch: how it's embroidered (None: it isn't).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stitch: Option<Box<crate::stitch::StitchSpec>>,
    /// A graph of functions (Math): this group's shapes are made from it, again whenever it changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot: Option<Box<crate::plot::Plot>>,
    /// Mezclar: this group is a live blend between two of its members (its other members are the
    /// steps, made again whenever the ends or the settings change).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend_spec: Option<Box<crate::blends::BlendSpec>>,
}

/// How an advanced repeat lays out its copies (Illustrator's Repeat, Affinity's power duplicate,
/// Inkscape's tiled clones).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatKind {
    /// Round a centre, like the petals of a flower.
    #[default]
    Radial,
    /// In columns and rows.
    Grid,
    /// The object and its reflection across an axis.
    Mirror,
    /// In a line, each copy a step on (moved, turned, scaled and faded a little more).
    Linear,
}

/// An object's advanced repeat. Every setting is kept when the kind changes, so going back to a
/// kind finds it as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repeat {
    pub kind: RepeatKind,
    /// Radial and linear: how many copies (the object included).
    pub count: u32,
    /// Radial: the ring's centre from the object's centre (pt), so the radius is its length; the
    /// angle the copies spread over (360: the whole ring); the copies turned as they go round.
    pub center: [f64; 2],
    pub sweep: f64,
    pub rotate: bool,
    /// Grid: columns and rows; the gaps between the copies (pt); every other row shifted by this
    /// share of a copy (brick); every other column or row mirrored.
    pub cols: u32,
    pub rows: u32,
    pub gap: [f64; 2],
    pub shift: f64,
    pub flip_cols: bool,
    pub flip_rows: bool,
    /// Mirror: the axis' angle (90: upright) and where it crosses, from the object's right edge
    /// (pt; a gap between the object and its reflection).
    pub axis_angle: f64,
    pub axis_offset: f64,
    /// Mirror: both axes at once (upright and level: four copies), the level one this far under
    /// the object.
    #[serde(default)]
    pub both: bool,
    #[serde(default)]
    pub offset2: f64,
    /// Linear: each copy's step (pt), turn (degrees) and scale (%), and how much opacity the last
    /// copy has lost (0..1).
    pub step: [f64; 2],
    pub turn: f64,
    pub scale: f64,
    pub fade: f64,
}

impl Default for Repeat {
    fn default() -> Self {
        Repeat {
            kind: RepeatKind::Radial,
            count: 8,
            center: [0.0, 120.0],
            sweep: 360.0,
            rotate: true,
            cols: 3,
            rows: 3,
            gap: [12.0, 12.0],
            shift: 0.0,
            flip_cols: false,
            flip_rows: false,
            axis_angle: 90.0,
            axis_offset: 0.0,
            both: false,
            offset2: 0.0,
            step: [40.0, 0.0],
            turn: 0.0,
            scale: 100.0,
            fade: 0.0,
        }
    }
}

impl Repeat {
    /// A repeat of `kind` sized for an object whose box is `b` (page points).
    pub fn new(kind: RepeatKind, b: Rect) -> Repeat {
        let (w, h) = (b.width().max(1.0), b.height().max(1.0));
        Repeat { kind, center: [0.0, (w.max(h) * 1.4).max(40.0)], gap: [(w * 0.15).round().max(4.0), (h * 0.15).round().max(4.0)], axis_offset: (w * 0.1).round(), step: [(w * 1.2).round().max(8.0), 0.0], ..Repeat::default() }
    }
    /// The ring's radius (radial).
    pub fn radius(&self) -> f64 {
        self.center[0].hypot(self.center[1])
    }
    /// Every copy, the object first (identity): where it goes on the page (a map of page points
    /// applied over the object's own) and its opacity, for an object whose box is `b`.
    pub fn instances(&self, b: Rect) -> Vec<(Affine, f32)> {
        let c0 = b.center();
        let mut out = vec![];
        match self.kind {
            RepeatKind::Radial => {
                let n = self.count.clamp(1, 360) as usize;
                let c = c0 + kurbo::Vec2::new(self.center[0], self.center[1]);
                let full = self.sweep.abs() >= 359.99;
                let div = if full { n } else { (n - 1).max(1) } as f64;
                let k = (self.scale / 100.0).clamp(0.05, 4.0);
                for i in 0..n {
                    let th = (self.sweep * i as f64 / div).to_radians();
                    let t = if self.rotate {
                        Affine::translate(c.to_vec2()) * Affine::rotate(th) * Affine::translate(-c.to_vec2())
                    } else {
                        let v = c0 - c;
                        let r = Affine::rotate(th) * v.to_point();
                        Affine::translate(r.to_vec2() - v)
                    };
                    // Each copy scaled from the one before, round its own middle.
                    let s = Affine::translate(c0.to_vec2()) * Affine::scale(k.powi(i as i32)) * Affine::translate(-c0.to_vec2());
                    out.push((t * s, 1.0));
                }
            }
            RepeatKind::Grid => {
                let (cols, rows) = (self.cols.clamp(1, 100) as usize, self.rows.clamp(1, 100) as usize);
                let (cw, ch) = (b.width() + self.gap[0], b.height() + self.gap[1]);
                let flip = |sx: f64, sy: f64| Affine::translate(c0.to_vec2()) * Affine::scale_non_uniform(sx, sy) * Affine::translate(-c0.to_vec2());
                let k = (self.scale / 100.0).clamp(0.05, 4.0);
                for r in 0..rows {
                    for c in 0..cols {
                        let dx = c as f64 * cw + if r % 2 == 1 { self.shift * cw } else { 0.0 };
                        let dy = r as f64 * ch;
                        let sx = if self.flip_cols && c % 2 == 1 { -1.0 } else { 1.0 };
                        let sy = if self.flip_rows && r % 2 == 1 { -1.0 } else { 1.0 };
                        // Smaller (or larger) as they go along and down, each in its own cell.
                        let g = k.powi((r + c) as i32);
                        out.push((Affine::translate((dx, dy)) * flip(sx * g, sy * g), 1.0));
                    }
                }
            }
            RepeatKind::Mirror => {
                out.push((Affine::IDENTITY, 1.0));
                // The reflection, scaled round its own middle; both axes: across each and across
                // both.
                let k = (self.scale / 100.0).clamp(0.05, 4.0);
                let about = Affine::translate(c0.to_vec2()) * Affine::scale(k) * Affine::translate(-c0.to_vec2());
                if self.both {
                    let mv = mirror_across(b, 90.0, self.axis_offset);
                    let mh = mirror_across(b, 0.0, self.offset2);
                    out.push((mv * about, 1.0));
                    out.push((mh * about, 1.0));
                    out.push((mv * mh * about, 1.0));
                } else {
                    out.push((self.mirror_map(b) * about, 1.0));
                }
            }
            RepeatKind::Linear => {
                let n = self.count.clamp(1, 500) as usize;
                let k = (self.scale / 100.0).clamp(0.05, 4.0);
                for i in 0..n {
                    let f = i as f64;
                    let about = Affine::translate(c0.to_vec2()) * Affine::rotate((self.turn * f).to_radians()) * Affine::scale(k.powf(f)) * Affine::translate(-c0.to_vec2());
                    let op = if n > 1 { 1.0 - self.fade.clamp(0.0, 1.0) * f / (n - 1) as f64 } else { 1.0 };
                    out.push((Affine::translate((self.step[0] * f, self.step[1] * f)) * about, op as f32));
                }
            }
        }
        out
    }
    /// Mirror: the reflection across the axis.
    pub fn mirror_map(&self, b: Rect) -> Affine {
        mirror_across(b, self.axis_angle, self.axis_offset)
    }
}

/// A mirror axis at `angle` (90: upright) beside the box `b`, `offset` away from its edge on the
/// side its normal points to (right of it when upright, under it when level): a point it goes
/// through and its direction.
pub fn axis_of(b: Rect, angle: f64, offset: f64) -> (Point, kurbo::Vec2) {
    let a = angle.to_radians();
    let n = kurbo::Vec2::new(a.sin(), a.cos());
    let half = n.x.abs() * b.width() / 2.0 + n.y.abs() * b.height() / 2.0;
    (b.center() + n * (half + offset), kurbo::Vec2::new(a.cos(), -a.sin()))
}

/// The reflection across that axis.
pub fn mirror_across(b: Rect, angle: f64, offset: f64) -> Affine {
    let (p, d) = axis_of(b, angle, offset);
    let (c, s) = (d.x * d.x - d.y * d.y, 2.0 * d.x * d.y);
    Affine::translate(p.to_vec2()) * Affine::new([c, s, s, -c, 0.0, 0.0]) * Affine::translate(-p.to_vec2())
}

/// One more fill or stroke of a shape or a text (its letters).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Appearance {
    Fill(Paint),
    Stroke(StrokeStyle),
}

impl Appearance {
    pub fn is_fill(&self) -> bool {
        matches!(self, Appearance::Fill(_))
    }
}

/// A fill's or a stroke's own opacity and blend mode over what's under it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mix {
    pub opacity: f32,
    pub blend: Blend,
    /// How blurred it is (points; strokes).
    #[serde(skip_serializing_if = "no_blur")]
    pub blur: f32,
}

fn no_blur(v: &f32) -> bool {
    *v <= 0.0
}

impl Default for Mix {
    fn default() -> Self {
        Mix { opacity: 1.0, blend: Blend::Normal, blur: 0.0 }
    }
}

impl Mix {
    pub fn plain(&self) -> bool {
        self.opacity >= 0.999 && self.blend == Blend::Normal && self.blur <= 0.0
    }
}

fn opaque() -> f32 {
    1.0
}

fn is_opaque(v: &f32) -> bool {
    *v >= 0.999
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
            fill_blend: Blend::Normal,
            stroke_blend: Blend::Normal,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            kind,
            children: vec![],
            effects: Effects::default(),
            mask: None,
            wrap: WrapMode::None,
            wrap_offset: 8.0,
            expanded: true,
            vfx: VectorFx::default(),
            appearance: vec![],
            appearance_mix: vec![],
            fill_name: None,
            stroke_name: None,
            appearance_names: vec![],
            stroke_blur: 0.0,
            symbol: None,
            repeat: None,
            stitch: None,
            plot: None,
            blend_spec: None,
        }
    }
    /// The opacity and blend of one of its added fills and strokes.
    pub fn mix_of(&self, k: usize) -> Mix {
        self.appearance_mix.get(k).copied().unwrap_or_default()
    }
    /// Sets the opacity and blend of one of its added fills and strokes.
    pub fn set_mix(&mut self, k: usize, m: Mix) {
        if self.appearance_mix.len() < self.appearance.len() {
            self.appearance_mix.resize(self.appearance.len(), Mix::default());
        }
        if let Some(x) = self.appearance_mix.get_mut(k) {
            *x = m;
        }
        if self.appearance_mix.iter().all(|m| m.plain()) {
            self.appearance_mix.clear();
        }
    }
    /// Adds a fill or stroke on top of the others (its mix plain).
    pub fn push_look(&mut self, a: Appearance) {
        if !self.appearance_mix.is_empty() {
            self.appearance_mix.resize(self.appearance.len(), Mix::default());
            self.appearance_mix.push(Mix::default());
        }
        if !self.appearance_names.is_empty() {
            self.appearance_names.resize(self.appearance.len(), None);
            self.appearance_names.push(None);
        }
        self.appearance.push(a);
    }
    /// Takes one of its added fills and strokes away (with its mix and name).
    pub fn remove_look(&mut self, k: usize) {
        if k < self.appearance.len() {
            self.appearance.remove(k);
        }
        if k < self.appearance_mix.len() {
            self.appearance_mix.remove(k);
        }
        if k < self.appearance_names.len() {
            self.appearance_names.remove(k);
        }
    }
    /// Swaps two of its added fills and strokes (their places in the stack, with their mixes and
    /// names).
    pub fn swap_looks(&mut self, a: usize, b: usize) {
        if a < self.appearance.len() && b < self.appearance.len() {
            self.appearance.swap(a, b);
            if !self.appearance_mix.is_empty() {
                self.appearance_mix.resize(self.appearance.len(), Mix::default());
                self.appearance_mix.swap(a, b);
            }
            if !self.appearance_names.is_empty() {
                self.appearance_names.resize(self.appearance.len(), None);
                self.appearance_names.swap(a, b);
            }
        }
    }
    /// The name given to one of its added fills and strokes.
    pub fn look_name(&self, k: usize) -> Option<&String> {
        self.appearance_names.get(k).and_then(|n| n.as_ref())
    }
    /// Names one of its added fills and strokes (empty: its place in the stack again).
    pub fn set_look_name(&mut self, k: usize, name: Option<String>) {
        if self.appearance_names.len() < self.appearance.len() {
            self.appearance_names.resize(self.appearance.len(), None);
        }
        if let Some(x) = self.appearance_names.get_mut(k) {
            *x = name.filter(|s| !s.trim().is_empty());
        }
        if self.appearance_names.iter().all(|n| n.is_none()) {
            self.appearance_names.clear();
        }
    }
    /// Its own fill (or stroke) and added one `k` change places in the stack: their paint or
    /// stroke, their opacity, blend and blur, and their names (what's drawn lowest stays the
    /// object's own).
    pub fn swap_own_look(&mut self, k: usize, fill: bool) {
        let Some(a) = self.appearance.get(k).cloned() else { return };
        let mix_k = self.mix_of(k);
        let name_k = self.look_name(k).cloned();
        match (&mut self.kind, a) {
            (Kind::Shape(s), Appearance::Fill(p)) if fill => {
                let own = std::mem::replace(&mut s.fill, p);
                self.appearance[k] = Appearance::Fill(own);
            }
            (Kind::Text(t), Appearance::Fill(p)) if fill => {
                let own = std::mem::replace(&mut t.fill, p);
                self.appearance[k] = Appearance::Fill(own);
            }
            (Kind::Shape(s), Appearance::Stroke(st)) if !fill => {
                let own = std::mem::replace(&mut s.stroke, st);
                self.appearance[k] = Appearance::Stroke(own);
            }
            (Kind::Text(t), Appearance::Stroke(st)) if !fill => {
                let own = std::mem::replace(&mut t.stroke, st);
                self.appearance[k] = Appearance::Stroke(own);
            }
            _ => return,
        }
        if fill {
            let own_mix = Mix { opacity: self.fill_opacity, blend: self.fill_blend, blur: 0.0 };
            self.fill_opacity = mix_k.opacity;
            self.fill_blend = mix_k.blend;
            self.set_mix(k, own_mix);
            let own_name = self.fill_name.take();
            self.fill_name = name_k;
            self.set_look_name(k, own_name);
        } else {
            let own_mix = Mix { opacity: self.stroke_opacity, blend: self.stroke_blend, blur: self.stroke_blur };
            self.stroke_opacity = mix_k.opacity;
            self.stroke_blend = mix_k.blend;
            self.stroke_blur = mix_k.blur;
            self.set_mix(k, own_mix);
            let own_name = self.stroke_name.take();
            self.stroke_name = name_k;
            self.set_look_name(k, own_name);
        }
    }
    /// The box an advanced repeat lays its copies out from: the object's own on the page.
    pub fn repeat_box(&self) -> Option<Rect> {
        self.box_page_bounds().or_else(|| self.page_bounds())
    }
    /// Its copies (the object first) when it has an advanced repeat.
    pub fn repeat_instances(&self) -> Option<Vec<(Affine, f32)>> {
        let r = self.repeat.as_ref()?;
        Some(r.instances(self.repeat_box()?))
    }
    pub fn is_group(&self) -> bool {
        matches!(self.kind, Kind::Group)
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
    /// Its box with its outline: out to the outline's outer edge (a centred 6 pt outline adds
    /// 3 pt all round), mitred corners, caps and arrowheads included (its own units).
    pub fn outline_bounds(&self) -> Option<Rect> {
        let own = match &self.kind {
            Kind::Shape(s) if s.stroke.visible() && !matches!(s.geom, Geom::Table(_)) => Some(crate::strokes::stroke_bounds(&s.geom.to_bez(), &s.stroke)),
            Kind::Text(t) if t.stroke.visible() => Some(crate::strokes::stroke_bounds(&kurbo::Shape::to_path(&Rect::new(0.0, 0.0, t.w, t.h), 0.1), &t.stroke)),
            _ => self.local_bounds(),
        }?;
        // The strokes added in Appearance reach out too (a shape's; a text's go on its letters,
        // inside its frame, and its width is room enough).
        let mut b = own;
        if let Kind::Shape(s) = &self.kind {
            for a in &self.appearance {
                if let Appearance::Stroke(st) = a {
                    if st.visible() && !matches!(s.geom, Geom::Table(_)) {
                        b = b.union(crate::strokes::stroke_bounds(&s.geom.to_bez(), st));
                    }
                }
            }
        } else if let Kind::Text(_) = &self.kind {
            let w = self.appearance.iter().filter_map(|a| if let Appearance::Stroke(st) = a { st.visible().then_some(st.width) } else { None }).fold(0.0, f64::max);
            b = b.inflate(w, w);
        }
        Some(b)
    }
    /// The box of its geometry alone (no outline), on the page.
    pub fn geom_page_bounds(&self) -> Option<Rect> {
        match &self.kind {
            Kind::Group => self.children.iter().filter_map(|c| c.geom_page_bounds()).reduce(|a, b| a.union(b)),
            Kind::Adjust(_) => None,
            _ => {
                let lb = self.local_bounds()?;
                Some(self.xf()?.transform_rect_bbox(self.vfx.warped_box(lb)))
            }
        }
    }
    /// Its own box (the one it was made with, out to its outline's outer edge) in its own units,
    /// and where those units are on the page: the box turns, slants and scales with the object.
    pub fn own_box(&self) -> Option<(Affine, Rect)> {
        if self.is_group() {
            return None;
        }
        let lb = self.outline_bounds()?;
        Some((self.xf()?, self.vfx.warped_box(lb)))
    }
    /// The page box of what the object is (out to its outline, without effects such as an
    /// extrusion), axis-aligned; a group's spans its members'.
    pub fn box_page_bounds(&self) -> Option<Rect> {
        match &self.kind {
            Kind::Group => self.children.iter().filter_map(|c| c.box_page_bounds()).reduce(|a, b| a.union(b)),
            Kind::Adjust(_) => None,
            _ => {
                let (a, r) = self.own_box()?;
                Some(a.transform_rect_bbox(r))
            }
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
                // The outline counts: the box reaches its outer edge.
                let lb = self.outline_bounds()?;
                let xf = self.xf()?;
                // Envelopes and perspective move the outline; an extrusion adds its sides.
                let mut b = xf.transform_rect_bbox(self.vfx.warped_box(lb));
                if let Some(e) = &self.vfx.extrude {
                    let (s, c) = e.angle.to_radians().sin_cos();
                    b = b.union(b + kurbo::Vec2::new(c * e.depth, s * e.depth));
                }
                if let Some(c) = self.vfx.contour.as_ref().filter(|c| c.dir == 0) {
                    let r = c.offset * c.steps as f64 * xf.determinant().abs().sqrt();
                    b = b.inflate(r, r);
                }
                // A blurred stroke spreads past its edge.
                let blur = self.appearance_mix.iter().map(|m| m.blur).fold(self.stroke_blur, f32::max);
                if blur > 0.0 {
                    let r = blur as f64 * 3.0 * xf.determinant().abs().sqrt();
                    b = b.inflate(r, r);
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
        if let Some(l) = &mut self.symbol {
            l.xf.set(a * l.xf.a());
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
        let old: Vec<u64> = self.children.iter().map(|c| c.id).collect();
        for c in &mut self.children {
            c.reassign_ids(next);
        }
        // A blend knows its ends and steps by their ids: they follow.
        if let Some(s) = self.blend_spec.as_deref_mut() {
            let new: Vec<u64> = self.children.iter().map(|c| c.id).collect();
            let map = |id: u64| old.iter().position(|o| *o == id).and_then(|i| new.get(i).copied()).unwrap_or(id);
            s.from = map(s.from);
            s.to = map(s.to);
            for m in &mut s.made {
                *m = map(*m);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Pages and the document

/// A guide: a line across the Lienzo that never prints. Vertical (x = `pos`) or horizontal
/// (y = `pos`), or inclined: turned `angle` degrees from that about its centre point, which sits
/// `at` along it (its y on a vertical guide, its x on a horizontal one). Documents saved before
/// guides could turn or lock have only `vertical` and `pos`. See src/guides.rs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    pub vertical: bool,
    pub pos: f64,
    /// Degrees it is turned (counter-clockwise as seen) from vertical or horizontal; 0 for a
    /// straight guide, else within ±45.
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub angle: f64,
    /// Where its centre point is along it (page points).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub at: f64,
    /// Locked: it can't be moved or turned (only unlocked from its menu or the guides' editor).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

/// How the guides, the margins, the columns with their gutters and the grid look on screen,
/// set in the page options and kept with the document.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuideLook {
    /// RGBA colours.
    pub guide: [u8; 4],
    pub margin: [u8; 4],
    pub column: [u8; 4],
    pub grid: [u8; 4],
    /// The grid: spacing (points), kind (see GRID_KINDS) and every how many spacings a stronger
    /// line falls (0: none).
    pub grid_size: f64,
    pub grid_kind: u8,
    pub grid_major: u32,
    /// Guides made, moved or deleted on one page do the same on every page.
    pub guides_all: bool,
}

/// The grid's kinds, as the page options name them.
pub const GRID_KINDS: [&str; 3] = ["Líneas", "Puntos", "Cruces"];

impl Default for GuideLook {
    fn default() -> Self {
        GuideLook { guide: [0x00, 0xB4, 0xE6, 255], margin: [0xC0, 0x4B, 0xD6, 255], column: [0x8E, 0x6B, 0xF0, 255], grid: [90, 135, 240, 70], grid_size: 12.0, grid_kind: 0, grid_major: 0, guides_all: false }
    }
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
    /// Where the rulers' zero is on this page (points from its top-left corner); None: the
    /// corner itself. Each page keeps its own.
    #[serde(default)]
    pub origin: Option<(f64, f64)>,
    /// With a master: the page keeps its own size, margins, columns, paper and zero point
    /// instead of taking the master's (InDesign's page override). Off, the master passes all of
    /// its setup to the page and every change to it.
    #[serde(default)]
    pub own_setup: bool,
}

impl Page {
    pub fn new(id: u64, name: &str, w: f64, h: f64) -> Page {
        Page { id, name: name.into(), w, h, layers: vec![], master: None, bg: Some(Rgba::WHITE), margins: [36.0; 4], columns: 1, gutter: 12.0, guides: vec![], origin: None, own_setup: false }
    }
    /// The page's own setup was changed by hand: with a master, it keeps it from now on
    /// (InDesign's override) instead of taking the master's again.
    pub fn keep_own_setup(&mut self) {
        if self.master.is_some() {
            self.own_setup = true;
        }
    }
    /// The rulers' zero on this page.
    pub fn zero(&self) -> Point {
        self.origin.map(|(x, y)| Point::new(x, y)).unwrap_or(Point::ZERO)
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
    /// Ciceros: 12 Didot points (4.5117 mm).
    Cicero,
    /// Feet and inches: shown as 1′ 6″ (the value itself is in inches).
    FtIn,
    M,
    Yd,
    Ft,
}

impl Unit {
    /// In the order the unit lists show them.
    pub const ALL: [Unit; 11] = [Unit::Pt, Unit::Pica, Unit::Cicero, Unit::Px, Unit::In, Unit::Mm, Unit::Cm, Unit::FtIn, Unit::M, Unit::Yd, Unit::Ft];
    pub fn name(self) -> &'static str {
        match self {
            Unit::Pt => "Puntos",
            Unit::Mm => "Milímetros",
            Unit::Cm => "Centímetros",
            Unit::In => "Pulgadas",
            Unit::Px => "Píxeles",
            Unit::Pica => "Picas",
            Unit::Cicero => "Ciceros",
            Unit::FtIn => "Pies y pulgadas",
            Unit::M => "Metros",
            Unit::Yd => "Yardas",
            Unit::Ft => "Pies",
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
            Unit::Cicero => "cc",
            Unit::FtIn => crate::units::FT_IN,
            Unit::M => "m",
            Unit::Yd => "yd",
            Unit::Ft => "ft",
        }
    }
    /// Points per unit (pixels at the document's resolution).
    pub fn pts(self, dpi: f64) -> f64 {
        match self {
            Unit::Pt => 1.0,
            Unit::Mm => 72.0 / 25.4,
            Unit::Cm => 72.0 / 2.54,
            Unit::In | Unit::FtIn => 72.0,
            Unit::Px => 72.0 / dpi.max(1.0),
            Unit::Pica => 12.0,
            Unit::Cicero => crate::units::CICERO_PT,
            Unit::M => 72.0 / 0.0254,
            Unit::Yd => 72.0 * 36.0,
            Unit::Ft => 72.0 * 12.0,
        }
    }
}

/// The units a document measures in: everything else (the Lienzo, positions and sizes), strokes
/// (widths, dashes, offsets) and text (sizes, leading, indents).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocUnits {
    pub stroke: Unit,
    pub text: Unit,
}

impl Default for DocUnits {
    fn default() -> Self {
        DocUnits { stroke: Unit::Pt, text: Unit::Pt }
    }
}

/// A document's colour mode (Affinity's colour formats): what its colours are made of and which
/// profiles it can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorMode {
    Rgb,
    Cmyk,
    Gray,
    /// CIE L*a*b*: colours chosen by lightness and two opponent axes, independent of devices.
    Lab,
    /// RGB of 32 bits per channel with a linear (or HDR) profile: colours may be brighter than
    /// white.
    Hdr,
}

impl ColorMode {
    pub const ALL: [(ColorMode, &'static str); 5] = [(ColorMode::Rgb, "RGB"), (ColorMode::Cmyk, "CMYK"), (ColorMode::Lab, "LAB"), (ColorMode::Gray, "Gris"), (ColorMode::Hdr, "HDR")];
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
    /// The general unit: the Lienzo, positions and sizes of objects.
    pub unit: Unit,
    /// The units of strokes and of text (`unit` is the general one).
    #[serde(default)]
    pub units: DocUnits,
    /// Form's automatic text frame (columns, gutter and inset of the frames it adds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_frame: Option<crate::autoframe::AutoFrame>,
    /// Font: the font this document makes (its Lienzos are its glyphs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<Box<crate::fontmode::FontProject>>,
    /// Deck: the presentation's views of the Lienzo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck: Option<Box<crate::deck::Deck>>,
    pub stories: Vec<Story>,
    pub para_styles: Vec<ParaStyle>,
    pub char_styles: Vec<CharStyle>,
    pub swatches: Vec<Swatch>,
    pub next_id: u64,
    pub start_number: u32,
    /// Guides, margins, columns and grid on screen (page options).
    #[serde(default)]
    pub look: GuideLook,
    /// The document's own dash patterns, width profiles and line brushes.
    #[serde(default)]
    pub library: StrokeLibrary,
    /// The colour profile of the document's colour mode (see icc.rs): an RGB space (sRGB,
    /// Display P3...), a CMYK printing condition (FOGRA39, SWOP...), a grey or Lab profile, a
    /// linear or HDR one; built in or installed on the computer. Colours show through it on
    /// screen, and PDFs carry it as their output intent.
    #[serde(default, alias = "cmyk_profile")]
    pub profile: Option<String>,
    /// Colours as they were defined (CMYK, HSB, L*a*b* values typed), kept exactly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub color_defs: Vec<ColorDef>,
    /// Colour management: the working profiles of each colour mode and the rendering intent
    /// (Affinity's, InDesign's, CorelDRAW's and Illustrator's colour settings).
    #[serde(default)]
    pub color_mgmt: ColorSettings,
    /// Styles: fills, strokes, extra fills and strokes, effects and opacity saved by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<GraphicStyle>,
    /// Symbols: objects kept once and placed as instances that follow them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Symbol>,
    /// Colour schemes made with the colour wheel (harmonies), for Graph's and Chart's colours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schemes: Vec<ColorScheme>,
    /// Table styles of its own (Tabla ▸ Estilo ▸ «Agregar estilo»), after the ready-made ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_styles: Vec<TableLook>,
    /// The baseline grid (InDesign's Grids preferences, Affinity's Baseline Grid Manager).
    #[serde(default)]
    pub baseline_grid: BaselineGrid,
    /// How footnotes and endnotes are numbered and set.
    #[serde(default)]
    pub note_opts: NoteOpts,
    /// Tables of contents made from paragraph styles (to update them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tocs: Vec<TocSpec>,
    /// The kind of PDF it's saved as (Guardar como ▸ Tipo de PDF): PDF/X-4 for print.
    #[serde(default)]
    pub pdf_kind: PdfKind,
    /// Line numbers in the margin of its text (Texto ▸ Revisión ▸ Numeración de renglones).
    #[serde(default)]
    pub line_numbers: LineNumbering,
    /// What each index mark in the text says (Texto ▸ Índices ▸ Entrada de índice).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub index_marks: Vec<IndexMark>,
}

/// Index marks: characters of Unicode's private use plane 16 (U+100000 plus the mark's id),
/// invisible in the text; the document keeps what each one puts in its index.
pub const INDEX_BASE: u32 = 0x100000;

pub fn index_char(id: u32) -> char {
    char::from_u32(INDEX_BASE + id.min(0xFFFD)).unwrap_or('\u{100000}')
}

pub fn index_of(c: char) -> Option<u32> {
    let v = c as u32;
    (INDEX_BASE..INDEX_BASE + 0xFFFE).contains(&v).then(|| v - INDEX_BASE)
}

/// What an index mark puts in an index (LibreOffice's Entrada de índice): its entry (empty: the
/// text marked), up to two keys above it, and the index it goes in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct IndexMark {
    pub id: u32,
    pub entry: String,
    pub key1: String,
    pub key2: String,
    pub kind: IndexKind,
    /// The main entry: its page number in bold.
    pub main: bool,
}

/// The kinds of index a document can have (LibreOffice's Índices y tablas).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IndexKind {
    #[default]
    Contents,
    Alphabetical,
    Illustrations,
    Tables,
    Objects,
    UserDefined,
}

impl IndexKind {
    pub const ALL: [IndexKind; 6] = [IndexKind::Contents, IndexKind::Alphabetical, IndexKind::Illustrations, IndexKind::Tables, IndexKind::Objects, IndexKind::UserDefined];
    pub fn name(self) -> &'static str {
        match self {
            IndexKind::Contents => "Tabla de contenido",
            IndexKind::Alphabetical => "Índice alfabético",
            IndexKind::Illustrations => "Índice de ilustraciones",
            IndexKind::Tables => "Índice de tablas",
            IndexKind::Objects => "Índice de objetos",
            IndexKind::UserDefined => "Índice definido por el usuario",
        }
    }
    /// The title it gets at first.
    pub fn title(self) -> &'static str {
        match self {
            IndexKind::Contents => "Contenido",
            IndexKind::Alphabetical => "Índice alfabético",
            IndexKind::Illustrations => "Índice de ilustraciones",
            IndexKind::Tables => "Índice de tablas",
            IndexKind::Objects => "Índice de objetos",
            IndexKind::UserDefined => "Índice",
        }
    }
    /// The paragraph styles it collects at first (captions for figures, tables and objects).
    pub fn caption_style(self) -> Option<&'static str> {
        match self {
            IndexKind::Illustrations => Some("Ilustración"),
            IndexKind::Tables => Some("Tabla"),
            IndexKind::Objects => Some("Objeto"),
            _ => None,
        }
    }
}

/// Line numbers in the margin (LibreOffice's Numeración de líneas): every so many lines, at a
/// distance from the text, on one side; counted through the document or again on each Lienzo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineNumbering {
    pub on: bool,
    pub every: u32,
    pub start: u32,
    pub distance: f64,
    /// 0 left, 1 right, 2 inside, 3 outside.
    pub side: u8,
    pub restart_page: bool,
    pub size: f64,
    pub color: Rgba,
    /// Empty lines count too.
    pub count_blank: bool,
    /// Their type (empty: the text's).
    pub family: String,
}

impl Default for LineNumbering {
    fn default() -> Self {
        LineNumbering { on: false, every: 5, start: 1, distance: 14.0, side: 0, restart_page: false, size: 8.0, color: Rgba::hex(0x8E8E93), count_blank: true, family: String::new() }
    }
}

/// Horizontal lines every so many points that lines of text can sit on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BaselineGrid {
    /// The first line, from the Lienzo's top edge (or its top margin).
    pub start: f64,
    pub every: f64,
    pub from_margin: bool,
    pub color: Rgba,
    pub show: bool,
}

impl Default for BaselineGrid {
    fn default() -> Self {
        BaselineGrid { start: 36.0, every: 12.0, from_margin: false, color: Rgba::hex(0x8FB8F0), show: false }
    }
}

/// Footnote and endnote options (InDesign's Document Footnote/Endnote Options, Affinity's Notes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteOpts {
    pub numbers: NumStyle,
    pub start: u32,
    /// Footnote numbers start again on every Lienzo.
    pub restart_page: bool,
    /// Before and after the number in the note.
    pub prefix: String,
    pub suffix: String,
    /// The mark in the text is a superscript.
    pub superscript: bool,
    /// The notes' paragraph style; empty: the text's, smaller.
    pub style: String,
    /// The rule above a column's footnotes.
    pub rule: bool,
    pub rule_weight: f64,
    pub rule_width: f64,
    pub rule_color: Rgba,
    /// Room above a column's footnotes and between them.
    pub space_above: f64,
    pub between: f64,
    /// Endnotes: their numbers and the title over them.
    pub end_numbers: NumStyle,
    pub end_title: String,
}

impl Default for NoteOpts {
    fn default() -> Self {
        NoteOpts {
            numbers: NumStyle::Arabic,
            start: 1,
            restart_page: false,
            prefix: String::new(),
            suffix: ". ".into(),
            superscript: true,
            style: String::new(),
            rule: true,
            rule_weight: 0.5,
            rule_width: 72.0,
            rule_color: Rgba::BLACK,
            space_above: 9.0,
            between: 3.0,
            end_numbers: NumStyle::Arabic,
            end_title: "Notas".into(),
        }
    }
}

/// A table of contents: the paragraph styles it collects (each at a level), its title, whether
/// page numbers follow with a leader, and the story it was set into.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TocSpec {
    pub title: String,
    pub styles: Vec<(String, u32)>,
    pub numbers: bool,
    pub leader: String,
    pub story: u64,
    /// What it lists: contents (styles), index marks, or captions.
    pub kind: IndexKind,
    /// Alphabetical: a letter over each group of entries.
    pub letters: bool,
    /// Alphabetical: the same entry once, with all its page numbers.
    pub combine: bool,
}

/// A named set of colours (a harmony from the colour wheel).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorScheme {
    pub name: String,
    pub colors: Vec<Rgba>,
}

/// A colour with the values it was defined with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorDef {
    pub rgba: Rgba,
    pub cmyk: [f32; 4],
    pub hsb: [f32; 3],
    pub lab: [f32; 3],
}

/// How colours are converted between spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RenderIntent {
    #[default]
    RelativeColorimetric,
    AbsoluteColorimetric,
    Perceptual,
    Saturation,
}

impl RenderIntent {
    pub const ALL: [RenderIntent; 4] = [RenderIntent::RelativeColorimetric, RenderIntent::AbsoluteColorimetric, RenderIntent::Perceptual, RenderIntent::Saturation];
    pub fn name(self) -> &'static str {
        match self {
            RenderIntent::RelativeColorimetric => "Colorimétrico relativo",
            RenderIntent::AbsoluteColorimetric => "Colorimétrico absoluto",
            RenderIntent::Perceptual => "Perceptual",
            RenderIntent::Saturation => "Saturación",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            RenderIntent::RelativeColorimetric => "Los colores que caben se mantienen exactos y los demás se llevan al más cercano; el blanco del papel es el blanco. El habitual para imprimir.",
            RenderIntent::AbsoluteColorimetric => "Como el relativo, pero simula también el tono del papel: para pruebas de color.",
            RenderIntent::Perceptual => "Comprime toda la gama para que quepa, conservando las relaciones entre colores: fotografías con colores muy saturados.",
            RenderIntent::Saturation => "Prioriza colores vivos sobre la exactitud: gráficos y presentaciones.",
        }
    }
}

/// The document's colour settings: a working profile for RGB, CMYK and grey colours (whatever
/// the document's own mode is), how colours are converted, and black point compensation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorSettings {
    pub rgb: Option<String>,
    pub cmyk: Option<String>,
    pub gray: Option<String>,
    pub intent: RenderIntent,
    pub black_point: bool,
}

impl Default for ColorSettings {
    fn default() -> Self {
        ColorSettings { rgb: None, cmyk: None, gray: None, intent: RenderIntent::RelativeColorimetric, black_point: true }
    }
}

/// A style saved in the document: what objects look like, applied with a click.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphicStyle {
    pub name: String,
    pub fill: Option<Paint>,
    pub stroke: Option<StrokeStyle>,
    #[serde(default)]
    pub appearance: Vec<Appearance>,
    pub effects: Effects,
    #[serde(default)]
    pub vfx: VectorFx,
    pub opacity: f32,
    pub blend: Blend,
}

/// A symbol: objects kept in the document once (in their own box, from 0, 0), placed as
/// instances that change when it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub id: u64,
    pub name: String,
    pub nodes: Vec<Node>,
    pub w: f64,
    pub h: f64,
}

/// Which symbol an instance shows and where (symbol box → page).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolLink {
    pub id: u64,
    pub xf: Xf,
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
    /// A character style with what its parents set too.
    pub fn char_style(&self, name: &str) -> Option<CharStyle> {
        self.char_styles.iter().find(|s| s.name == name).map(|s| s.resolved(&self.char_styles))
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
    /// Is the page on the left of its spread (facing pages)?
    pub fn is_left_page(&self, i: usize) -> bool {
        self.facing && i % 2 == 1
    }
    /// The page number shown for page `i`.
    pub fn page_number(&self, i: usize) -> u32 {
        self.start_number + i as u32
    }
    /// Every page with a master takes the master's whole setup (size, margins, columns,
    /// gutter and paper colour), unless it keeps its own; its items and guides show on the page
    /// as they are drawn. (The rulers' zero passes when the master is applied, and then each
    /// page can move its own.) True when a page changed.
    pub fn sync_masters(&mut self) -> bool {
        if self.masters.is_empty() {
            return false;
        }
        let mut changed = false;
        for p in self.pages.iter_mut() {
            if p.own_setup {
                continue;
            }
            let Some(m) = p.master.and_then(|m| self.masters.get(m)) else { continue };
            if p.w != m.w || p.h != m.h || p.margins != m.margins || p.columns != m.columns || p.gutter != m.gutter || p.bg != m.bg {
                p.w = m.w;
                p.h = m.h;
                p.margins = m.margins;
                p.columns = m.columns;
                p.gutter = m.gutter;
                p.bg = m.bg;
                changed = true;
            }
        }
        changed
    }
    /// How many pages use master `m`.
    pub fn master_users(&self, m: usize) -> usize {
        self.pages.iter().filter(|p| p.master == Some(m)).count()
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
    let s = |n: &str, h: u32, cmyk: bool| Swatch { name: n.into(), color: Rgba::hex(h), cmyk, spot: false };
    vec![
        Swatch { name: "[Ninguno]".into(), color: Rgba::CLEAR, cmyk: false, spot: false },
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
