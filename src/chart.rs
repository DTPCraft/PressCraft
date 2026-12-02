//! Chart: charts drawn from a table of numbers, as Numbers, Keynote, Excel, LibreOffice Calc and
//! OnlyOffice make them: columns and bars (side by side, stacked or stacked to 100 %), lines
//! (straight, smooth or in steps) and areas, pie and donut, scatter and bubbles, radar, mixed
//! charts with a second value axis, waterfall, funnel, histogram with its Pareto line, box and
//! whisker, stock candles and treemaps. Each has a title, a legend, axes (limits, steps,
//! logarithmic, reversed, gridlines, tick marks, turned labels), data labels, number formats,
//! trend lines and error bars.
//!
//! A chart keeps its data and its look; `build` turns them into plain pieces (filled and
//! stroked paths and lines of text) that the Lienzo, the exports and «Convertir en objetos» all
//! share, so the chart looks the same everywhere.

use crate::model::Rgba;
use crate::text::{FontData, FontDb};
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::hash::Hasher;
use std::sync::Arc;

pub const DEFAULT_FONT: &str = "Helvetica Neue";

// ---------------------------------------------------------------------------------------------
// Kinds and settings

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Area,
    Pie,
    Donut,
    Scatter,
    Bubble,
    Radar,
    Combo,
    Waterfall,
    Funnel,
    Histogram,
    BoxPlot,
    Stock,
    Treemap,
}

impl ChartKind {
    pub const ALL: [ChartKind; 16] = [
        ChartKind::Column,
        ChartKind::Bar,
        ChartKind::Line,
        ChartKind::Area,
        ChartKind::Pie,
        ChartKind::Donut,
        ChartKind::Scatter,
        ChartKind::Bubble,
        ChartKind::Radar,
        ChartKind::Combo,
        ChartKind::Waterfall,
        ChartKind::Funnel,
        ChartKind::Histogram,
        ChartKind::BoxPlot,
        ChartKind::Stock,
        ChartKind::Treemap,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ChartKind::Column => "Gráfico de columnas",
            ChartKind::Bar => "Gráfico de barras",
            ChartKind::Line => "Gráfico de líneas",
            ChartKind::Area => "Gráfico de áreas",
            ChartKind::Pie => "Gráfico circular",
            ChartKind::Donut => "Gráfico de anillo",
            ChartKind::Scatter => "Gráfico de dispersión",
            ChartKind::Bubble => "Gráfico de burbujas",
            ChartKind::Radar => "Gráfico radial",
            ChartKind::Combo => "Gráfico mixto",
            ChartKind::Waterfall => "Gráfico de cascada",
            ChartKind::Funnel => "Gráfico de embudo",
            ChartKind::Histogram => "Histograma",
            ChartKind::BoxPlot => "Gráfico de cajas",
            ChartKind::Stock => "Gráfico de cotizaciones",
            ChartKind::Treemap => "Gráfico de rectángulos",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            ChartKind::Column => "Columnas",
            ChartKind::Bar => "Barras",
            ChartKind::Line => "Líneas",
            ChartKind::Area => "Áreas",
            ChartKind::Pie => "Circular",
            ChartKind::Donut => "Anillo",
            ChartKind::Scatter => "Dispersión",
            ChartKind::Bubble => "Burbujas",
            ChartKind::Radar => "Radial",
            ChartKind::Combo => "Mixto",
            ChartKind::Waterfall => "Cascada",
            ChartKind::Funnel => "Embudo",
            ChartKind::Histogram => "Histograma",
            ChartKind::BoxPlot => "Cajas",
            ChartKind::Stock => "Bolsa",
            ChartKind::Treemap => "Rectángulos",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            ChartKind::Column => "chart-column",
            ChartKind::Bar => "chart-bar",
            ChartKind::Line => "chart-line",
            ChartKind::Area => "chart-area",
            ChartKind::Pie => "chart-pie",
            ChartKind::Donut => "chart-donut",
            ChartKind::Scatter => "chart-scatter",
            ChartKind::Bubble => "chart-bubble",
            ChartKind::Radar => "chart-radar",
            ChartKind::Combo => "chart-combo",
            ChartKind::Waterfall => "chart-waterfall",
            ChartKind::Funnel => "chart-funnel",
            ChartKind::Histogram => "chart-histogram",
            ChartKind::BoxPlot => "chart-box",
            ChartKind::Stock => "chart-stock",
            ChartKind::Treemap => "chart-treemap",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            ChartKind::Column => "Compara valores entre categorías con columnas: una al lado de otra, apiladas o al 100 %.",
            ChartKind::Bar => "Como las columnas, pero tumbadas: mejor con nombres de categoría largos.",
            ChartKind::Line => "La evolución de los valores: líneas rectas, suaves o en escalones, con marcadores.",
            ChartKind::Area => "Líneas con su área rellena; apiladas muestran cómo se forma el total.",
            ChartKind::Pie => "Las partes de un todo (la primera serie), con porcentajes y sectores separados.",
            ChartKind::Donut => "Un circular con hueco en el centro; cada serie es un anillo.",
            ChartKind::Scatter => "Parejas de números: la primera columna da la X y cada serie su Y; con líneas de tendencia.",
            ChartKind::Bubble => "Dispersión con un tercer valor: el tamaño de cada burbuja.",
            ChartKind::Radar => "Varias medidas alrededor de un centro, para comparar perfiles.",
            ChartKind::Combo => "Columnas, líneas y áreas juntas; cada serie elige su forma y su eje.",
            ChartKind::Waterfall => "Cómo se va de un valor a otro con subidas y bajadas; marca los totales.",
            ChartKind::Funnel => "Las etapas de un proceso, de la mayor a la menor, centradas.",
            ChartKind::Histogram => "Cuántos valores caen en cada intervalo, con la línea de Pareto si la quieres.",
            ChartKind::BoxPlot => "La mediana, los cuartiles y los extremos de cada serie, con su media y valores atípicos.",
            ChartKind::Stock => "Velas de apertura, máximo, mínimo y cierre: cuatro series en ese orden (o tres sin la apertura).",
            ChartKind::Treemap => "Rectángulos del tamaño de cada valor, de mayor a menor.",
        }
    }
    /// Drawn on axes (a value axis, and categories or a second value axis across).
    pub fn cartesian(self) -> bool {
        !matches!(self, ChartKind::Pie | ChartKind::Donut | ChartKind::Radar | ChartKind::Funnel | ChartKind::Treemap)
    }
    /// Its series can go side by side, stacked or stacked to 100 %.
    pub fn groups(self) -> bool {
        matches!(self, ChartKind::Column | ChartKind::Bar | ChartKind::Line | ChartKind::Area | ChartKind::Combo)
    }
    /// X and Y are both numbers.
    pub fn xy(self) -> bool {
        matches!(self, ChartKind::Scatter | ChartKind::Bubble)
    }
    /// Has bars (their gaps and rounded ends).
    pub fn bars(self) -> bool {
        matches!(self, ChartKind::Column | ChartKind::Bar | ChartKind::Combo | ChartKind::Waterfall | ChartKind::Histogram | ChartKind::Funnel | ChartKind::Stock)
    }
    /// Has lines (their kind, width and markers).
    pub fn lines(self) -> bool {
        matches!(self, ChartKind::Line | ChartKind::Area | ChartKind::Combo | ChartKind::Scatter | ChartKind::Radar | ChartKind::Histogram)
    }
    pub fn circular(self) -> bool {
        matches!(self, ChartKind::Pie | ChartKind::Donut)
    }
}

macro_rules! named {
    ($t:ident { $($v:ident => $n:expr),+ $(,)? }) => {
        impl $t {
            pub const ALL: &'static [$t] = &[$($t::$v),+];
            pub fn name(self) -> &'static str {
                match self { $($t::$v => $n),+ }
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Grouping {
    #[default]
    Clustered,
    Stacked,
    Percent,
}
named!(Grouping { Clustered => "Agrupadas", Stacked => "Apiladas", Percent => "100 %" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineKind {
    #[default]
    Straight,
    Smooth,
    Stepped,
}
named!(LineKind { Straight => "Rectas", Smooth => "Suaves", Stepped => "Escalones" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Marker {
    None,
    #[default]
    Circle,
    Square,
    Diamond,
    Triangle,
}
named!(Marker { None => "Sin marcadores", Circle => "Círculos", Square => "Cuadrados", Diamond => "Rombos", Triangle => "Triángulos" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LegendPos {
    None,
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}
named!(LegendPos { None => "Sin leyenda", Top => "Arriba", Bottom => "Abajo", Left => "Izquierda", Right => "Derecha" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LabelPos {
    #[default]
    Auto,
    Outside,
    InsideEnd,
    Center,
    InsideBase,
}
named!(LabelPos { Auto => "Automática", Outside => "Fuera", InsideEnd => "Dentro, al final", Center => "En el centro", InsideBase => "Dentro, en la base" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumKind {
    #[default]
    Number,
    Currency,
    Percent,
    Scientific,
}
named!(NumKind { Number => "Número", Currency => "Moneda", Percent => "Porcentaje", Scientific => "Científico" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Units {
    #[default]
    None,
    Thousands,
    Millions,
    Billions,
}
named!(Units { None => "Unidades", Thousands => "Miles", Millions => "Millones", Billions => "Miles de millones" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Ticks {
    #[default]
    None,
    Outside,
    Inside,
    Cross,
}
named!(Ticks { None => "Sin marcas", Outside => "Fuera", Inside => "Dentro", Cross => "Cruzadas" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrendKind {
    #[default]
    None,
    Linear,
    Log,
    Exp,
    Power,
    Poly,
    Moving,
}
named!(TrendKind { None => "Ninguna", Linear => "Lineal", Log => "Logarítmica", Exp => "Exponencial", Power => "Potencial", Poly => "Polinómica", Moving => "Media móvil" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrKind {
    #[default]
    None,
    Fixed,
    Percent,
    StdDev,
    StdErr,
}
named!(ErrKind { None => "Ninguna", Fixed => "Valor fijo", Percent => "Porcentaje", StdDev => "Desviación típica", StdErr => "Error típico" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SeriesAs {
    #[default]
    Auto,
    Column,
    Line,
    Area,
}
named!(SeriesAs { Auto => "Automática", Column => "Columnas", Line => "Línea", Area => "Área" });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Missing {
    #[default]
    Gap,
    Zero,
    Connect,
}
named!(Missing { Gap => "Dejar un hueco", Zero => "Como cero", Connect => "Unir los puntos" });

/// How numbers are written: kind, decimals (None: as many as needed), thousands, decimal point
/// or comma, the currency's symbol, text before and after, and units (miles, millones).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumFmt {
    pub kind: NumKind,
    pub decimals: Option<u32>,
    pub thousands: bool,
    /// A point for decimals (1,234.5) instead of a comma (1.234,5).
    pub point: bool,
    pub symbol: String,
    pub prefix: String,
    pub suffix: String,
    pub units: Units,
}

impl Default for NumFmt {
    fn default() -> Self {
        NumFmt { kind: NumKind::Number, decimals: None, thousands: true, point: false, symbol: "€".into(), prefix: String::new(), suffix: String::new(), units: Units::None }
    }
}

impl NumFmt {
    /// `v` written out; `auto` decimals when it doesn't fix them.
    pub fn format(&self, v: f64, auto: usize) -> String {
        if !v.is_finite() {
            return "–".into();
        }
        let (v, unit) = match self.units {
            Units::None => (v, ""),
            Units::Thousands => (v / 1e3, " mil"),
            Units::Millions => (v / 1e6, " M"),
            Units::Billions => (v / 1e9, " mil M"),
        };
        let dec = self.decimals.map(|d| d as usize).unwrap_or(auto).min(10);
        let body = match self.kind {
            NumKind::Scientific => sci(v, self.decimals.map(|d| d as usize).unwrap_or(2), self.point),
            NumKind::Percent => format!("{}\u{a0}%", plain(v * 100.0, self.decimals.map(|d| d as usize).unwrap_or(auto.saturating_sub(2).min(2)), self.thousands, self.point)),
            _ => plain(v, dec, self.thousands, self.point),
        };
        let body = format!("{body}{unit}");
        let body = if self.kind == NumKind::Currency {
            let sym = if self.symbol.trim().is_empty() { "€" } else { self.symbol.trim() };
            if matches!(sym, "$" | "US$" | "£" | "¥" | "R$") {
                match body.strip_prefix('-') {
                    Some(b) => format!("-{sym}{b}"),
                    None => format!("{sym}{body}"),
                }
            } else {
                format!("{body}\u{a0}{sym}")
            }
        } else {
            body
        };
        format!("{}{}{}", self.prefix, body, self.suffix)
    }
}

/// A number with `dec` decimals, its thousands grouped.
pub fn plain(v: f64, dec: usize, thousands: bool, point: bool) -> String {
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (s.clone(), String::new()),
    };
    let (ts, ds) = if point { (',', '.') } else { ('.', ',') };
    let int = if thousands && int.len() > 3 {
        let mut out = String::new();
        for (k, ch) in int.chars().enumerate() {
            if k > 0 && (int.len() - k) % 3 == 0 {
                out.push(ts);
            }
            out.push(ch);
        }
        out
    } else {
        int
    };
    let neg = v < 0.0 && s.chars().any(|ch| ch.is_ascii_digit() && ch != '0');
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&int);
    if !frac.is_empty() {
        out.push(ds);
        out.push_str(&frac);
    }
    out
}

fn sci(v: f64, dec: usize, point: bool) -> String {
    let s = format!("{:.*e}", dec, v);
    let (m, e) = s.split_once('e').unwrap_or((s.as_str(), "0"));
    let e: i32 = e.parse().unwrap_or(0);
    let m = if point { m.to_string() } else { m.replace('.', ",") };
    format!("{m}E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
}

/// Decimals a value needs (up to two).
pub fn auto_decimals(v: f64) -> usize {
    for d in 0..=2 {
        let m = 10f64.powi(d as i32);
        if ((v * m).round() - v * m).abs() < 1e-6 * m.max(1.0) {
            return d;
        }
    }
    2
}

/// Decimals an axis step needs (up to six).
fn decimals_of(v: f64) -> usize {
    for d in 0..=6 {
        let m = 10f64.powi(d as i32);
        if ((v * m).round() - v * m).abs() < 1e-7 * m {
            return d;
        }
    }
    6
}

/// A number typed or pasted: with a decimal comma or point, thousands separators, a currency
/// sign or a percent sign.
pub fn parse_number(s: &str) -> Option<f64> {
    let t: String = s.trim().chars().filter(|c| !c.is_whitespace() && !matches!(c, '€' | '$' | '£' | '¥' | '%' | '\u{a0}' | '\u{202f}')).collect();
    let t = t.replace('−', "-");
    if t.is_empty() {
        return None;
    }
    let (dots, commas) = (t.matches('.').count(), t.matches(',').count());
    let norm = if commas > 0 && dots > 0 {
        // The last of the two separates the decimals.
        if t.rfind(',') > t.rfind('.') {
            t.replace('.', "").replace(',', ".")
        } else {
            t.replace(',', "")
        }
    } else if commas == 1 {
        t.replace(',', ".")
    } else if commas > 1 {
        t.replace(',', "")
    } else if dots > 1 {
        t.replace('.', "")
    } else if dots == 1 {
        // «1.234» is a thousand and more (Spanish); «0.5» and «3.25» are decimals.
        let (a, b) = t.split_once('.').unwrap_or((t.as_str(), ""));
        let a_digits = a.trim_start_matches('-');
        if b.len() == 3 && !a_digits.is_empty() && a_digits != "0" && b.chars().all(|c| c.is_ascii_digit()) {
            t.replace('.', "")
        } else {
            t.clone()
        }
    } else {
        t.clone()
    };
    norm.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// An axis: whether its labels and line show, its title, limits and step (None: worked out),
/// small divisions, logarithmic or reversed, gridlines, tick marks, its labels' angle (None:
/// turned only when they don't fit) and, for categories, a label every so many.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Axis {
    pub show: bool,
    pub line: bool,
    pub title: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub minor: u32,
    pub log: bool,
    pub reverse: bool,
    pub grid: bool,
    pub minor_grid: bool,
    pub ticks: Ticks,
    pub angle: Option<f64>,
    pub every: u32,
}

impl Axis {
    pub fn values() -> Axis {
        Axis { show: true, line: false, title: String::new(), min: None, max: None, step: None, minor: 0, log: false, reverse: false, grid: true, minor_grid: false, ticks: Ticks::None, angle: None, every: 0 }
    }
    pub fn categories() -> Axis {
        Axis { line: true, grid: false, ticks: Ticks::Outside, ..Axis::values() }
    }
}

impl Default for Axis {
    fn default() -> Self {
        Axis::values()
    }
}

/// One series: its name and values (one a category), bubble sizes, its own colour, its shape
/// in a mixed chart, the axis it is measured on, its trend line and its error bars.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Series {
    pub name: String,
    pub values: Vec<Option<f64>>,
    pub sizes: Vec<Option<f64>>,
    pub color: Option<Rgba>,
    pub shape: SeriesAs,
    pub axis2: bool,
    pub trend: TrendKind,
    /// The polynomial's degree or the moving average's period.
    pub trend_n: u32,
    pub trend_eq: bool,
    pub trend_r2: bool,
    pub errors: ErrKind,
    pub err_value: f64,
    /// A symbol of the document filling its bars or slices (a pictograph): stacked copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<u64>,
    /// Its line's dashes (Draw's styles, in line widths) and arrowheads at its ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f64>,
    #[serde(default)]
    pub arrow_start: crate::model::ArrowHead,
    #[serde(default)]
    pub arrow_end: crate::model::ArrowHead,
}

impl Default for Series {
    fn default() -> Self {
        Series { name: "Serie".into(), values: vec![], sizes: vec![], color: None, shape: SeriesAs::Auto, axis2: false, trend: TrendKind::None, trend_n: 2, trend_eq: false, trend_r2: false, errors: ErrKind::None, err_value: 5.0, symbol: None, dash: vec![], arrow_start: crate::model::ArrowHead::None, arrow_end: crate::model::ArrowHead::None }
    }
}

impl Series {
    pub fn new(name: &str, values: &[f64]) -> Series {
        Series { name: name.into(), values: values.iter().map(|v| Some(*v)).collect(), ..Series::default() }
    }
}

/// A palette of eight colours for the series (or the slices).
pub struct Palette {
    pub name: &'static str,
    pub colors: [u32; 8],
}

pub const PALETTES: [Palette; 10] = [
    Palette { name: "Sistema", colors: [0x007AFF, 0x34C759, 0xFF9500, 0xFF3B30, 0xAF52DE, 0x5AC8FA, 0xFFCC00, 0xFF2D55] },
    Palette { name: "Suave", colors: [0x7FB2F0, 0x8FD9A8, 0xFFC685, 0xF59E9E, 0xC6A4EA, 0x92DDE3, 0xFFDE85, 0xF4AECD] },
    Palette { name: "Océano", colors: [0x0B3C5D, 0x1D6A96, 0x328CC1, 0x5FB3D9, 0x8FD1E8, 0x0E9AA7, 0x3DA5A0, 0x86C5C2] },
    Palette { name: "Atardecer", colors: [0xF94144, 0xF3722C, 0xF8961E, 0xF9C74F, 0x90BE6D, 0x43AA8B, 0x577590, 0x9B5DE5] },
    Palette { name: "Tierra", colors: [0x8C5E3C, 0xC08552, 0xDAB49D, 0x6B705C, 0xA5A58D, 0x7F5539, 0xB7B7A4, 0x9C6644] },
    Palette { name: "Bosque", colors: [0x1B4332, 0x2D6A4F, 0x40916C, 0x52B788, 0x74C69D, 0x95D5B2, 0xB7E4C7, 0x081C15] },
    Palette { name: "Azules", colors: [0x0A2463, 0x1E3888, 0x2E5AAC, 0x3E7CD0, 0x63A0E8, 0x8DBDF2, 0xB7D7F8, 0x05132F] },
    Palette { name: "Vivo", colors: [0x5E2BFF, 0xC04CFD, 0xFC6DAB, 0x00D2FC, 0x00C48C, 0xFFB800, 0xFF5E5B, 0x2B2D42] },
    Palette { name: "Grises", colors: [0x1D1D1F, 0x48484A, 0x636366, 0x8E8E93, 0xAEAEB2, 0xC7C7CC, 0xD1D1D6, 0x3A3A3C] },
    Palette { name: "Noche", colors: [0x64D2FF, 0x30D158, 0xFF9F0A, 0xFF453A, 0xBF5AF2, 0xFFD60A, 0xFF375F, 0x5E5CE6] },
];

// ---------------------------------------------------------------------------------------------
// The chart

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub kind: ChartKind,
    pub w: f64,
    pub h: f64,
    pub categories: Vec<String>,
    pub series: Vec<Series>,
    /// Each category's own colour (pie slices, treemap tiles, bars with «Variar colores»).
    pub point_colors: Vec<Option<Rgba>>,
    /// Pie and donut: the slices pulled out of the circle.
    pub pulled: Vec<bool>,
    /// Waterfall: the categories that are totals (drawn from zero).
    pub totals: Vec<bool>,
    pub title: String,
    pub show_title: bool,
    pub subtitle: String,
    pub legend: LegendPos,
    pub palette: usize,
    pub font: String,
    /// The size of its labels (the title is larger).
    pub size: f64,
    pub ink: Rgba,
    pub grid_color: Rgba,
    pub axis_color: Rgba,
    /// The corners of its background (the object's fill and stroke).
    pub corner: f64,
    pub plot_bg: Option<Rgba>,
    pub grouping: Grouping,
    /// Space between the bars of a group and between groups (% of a bar's width).
    pub bar_gap: f64,
    pub group_gap: f64,
    /// Rounded ends of the bars.
    pub bar_radius: f64,
    /// One colour per category with a single series (Excel's «Variar colores por punto»).
    pub vary: bool,
    pub line: LineKind,
    pub line_w: f64,
    pub marker: Marker,
    pub marker_size: f64,
    /// How opaque areas, radar shapes and bubbles are.
    pub fill_opacity: f64,
    /// Scatter: the points joined by lines.
    pub join: bool,
    pub show_values: bool,
    pub show_percent: bool,
    pub show_category: bool,
    pub show_series: bool,
    pub label_pos: LabelPos,
    pub number: NumFmt,
    /// The category axis (X), the value axis (Y) and the second value axis (right).
    pub x: Axis,
    pub y: Axis,
    pub y2: Axis,
    /// Pie and donut: where the first slice starts (degrees from the top), which way they go,
    /// how far all slices sit from the centre (a share of the radius), the hole, the lines to
    /// labels outside, and the total in the hole.
    pub start_angle: f64,
    pub clockwise: bool,
    pub explode: f64,
    pub hole: f64,
    pub leader: bool,
    pub hole_total: bool,
    /// Histogram: how many bins (0: worked out) or how wide, and the Pareto line.
    pub bins: u32,
    pub bin_width: Option<f64>,
    pub pareto: bool,
    pub radar_fill: bool,
    /// Radar: round rings instead of polygons.
    pub radar_round: bool,
    pub missing: Missing,
    /// Waterfall and stock: rises, falls and totals.
    pub up: Rgba,
    pub down: Rgba,
    pub total: Rgba,
    pub connectors: bool,
    /// Box and whisker: the mean's mark, and values far from the box as points.
    pub mean: bool,
    pub outliers: bool,
    /// Bubbles: how large the largest is.
    pub bubble_scale: f64,
    /// A colour scheme of the document over the palette.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<Rgba>,
    /// Its pieces' own looks (a title larger, a legend moved, the axis numbers hidden...).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<(Part, PartLook)>,
    #[serde(skip)]
    pub built: Option<Arc<Built>>,
}

impl Default for Chart {
    fn default() -> Self {
        Chart {
            kind: ChartKind::Column,
            w: 420.0,
            h: 280.0,
            categories: vec![],
            series: vec![],
            point_colors: vec![],
            pulled: vec![],
            totals: vec![],
            title: String::new(),
            show_title: true,
            subtitle: String::new(),
            legend: LegendPos::Top,
            palette: 0,
            font: DEFAULT_FONT.into(),
            size: 10.0,
            ink: Rgba::hex(0x1D1D1F),
            grid_color: Rgba::hex(0xD9D9DE),
            axis_color: Rgba::hex(0x8E8E93),
            corner: 0.0,
            plot_bg: None,
            grouping: Grouping::Clustered,
            bar_gap: 8.0,
            group_gap: 70.0,
            bar_radius: 0.0,
            vary: false,
            line: LineKind::Straight,
            line_w: 2.0,
            marker: Marker::Circle,
            marker_size: 6.0,
            fill_opacity: 0.8,
            join: false,
            show_values: false,
            show_percent: false,
            show_category: false,
            show_series: false,
            label_pos: LabelPos::Auto,
            number: NumFmt::default(),
            x: Axis::categories(),
            y: Axis::values(),
            y2: Axis { grid: false, ..Axis::values() },
            start_angle: 0.0,
            clockwise: true,
            explode: 0.0,
            hole: 0.55,
            leader: true,
            hole_total: true,
            bins: 0,
            bin_width: None,
            pareto: false,
            radar_fill: true,
            radar_round: false,
            missing: Missing::Gap,
            up: Rgba::hex(0x34C759),
            down: Rgba::hex(0xFF3B30),
            total: Rgba::hex(0x007AFF),
            connectors: true,
            mean: true,
            outliers: true,
            bubble_scale: 1.0,
            colors: vec![],
            looks: vec![],
            built: None,
        }
    }
}

struct HashOut<'a>(&'a mut std::collections::hash_map::DefaultHasher);

impl std::io::Write for HashOut<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.write(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Chart {
    /// A chart of this kind with example data, at 420 × 280 points.
    pub fn new(kind: ChartKind) -> Chart {
        let mut c = Chart::default();
        c.set_example(kind);
        c
    }
    /// How many categories (rows of data) it has.
    pub fn rows(&self) -> usize {
        self.categories.len().max(self.series.iter().map(|s| s.values.len()).max().unwrap_or(0))
    }
    pub fn category(&self, i: usize) -> String {
        self.categories.get(i).cloned().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| (i + 1).to_string())
    }
    /// A value: missing ones count as zero when it says so.
    pub fn value(&self, s: usize, i: usize) -> Option<f64> {
        let v = self.series.get(s).and_then(|x| x.values.get(i).copied().flatten()).filter(|v| v.is_finite());
        if v.is_none() && self.missing == Missing::Zero && s < self.series.len() && i < self.rows() {
            Some(0.0)
        } else {
            v
        }
    }
    pub fn palette_colors(&self) -> [Rgba; 8] {
        if !self.colors.is_empty() {
            let n = self.colors.len();
            return std::array::from_fn(|i| self.colors[i % n]);
        }
        PALETTES[self.palette % PALETTES.len()].colors.map(Rgba::hex)
    }
    pub fn series_color(&self, s: usize) -> Rgba {
        self.series.get(s).and_then(|x| x.color).unwrap_or(self.palette_colors()[s % 8])
    }
    pub fn point_color(&self, i: usize) -> Rgba {
        self.point_colors.get(i).copied().flatten().unwrap_or(self.palette_colors()[i % 8])
    }
    /// Changes its kind; what the new kind needs on (markers, percentages, values) comes on.
    pub fn set_kind(&mut self, k: ChartKind) {
        self.kind = k;
        if k.xy() && self.marker == Marker::None {
            self.marker = Marker::Circle;
        }
        if k.circular() && !(self.show_values || self.show_percent || self.show_category || self.show_series) {
            self.show_percent = true;
        }
        if matches!(k, ChartKind::Funnel | ChartKind::Waterfall | ChartKind::Treemap) && !(self.show_values || self.show_percent) {
            self.show_values = true;
        }
    }
    /// Its data replaced by the example for its kind (or the one given).
    pub fn set_example(&mut self, kind: ChartKind) {
        let s = |n: &str, v: &[f64]| Series::new(n, v);
        let cats = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        self.point_colors.clear();
        self.pulled.clear();
        self.totals.clear();
        match kind {
            ChartKind::Pie | ChartKind::Donut => {
                self.title = "Visitas por canal".into();
                self.categories = cats(&["Búsqueda", "Directo", "Redes", "Correo", "Otros"]);
                self.series = vec![s("2025", &[42.0, 26.0, 18.0, 9.0, 5.0])];
                if kind == ChartKind::Donut {
                    self.series.push(s("2024", &[38.0, 30.0, 14.0, 12.0, 6.0]));
                }
            }
            ChartKind::Scatter => {
                self.title = "Altura y peso".into();
                self.categories = cats(&["150", "155", "158", "162", "165", "168", "171", "174", "178", "182", "186", "190"]);
                self.series = vec![s("Grupo A", &[52.0, 55.0, 54.0, 60.0, 61.0, 66.0, 64.0, 70.0, 73.0, 75.0, 80.0, 84.0]), s("Grupo B", &[48.0, 50.0, 53.0, 54.0, 58.0, 59.0, 62.0, 63.0, 68.0, 69.0, 72.0, 75.0])];
                self.series[0].trend = TrendKind::Linear;
            }
            ChartKind::Bubble => {
                self.title = "Mercados".into();
                self.categories = cats(&["12", "18", "25", "31", "40", "46", "55"]);
                let mut a = s("Productos", &[30.0, 52.0, 41.0, 66.0, 58.0, 79.0, 70.0]);
                a.sizes = [12.0, 30.0, 8.0, 45.0, 20.0, 60.0, 25.0].iter().map(|v| Some(*v)).collect();
                let mut b = s("Servicios", &[20.0, 28.0, 46.0, 35.0, 72.0, 50.0, 88.0]);
                b.sizes = [6.0, 18.0, 26.0, 10.0, 40.0, 15.0, 34.0].iter().map(|v| Some(*v)).collect();
                self.series = vec![a, b];
            }
            ChartKind::Radar => {
                self.title = "Comparativa".into();
                self.categories = cats(&["Precio", "Diseño", "Batería", "Cámara", "Pantalla", "Sonido"]);
                self.series = vec![s("Modelo A", &[8.0, 9.0, 6.0, 7.0, 9.0, 5.0]), s("Modelo B", &[6.0, 7.0, 9.0, 8.0, 6.0, 8.0])];
            }
            ChartKind::Waterfall => {
                self.title = "Resultado del año".into();
                self.categories = cats(&["Inicio", "Ventas", "Servicios", "Personal", "Gastos", "Impuestos", "Resultado"]);
                self.series = vec![Series { values: vec![Some(120.0), Some(85.0), Some(40.0), Some(-70.0), Some(-35.0), Some(-28.0), None], ..s("Importe", &[]) }];
                self.totals = vec![true, false, false, false, false, false, true];
            }
            ChartKind::Funnel => {
                self.title = "Embudo de ventas".into();
                self.categories = cats(&["Visitas", "Interesados", "Pruebas", "Compras", "Clientes fieles"]);
                self.series = vec![s("Personas", &[1200.0, 760.0, 430.0, 210.0, 95.0])];
            }
            ChartKind::Histogram => {
                self.title = "Tiempos de entrega".into();
                let v: Vec<f64> = (0..60).map(|i| {
                    // A bell of values round 30 without randomness: the same every time.
                    let t = (i as f64 * 0.6180339887).fract();
                    let u = ((i * 7 + 3) % 60) as f64 / 60.0;
                    (30.0 + 9.0 * (t - 0.5) * 2.4 + 7.0 * (u - 0.5) * 2.0).round()
                }).collect();
                self.categories = vec![];
                self.series = vec![s("Minutos", &v)];
            }
            ChartKind::BoxPlot => {
                self.title = "Notas por grupo".into();
                self.categories = (1..=12).map(|i| i.to_string()).collect();
                self.series = vec![
                    s("Grupo A", &[6.1, 7.2, 5.8, 6.9, 7.5, 8.1, 6.4, 5.2, 7.8, 6.6, 9.6, 6.0]),
                    s("Grupo B", &[5.0, 5.6, 6.2, 4.8, 5.9, 6.5, 7.0, 5.3, 6.1, 4.2, 5.7, 6.8]),
                    s("Grupo C", &[7.9, 8.4, 7.1, 8.8, 9.2, 7.6, 8.0, 8.6, 9.0, 7.3, 8.2, 6.0]),
                ];
            }
            ChartKind::Stock => {
                self.title = "Cotización semanal".into();
                self.categories = cats(&["L 3", "M 4", "X 5", "J 6", "V 7", "L 10", "M 11", "X 12", "J 13", "V 14"]);
                self.series = vec![
                    s("Apertura", &[24.1, 24.8, 25.6, 25.0, 24.2, 24.9, 26.0, 26.8, 26.1, 27.0]),
                    s("Máximo", &[25.2, 26.0, 26.1, 25.4, 25.3, 26.3, 27.2, 27.5, 27.4, 28.1]),
                    s("Mínimo", &[23.8, 24.5, 24.7, 23.9, 23.9, 24.6, 25.7, 25.9, 25.8, 26.6]),
                    s("Cierre", &[24.9, 25.7, 25.1, 24.3, 25.0, 25.9, 26.9, 26.2, 27.1, 27.8]),
                ];
            }
            ChartKind::Treemap => {
                self.title = "Ventas por sección".into();
                self.categories = cats(&["Ropa", "Hogar", "Deportes", "Libros", "Juguetes", "Música", "Jardín", "Otros"]);
                self.series = vec![s("Ventas", &[320.0, 210.0, 180.0, 120.0, 95.0, 60.0, 45.0, 30.0])];
            }
            ChartKind::Combo => {
                self.title = "Ventas y margen".into();
                self.categories = cats(&["Ene", "Feb", "Mar", "Abr", "May", "Jun"]);
                let mut m = s("Margen (%)", &[18.0, 21.0, 19.5, 24.0, 26.0, 25.0]);
                m.shape = SeriesAs::Line;
                m.axis2 = true;
                self.series = vec![s("Ventas", &[120.0, 135.0, 128.0, 160.0, 172.0, 168.0]), s("Gastos", &[80.0, 92.0, 88.0, 101.0, 108.0, 104.0]), m];
            }
            _ => {
                self.title = "Ventas por trimestre".into();
                self.categories = cats(&["T1", "T2", "T3", "T4"]);
                self.series = vec![s("2024", &[42.0, 58.0, 51.0, 67.0]), s("2025", &[48.0, 61.0, 63.0, 74.0]), s("2026", &[55.0, 66.0, 70.0, 82.0])];
                if kind == ChartKind::Line || kind == ChartKind::Area {
                    self.categories = cats(&["Ene", "Feb", "Mar", "Abr", "May", "Jun", "Jul", "Ago", "Sep", "Oct", "Nov", "Dic"]);
                    self.series = vec![
                        s("Tienda", &[32.0, 35.0, 41.0, 38.0, 45.0, 52.0, 58.0, 55.0, 49.0, 46.0, 53.0, 64.0]),
                        s("En línea", &[18.0, 22.0, 25.0, 31.0, 34.0, 33.0, 39.0, 44.0, 47.0, 51.0, 58.0, 70.0]),
                    ];
                }
            }
        }
        self.set_kind(kind);
    }

    /// A number that changes with everything its drawing depends on.
    pub fn content_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let _ = serde_json::to_writer(HashOut(&mut h), self);
        h.finish()
    }
    /// Its pieces, when they are up to date.
    pub fn built_now(&self) -> Option<&Arc<Built>> {
        self.built.as_ref().filter(|b| b.key == self.content_key())
    }
    /// Builds its pieces again when it changed; true when it did.
    pub fn rebuild(&mut self, fonts: &FontDb) -> bool {
        if self.built_now().is_some() {
            return false;
        }
        self.built = Some(Arc::new(self.build(fonts)));
        true
    }
    /// The series and category drawn under `p` (chart units).
    /// A piece's own look (the chart's when it has none).
    pub fn look(&self, p: Part) -> PartLook {
        self.looks.iter().find(|(q, _)| *q == p).map(|(_, l)| *l).unwrap_or_default()
    }
    pub fn set_look(&mut self, p: Part, l: PartLook) {
        self.looks.retain(|(q, _)| *q != p);
        if !l.is_plain() {
            self.looks.push((p, l));
        }
    }
    /// The text piece under a point (chart units): the smallest there, with its legend entry.
    pub fn pick_part(&self, p: Point) -> Option<(Part, Option<usize>)> {
        let b = self.built.as_ref()?;
        b.regions.iter().filter(|r| r.rect.inflate(2.0, 2.0).contains(p)).min_by(|a, b| a.rect.area().total_cmp(&b.rect.area())).map(|r| (r.part, r.index))
    }
    /// What a legend entry stands for: a series, or a category (slices, tiles, varied bars).
    pub fn legend_target(&self, i: usize) -> Option<(Option<usize>, Option<usize>)> {
        match self.kind {
            ChartKind::Pie | ChartKind::Donut | ChartKind::Treemap => Some((Some(0), Some(i))),
            ChartKind::Funnel if self.vary => Some((Some(0), Some(i))),
            ChartKind::Column | ChartKind::Bar if self.vary && self.series.len() == 1 => Some((Some(0), Some(i))),
            ChartKind::Waterfall | ChartKind::Histogram | ChartKind::BoxPlot | ChartKind::Stock | ChartKind::Funnel => None,
            _ => (i < self.series.len()).then_some((Some(i), None)),
        }
    }
    pub fn pick(&self, p: Point) -> Option<(usize, usize)> {
        let b = self.built.as_ref()?;
        b.marks.iter().rev().find(|m| m.path.bounding_box().inflate(2.0, 2.0).contains(p) && (m.path.contains(p) || m.path.bounding_box().width() < 8.0 || m.path.bounding_box().height() < 8.0)).map(|m| (m.series, m.point))
    }

    // -- Data editing (the data table and pasting)

    pub fn add_row(&mut self, at: usize) {
        let n = self.rows();
        let at = at.min(n);
        while self.categories.len() < n {
            self.categories.push(String::new());
        }
        self.categories.insert(at, format!("Categoría {}", n + 1));
        for s in &mut self.series {
            while s.values.len() < n {
                s.values.push(None);
            }
            s.values.insert(at, None);
            if !s.sizes.is_empty() {
                while s.sizes.len() < n {
                    s.sizes.push(None);
                }
                s.sizes.insert(at, None);
            }
        }
        for v in [&mut self.pulled, &mut self.totals] {
            if v.len() > at {
                v.insert(at, false);
            }
        }
        if self.point_colors.len() > at {
            self.point_colors.insert(at, None);
        }
    }
    pub fn remove_row(&mut self, at: usize) {
        if at < self.categories.len() {
            self.categories.remove(at);
        }
        for s in &mut self.series {
            if at < s.values.len() {
                s.values.remove(at);
            }
            if at < s.sizes.len() {
                s.sizes.remove(at);
            }
        }
        for v in [&mut self.pulled, &mut self.totals] {
            if at < v.len() {
                v.remove(at);
            }
        }
        if at < self.point_colors.len() {
            self.point_colors.remove(at);
        }
    }
    pub fn add_series(&mut self, at: usize) {
        let n = self.rows();
        let at = at.min(self.series.len());
        let name = format!("Serie {}", self.series.len() + 1);
        self.series.insert(at, Series { name, values: vec![None; n], ..Series::default() });
    }
    pub fn remove_series(&mut self, at: usize) {
        if at < self.series.len() {
            self.series.remove(at);
        }
    }
    /// Rows become series and series rows (Numbers' «Trazar filas como series»).
    pub fn transpose(&mut self) {
        let n = self.rows();
        let names: Vec<String> = self.series.iter().map(|s| s.name.clone()).collect();
        let cats: Vec<String> = (0..n).map(|i| self.category(i)).collect();
        let old = std::mem::take(&mut self.series);
        self.series = (0..n)
            .map(|i| Series { name: cats[i].clone(), values: old.iter().map(|s| s.values.get(i).copied().flatten()).collect(), ..Series::default() })
            .collect();
        self.categories = names;
        self.point_colors.clear();
        self.pulled.clear();
        self.totals.clear();
    }
    /// A table pasted from a spreadsheet (tabs, semicolons or commas between cells): its first
    /// row the series' names and its first column the categories, when they are words.
    pub fn from_table(&mut self, text: &str) -> bool {
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            return false;
        }
        let sep = if text.contains('\t') {
            '\t'
        } else if text.contains(';') {
            ';'
        } else {
            ','
        };
        let rows: Vec<Vec<String>> = lines.iter().map(|l| l.split(sep).map(|c| c.trim().trim_matches('"').to_string()).collect()).collect();
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if cols == 0 {
            return false;
        }
        let header = rows[0].iter().skip(1).any(|c| !c.is_empty() && parse_number(c).is_none()) || (cols == 1 && parse_number(&rows[0][0]).is_none());
        let body = if header { &rows[1..] } else { &rows[..] };
        let first_words = self.kind.xy() || body.iter().any(|r| r.first().is_some_and(|c| !c.is_empty() && parse_number(c).is_none()));
        let first_col = if first_words && cols > 1 { 1 } else { 0 };
        let mut series: Vec<Series> = (first_col..cols)
            .map(|k| {
                let name = if header { rows[0].get(k).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| format!("Serie {}", k + 1 - first_col)) } else { format!("Serie {}", k + 1 - first_col) };
                Series { name, values: body.iter().map(|r| r.get(k).and_then(|c| parse_number(c))).collect(), ..Series::default() }
            })
            .collect();
        // Bubbles: the second column of each pair is the size of the first's points.
        if self.kind == ChartKind::Bubble && series.len() >= 2 {
            let mut out = vec![];
            let mut it = series.into_iter();
            while let Some(mut a) = it.next() {
                if let Some(b) = it.next() {
                    a.sizes = b.values;
                }
                out.push(a);
            }
            series = out;
        }
        if series.is_empty() {
            return false;
        }
        // Keep the looks the series had (colours, shapes, axes, trend lines).
        for (k, s) in series.iter_mut().enumerate() {
            if let Some(old) = self.series.get(k) {
                s.color = old.color;
                s.shape = old.shape;
                s.axis2 = old.axis2;
                s.trend = old.trend;
                s.trend_n = old.trend_n;
                s.trend_eq = old.trend_eq;
                s.trend_r2 = old.trend_r2;
                s.errors = old.errors;
                s.err_value = old.err_value;
            }
        }
        self.categories = if first_col == 1 { body.iter().map(|r| r.first().cloned().unwrap_or_default()).collect() } else { vec![] };
        self.series = series;
        true
    }
    /// Its data as a table with tabs (for the clipboard and spreadsheets).
    pub fn to_tsv(&self) -> String {
        let mut out = String::from("\t");
        out.push_str(&self.series.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join("\t"));
        out.push('\n');
        for i in 0..self.rows() {
            out.push_str(&self.categories.get(i).cloned().unwrap_or_default());
            for s in &self.series {
                out.push('\t');
                if let Some(v) = s.values.get(i).copied().flatten() {
                    out.push_str(&plain(v, auto_decimals(v).max(decimals_of(v).min(4)), false, self.number.point));
                }
            }
            out.push('\n');
        }
        out
    }

    /// The chart as pieces to draw (chart units, 0..w × 0..h).
    pub fn build(&self, fonts: &FontDb) -> Built {
        let mut b = B { c: self, f: Faces::new(fonts, &self.font), prims: vec![], marks: vec![], symbols: vec![], pal: self.palette_colors(), regions: vec![] };
        let (w, h) = (self.w.max(20.0), self.h.max(20.0));
        let pad = (self.size * 1.1).clamp(4.0, 28.0);
        let mut area = Rect::new(pad, pad, (w - pad).max(pad + 10.0), (h - pad).max(pad + 10.0));
        b.titles(&mut area, pad);
        let entries = b.legend_entries();
        b.legend(&mut area, &entries);
        let has_data = self.rows() > 0 && !self.series.is_empty() && self.series.iter().any(|s| s.values.iter().any(|v| v.is_some()));
        if !has_data {
            let m = b.muted();
            b.text("Sin datos: escríbelos en «Datos del gráfico»", Point::new(area.center().x, base(area.center().y, self.size)), self.size, m, false, 0.5, 0.0);
        } else {
            match self.kind {
                ChartKind::Pie => b.pie(area, false),
                ChartKind::Donut => b.pie(area, true),
                ChartKind::Radar => b.radar(area),
                ChartKind::Funnel => b.funnel(area),
                ChartKind::Treemap => b.treemap(area),
                _ => b.cartesian(area),
            }
        }
        let content = prims_bounds(&b.prims).unwrap_or(Rect::new(0.0, 0.0, w, h));
        Built { key: self.content_key(), prims: b.prims, marks: b.marks, symbols: b.symbols, plot: area, content, regions: b.regions }
    }
}

// ---------------------------------------------------------------------------------------------
// What a chart is drawn with

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Fill { path: BezPath, color: Rgba },
    Line { path: BezPath, color: Rgba, width: f64, dash: Option<(f64, f64)> },
    Text(TextPrim),
}

/// A line of text: its baseline starts at `at` (`align` 0), is centred on it (0.5) or ends at
/// it (1), turned `angle` radians round it.
#[derive(Clone, Debug, PartialEq)]
pub struct TextPrim {
    pub text: String,
    pub at: Point,
    pub size: f64,
    pub color: Rgba,
    pub bold: bool,
    pub align: f64,
    pub angle: f64,
    pub width: f64,
}

/// Where a value is drawn (to pick it on the Lienzo): its series, its category and its shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub series: usize,
    pub point: usize,
    pub path: BezPath,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Built {
    pub key: u64,
    pub prims: Vec<Prim>,
    pub marks: Vec<Mark>,
    /// Shapes filled with a symbol: the shape, the symbol, and whether its copies go across
    /// (horizontal bars) instead of up.
    pub symbols: Vec<(BezPath, u64, bool)>,
    pub plot: Rect,
    /// The box of everything it shows (its object's box when it has no background).
    pub content: Rect,
    /// Where each of its texts went (to pick them on the Lienzo).
    pub regions: Vec<Region>,
}

/// A piece of a chart the person can pick on the Lienzo and change on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Part {
    Title,
    Subtitle,
    Legend,
    XLabels,
    YLabels,
    XTitle,
    YTitle,
    Values,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Title => "Título",
            Part::Subtitle => "Subtítulo",
            Part::Legend => "Leyenda",
            Part::XLabels => "Etiquetas de las categorías",
            Part::YLabels => "Números del eje",
            Part::XTitle => "Título del eje de categorías",
            Part::YTitle => "Título del eje de valores",
            Part::Values => "Etiquetas de datos",
        }
    }
    /// Pieces that go where they're dragged (the others keep to their axes and values).
    pub fn movable(self) -> bool {
        matches!(self, Part::Title | Part::Subtitle | Part::Legend | Part::XTitle | Part::YTitle)
    }
}

/// A piece's own look over the chart's: its type size, colour and weight, whether it shows, and
/// how far it was moved (chart units).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PartLook {
    pub size: Option<f64>,
    pub color: Option<Rgba>,
    pub bold: Option<bool>,
    pub hidden: bool,
    pub dx: f64,
    pub dy: f64,
}

impl PartLook {
    pub fn is_plain(&self) -> bool {
        *self == PartLook::default()
    }
}

/// Where a piece of the chart is: what it is, its box, and which legend entry it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub part: Part,
    pub rect: Rect,
    pub index: Option<usize>,
}

/// The box of chart pieces: shapes, lines (with their width) and texts (their letters' height,
/// turned as they are).
pub fn prims_bounds(prims: &[Prim]) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    let mut grow = |r: Rect| out = Some(out.map(|o| o.union(r)).unwrap_or(r));
    for p in prims {
        match p {
            Prim::Fill { path, .. } => {
                if !path.elements().is_empty() {
                    grow(path.bounding_box());
                }
            }
            Prim::Line { path, width, .. } => {
                if !path.elements().is_empty() {
                    grow(path.bounding_box().inflate(width / 2.0, width / 2.0));
                }
            }
            Prim::Text(t) => {
                if t.text.trim().is_empty() {
                    continue;
                }
                let x0 = -t.align * t.width;
                let r = Rect::new(x0, -t.size * 0.78, x0 + t.width, t.size * 0.24);
                let a = Affine::translate(t.at.to_vec2()) * Affine::rotate(t.angle);
                grow(a.transform_rect_bbox(r));
            }
        }
    }
    out
}

/// The chart's type in regular and bold.
pub struct Faces {
    pub regular: Option<Arc<FontData>>,
    pub bold: Option<Arc<FontData>>,
}

impl Faces {
    pub fn new(db: &FontDb, family: &str) -> Faces {
        let regular = db.face(family, "Regular").or_else(|| db.face(crate::text::DEFAULT_FAMILY, "Regular"));
        let bold = db.face(family, "Bold").or_else(|| db.face(family, "Semibold")).or_else(|| db.face(crate::text::DEFAULT_FAMILY, "Bold")).or_else(|| regular.clone());
        Faces { regular, bold }
    }
    pub fn get(&self, bold: bool) -> Option<&Arc<FontData>> {
        if bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref()
        }
    }
    pub fn width(&self, s: &str, size: f64, bold: bool) -> f64 {
        match self.get(bold) {
            Some(f) => f.shape(s).iter().map(|g| g.adv).sum::<f64>() * size,
            None => s.chars().count() as f64 * size * 0.55,
        }
    }
}

/// The baseline that centres a line of text of `size` on `y`.
fn base(y: f64, size: f64) -> f64 {
    y + size * 0.35
}

fn unit(a: f64) -> Vec2 {
    Vec2::new(a.cos(), a.sin())
}

fn with_alpha(c: Rgba, a: f64) -> Rgba {
    Rgba { a: c.a * a as f32, ..c }
}

fn luminance(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn darker(c: Rgba, k: f32) -> Rgba {
    Rgba { r: c.r * (1.0 - k), g: c.g * (1.0 - k), b: c.b * (1.0 - k), a: c.a }
}

/// Text that reads on `c`: white on dark colours, near black on light ones.
fn ink_on(c: Rgba) -> Rgba {
    if luminance(c) < 0.62 {
        Rgba::WHITE
    } else {
        Rgba::hex(0x1D1D1F)
    }
}

fn polygon(pts: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    for (i, q) in pts.iter().enumerate() {
        if i == 0 {
            p.move_to(*q);
        } else {
            p.line_to(*q);
        }
    }
    if !pts.is_empty() {
        p.close_path();
    }
    p
}

pub fn marker_path(m: Marker, c: Point, size: f64) -> BezPath {
    let r = size / 2.0;
    match m {
        Marker::None => BezPath::new(),
        Marker::Circle => kurbo::Circle::new(c, r).to_path(0.05),
        Marker::Square => Rect::from_center_size(c, (size * 0.88, size * 0.88)).to_path(0.1),
        Marker::Diamond => polygon(&[Point::new(c.x, c.y - r * 1.2), Point::new(c.x + r * 1.2, c.y), Point::new(c.x, c.y + r * 1.2), Point::new(c.x - r * 1.2, c.y)]),
        Marker::Triangle => polygon(&[Point::new(c.x, c.y - r * 1.25), Point::new(c.x + r * 1.15, c.y + r * 0.85), Point::new(c.x - r * 1.15, c.y + r * 0.85)]),
    }
}

/// A line through points: straight, smooth (Catmull-Rom) or in steps.
fn line_path(pts: &[Point], kind: LineKind, across: bool) -> BezPath {
    let mut p = BezPath::new();
    let Some(first) = pts.first() else { return p };
    p.move_to(*first);
    let n = pts.len();
    match kind {
        LineKind::Straight => {
            for q in &pts[1..] {
                p.line_to(*q);
            }
        }
        LineKind::Smooth => {
            for i in 0..n.saturating_sub(1) {
                let (p0, p1, p2, p3) = (pts[i.saturating_sub(1)], pts[i], pts[i + 1], pts[(i + 2).min(n - 1)]);
                p.curve_to(p1 + (p2 - p0) / 6.0, p2 - (p3 - p1) / 6.0, p2);
            }
        }
        LineKind::Stepped => {
            for i in 1..n {
                let (a, b) = (pts[i - 1], pts[i]);
                if across {
                    let m = (a.y + b.y) / 2.0;
                    p.line_to((a.x, m));
                    p.line_to((b.x, m));
                } else {
                    let m = (a.x + b.x) / 2.0;
                    p.line_to((m, a.y));
                    p.line_to((m, b.y));
                }
                p.line_to(b);
            }
        }
    }
    p
}

/// The runs of drawn points between missing ones (or all together when they are joined).
fn runs<T: Copy>(pts: &[Option<T>], join: bool) -> Vec<Vec<(usize, T)>> {
    let mut out: Vec<Vec<(usize, T)>> = vec![];
    let mut cur = vec![];
    for (i, p) in pts.iter().enumerate() {
        match p {
            Some(q) => cur.push((i, *q)),
            None if !join => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => {}
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn nice_step(range: f64, target: f64) -> f64 {
    let raw = (range / target.max(1.0)).max(1e-12);
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let k = if n <= 1.0 {
        1.0
    } else if n <= 2.0 {
        2.0
    } else if n <= 2.5 {
        2.5
    } else if n <= 5.0 {
        5.0
    } else {
        10.0
    };
    k * mag
}

/// A value axis's scale: its limits and step (exponents of ten when logarithmic).
#[derive(Clone, Debug)]
struct Scale {
    lo: f64,
    hi: f64,
    step: f64,
    log: bool,
    rev: bool,
    minor: u32,
}

impl Scale {
    fn new(dlo: f64, dhi: f64, ax: &Axis, len: f64, zero: bool) -> Scale {
        let (mut lo, mut hi) = if dlo.is_finite() && dhi.is_finite() { (dlo.min(dhi), dlo.max(dhi)) } else { (0.0, 1.0) };
        if ax.log {
            let lo_pos = if lo > 0.0 { lo } else { hi.max(1.0) / 100.0 };
            let a = ax.min.filter(|v| *v > 0.0).map(|v| v.log10().floor()).unwrap_or(lo_pos.log10().floor());
            let b = ax.max.filter(|v| *v > 0.0).map(|v| v.log10().ceil()).unwrap_or(hi.max(lo_pos * 10.0).log10().ceil());
            let b = if b <= a { a + 1.0 } else { b };
            return Scale { lo: a, hi: b, step: 1.0, log: true, rev: ax.reverse, minor: ax.minor };
        }
        if zero {
            lo = lo.min(0.0);
            hi = hi.max(0.0);
        }
        if let Some(m) = ax.min {
            lo = m;
        }
        if let Some(m) = ax.max {
            hi = m;
        }
        if hi - lo < 1e-12 {
            let d = if hi.abs() > 1e-9 { hi.abs() * 0.1 } else { 1.0 };
            hi += d;
            if !(zero && lo == 0.0) && ax.min.is_none() {
                lo -= d;
            }
        }
        let target = (len / 46.0).clamp(2.0, 10.0);
        let step = ax.step.filter(|s| *s > 0.0 && (hi - lo) / *s <= 200.0).unwrap_or_else(|| nice_step(hi - lo, target));
        // Out to whole steps (a limit already on a step stays there).
        let lo2 = if ax.min.is_some() { lo } else { (lo / step + 1e-9).floor() * step };
        let hi2 = if ax.max.is_some() { hi } else { (hi / step - 1e-9).ceil() * step };
        Scale { lo: lo2, hi: hi2.max(lo2 + step * 0.5), step, log: false, rev: ax.reverse, minor: ax.minor }
    }
    /// Percent axes: 0 to 100 (or -100 to 100).
    fn percent(neg: bool, ax: &Axis) -> Scale {
        Scale { lo: if neg { -100.0 } else { 0.0 }, hi: 100.0, step: ax.step.filter(|s| *s >= 1.0).unwrap_or(20.0), log: false, rev: ax.reverse, minor: ax.minor }
    }
    /// Where a value falls between the axis's ends (0..1; NaN when it can't be shown).
    fn frac(&self, v: f64) -> f64 {
        let t = if self.log {
            if v <= 0.0 {
                return f64::NAN;
            }
            (v.log10() - self.lo) / (self.hi - self.lo)
        } else {
            (v - self.lo) / (self.hi - self.lo)
        };
        if self.rev {
            1.0 - t
        } else {
            t
        }
    }
    /// The value at the axis's start (for bars with nothing below).
    fn floor(&self) -> f64 {
        if self.log {
            10f64.powf(self.lo)
        } else if self.lo <= 0.0 && self.hi >= 0.0 {
            0.0
        } else if self.lo > 0.0 {
            self.lo
        } else {
            self.hi
        }
    }
    fn ticks(&self) -> Vec<f64> {
        if self.log {
            return (self.lo.round() as i32..=self.hi.round() as i32).map(|e| 10f64.powi(e)).collect();
        }
        let n = ((self.hi - self.lo) / self.step + 1e-6).floor() as i64;
        (0..=n.min(400)).map(|i| self.lo + i as f64 * self.step).map(|v| if v.abs() < self.step * 1e-9 { 0.0 } else { v }).collect()
    }
    fn minor_ticks(&self) -> Vec<f64> {
        if self.minor == 0 {
            return vec![];
        }
        let mut out = vec![];
        if self.log {
            for e in self.lo.round() as i32..self.hi.round() as i32 {
                for k in 2..10 {
                    out.push(k as f64 * 10f64.powi(e));
                }
            }
            return out;
        }
        let m = self.minor + 1;
        let n = ((self.hi - self.lo) / self.step + 1e-6).floor() as i64;
        for i in 0..n.min(400) {
            for j in 1..m {
                out.push(self.lo + (i as f64 + j as f64 / m as f64) * self.step);
            }
        }
        out
    }
    fn decimals(&self) -> usize {
        if self.log {
            (-self.lo).max(0.0) as usize
        } else {
            decimals_of(self.step).max(decimals_of(self.lo)).min(6)
        }
    }
}

fn grow(r: &mut Option<(f64, f64)>, v: f64) {
    if !v.is_finite() {
        return;
    }
    *r = Some(match *r {
        Some((a, b)) => (a.min(v), b.max(v)),
        None => (v, v),
    });
}

/// Value at a share `t` (0..1) of sorted values, between neighbours (Excel's inclusive method).
fn quantile(v: &[f64], t: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let pos = t * (v.len() - 1) as f64;
    let (a, b) = (pos.floor() as usize, pos.ceil() as usize);
    v[a] + (v[b.min(v.len() - 1)] - v[a]) * (pos - a as f64)
}

// ---------------------------------------------------------------------------------------------
// Trend lines

pub struct Fit {
    pub kind: TrendKind,
    pub coef: Vec<f64>,
    pub r2: f64,
}

impl Fit {
    pub fn eval(&self, x: f64) -> f64 {
        let c = &self.coef;
        match self.kind {
            TrendKind::Linear => c[0] + c[1] * x,
            TrendKind::Log => c[0] + c[1] * x.ln(),
            TrendKind::Exp => c[0] * (c[1] * x).exp(),
            TrendKind::Power => c[0] * x.powf(c[1]),
            TrendKind::Poly => c.iter().enumerate().map(|(k, a)| a * x.powi(k as i32)).sum(),
            _ => f64::NAN,
        }
    }
    /// Its equation as Numbers writes it («y = 1,2x + 3»).
    pub fn equation(&self, point: bool) -> String {
        let f = |v: f64| plain(v, if v.abs() >= 100.0 { 1 } else if v.abs() >= 1.0 { 2 } else { 4 }, false, point);
        let signed = |v: f64| if v < 0.0 { format!(" − {}", f(-v)) } else { format!(" + {}", f(v)) };
        let c = &self.coef;
        match self.kind {
            TrendKind::Linear => format!("y = {}x{}", f(c[1]), signed(c[0])),
            TrendKind::Log => format!("y = {}·ln(x){}", f(c[1]), signed(c[0])),
            TrendKind::Exp => format!("y = {}·e^({}x)", f(c[0]), f(c[1])),
            TrendKind::Power => format!("y = {}·x^{}", f(c[0]), f(c[1])),
            TrendKind::Poly => {
                let sup = ["", "", "²", "³", "⁴", "⁵", "⁶"];
                let mut s = String::from("y =");
                for k in (0..c.len()).rev() {
                    let v = c[k];
                    let term = match k {
                        0 => f(v.abs()),
                        1 => format!("{}x", f(v.abs())),
                        _ => format!("{}x{}", f(v.abs()), sup[k.min(6)]),
                    };
                    if k + 1 == c.len() {
                        s.push_str(&format!(" {}{}", if v < 0.0 { "−" } else { "" }, term));
                    } else {
                        s.push_str(&format!(" {} {}", if v < 0.0 { "−" } else { "+" }, term));
                    }
                }
                s
            }
            _ => String::new(),
        }
    }
}

fn least_squares(xs: &[f64], ys: &[f64]) -> Option<(f64, f64)> {
    let n = xs.len() as f64;
    if xs.len() < 2 {
        return None;
    }
    let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
    let sxx: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
    if sxx.abs() < 1e-12 {
        return None;
    }
    let sxy: f64 = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let b = sxy / sxx;
    Some((my - b * mx, b))
}

/// Solves a small linear system (Gaussian elimination with partial pivoting).
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let piv = (col..n).max_by(|i, j| a[*i][col].abs().total_cmp(&a[*j][col].abs()))?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for row in col + 1..n {
            let f = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| a[i][k] * x[k]).sum();
        x[i] = (b[i] - s) / a[i][i];
    }
    Some(x)
}

/// The trend through points (x, y), with how well it fits (R²).
pub fn fit(kind: TrendKind, degree: u32, pts: &[(f64, f64)]) -> Option<Fit> {
    let coef = match kind {
        TrendKind::Linear => {
            let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
            let (a, b) = least_squares(&xs, &ys)?;
            vec![a, b]
        }
        TrendKind::Log => {
            let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().filter(|p| p.0 > 0.0).map(|p| (p.0.ln(), p.1)).unzip();
            let (a, b) = least_squares(&xs, &ys)?;
            vec![a, b]
        }
        TrendKind::Exp => {
            let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().filter(|p| p.1 > 0.0).map(|p| (p.0, p.1.ln())).unzip();
            let (a, b) = least_squares(&xs, &ys)?;
            vec![a.exp(), b]
        }
        TrendKind::Power => {
            let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().filter(|p| p.0 > 0.0 && p.1 > 0.0).map(|p| (p.0.ln(), p.1.ln())).unzip();
            let (a, b) = least_squares(&xs, &ys)?;
            vec![a.exp(), b]
        }
        TrendKind::Poly => {
            let d = (degree.clamp(2, 6) as usize).min(pts.len().saturating_sub(1)).max(1);
            let m = d + 1;
            let mut a = vec![vec![0.0; m]; m];
            let mut b = vec![0.0; m];
            for (x, y) in pts {
                for i in 0..m {
                    for j in 0..m {
                        a[i][j] += x.powi((i + j) as i32);
                    }
                    b[i] += y * x.powi(i as i32);
                }
            }
            solve(a, b)?
        }
        _ => return None,
    };
    let mut f = Fit { kind, coef, r2: 0.0 };
    let n = pts.len() as f64;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n.max(1.0);
    let (mut res, mut tot) = (0.0, 0.0);
    for (x, y) in pts {
        let e = f.eval(*x);
        if e.is_finite() {
            res += (y - e) * (y - e);
            tot += (y - my) * (y - my);
        }
    }
    f.r2 = if tot > 1e-12 { 1.0 - res / tot } else { 1.0 };
    Some(f)
}

// ---------------------------------------------------------------------------------------------
// Building

struct B<'a> {
    c: &'a Chart,
    f: Faces,
    prims: Vec<Prim>,
    marks: Vec<Mark>,
    symbols: Vec<(BezPath, u64, bool)>,
    pal: [Rgba; 8],
    regions: Vec<Region>,
}

struct Entry {
    name: String,
    color: Rgba,
    line: bool,
    marker: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Bar,
    Line,
    Area,
}

#[derive(Clone)]
struct BarSeg {
    series: usize,
    point: usize,
    slot: usize,
    lane: usize,
    lanes: usize,
    v0: f64,
    v1: f64,
    color: Rgba,
    axis2: bool,
    /// The end of its stack (its corners round).
    outer: bool,
    value: f64,
    share: Option<f64>,
}

#[derive(Clone, Copy)]
struct LPt {
    x: f64,
    y: f64,
    base: f64,
    size: f64,
    value: f64,
    share: Option<f64>,
}

#[derive(Clone)]
struct LineSer {
    series: usize,
    area: bool,
    axis2: bool,
    color: Rgba,
    bubbles: bool,
    /// Pareto: no markers of the chart's kind, its own small dots.
    pareto: bool,
    pts: Vec<Option<LPt>>,
}

struct BoxStat {
    slot: usize,
    series: usize,
    lo: f64,
    q1: f64,
    med: f64,
    q3: f64,
    hi: f64,
    mean: f64,
    out: Vec<f64>,
}

struct Candle {
    slot: usize,
    open: Option<f64>,
    high: f64,
    low: f64,
    close: f64,
}

#[derive(Default)]
struct Plan {
    labels: Vec<String>,
    bars: Vec<BarSeg>,
    lines: Vec<LineSer>,
    boxes: Vec<BoxStat>,
    candles: Vec<Candle>,
    /// Waterfall: where each bar ends (its connector to the next).
    links: Vec<(usize, f64)>,
    r1: Option<(f64, f64)>,
    r2: Option<(f64, f64)>,
    xr: Option<(f64, f64)>,
    zero: bool,
    zero2: bool,
    percent: bool,
    percent2: bool,
    stacked: bool,
    group_gap: f64,
}

impl B<'_> {
    fn fill(&mut self, path: BezPath, color: Rgba) {
        if color.a > 0.0 && !path.elements().is_empty() {
            self.prims.push(Prim::Fill { path, color });
        }
    }
    fn stroke(&mut self, path: BezPath, color: Rgba, width: f64, dash: Option<(f64, f64)>) {
        if width > 0.0 && color.a > 0.0 && !path.elements().is_empty() {
            self.prims.push(Prim::Line { path, color, width, dash });
        }
    }
    /// A line with Draw's dashes (in line widths): its dashes as lines, its dots as dots.
    fn dashed(&mut self, path: BezPath, color: Rgba, width: f64, dash: &[f64]) {
        if dash.len() < 2 {
            self.stroke(path, color, width, None);
            return;
        }
        for (piece, _, _) in crate::strokes::dash_pieces(&path, dash, width) {
            let len = kurbo::ParamCurveArclen::arclen(&piece.segments().next().unwrap_or(kurbo::PathSeg::Line(kurbo::Line::new(Point::ZERO, Point::ZERO))), 0.1);
            let total: f64 = piece.segments().map(|s| kurbo::ParamCurveArclen::arclen(&s, 0.1)).sum::<f64>().max(len);
            if total < width * 0.6 {
                let c = piece.segments().next().map(|s| kurbo::ParamCurve::eval(&s, 0.5)).unwrap_or(Point::ZERO);
                self.fill(kurbo::Circle::new(c, width / 2.0).to_path(0.05), color);
            } else {
                self.stroke(piece, color, width, None);
            }
        }
    }
    /// Draw's arrowheads at a line's ends.
    fn line_ends(&mut self, pts: &[Point], start: crate::model::ArrowHead, end: crate::model::ArrowHead, color: Rgba, width: f64) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        for (kind, tip, from) in [(start, pts[0], pts[1]), (end, pts[n - 1], pts[n - 2])] {
            let d = tip - from;
            if kind != crate::model::ArrowHead::None && d.hypot() > 1e-9 {
                self.fill(crate::strokes::arrow_head(kind, tip, d / d.hypot(), width), color);
            }
        }
    }
    fn seg(&mut self, a: Point, b: Point, color: Rgba, width: f64) {
        let mut p = BezPath::new();
        p.move_to(a);
        p.line_to(b);
        self.stroke(p, color, width, None);
    }
    fn tw(&self, s: &str, size: f64, bold: bool) -> f64 {
        self.f.width(s, size, bold)
    }
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, s: &str, at: Point, size: f64, color: Rgba, bold: bool, align: f64, angle: f64) -> f64 {
        if s.trim().is_empty() {
            return 0.0;
        }
        let width = self.tw(s, size, bold);
        self.prims.push(Prim::Text(TextPrim { text: s.to_string(), at, size, color, bold, align, angle, width }));
        width
    }
    /// A text that is a piece of the chart: in that piece's own look (size, colour, weight,
    /// moved, or hidden), its place kept to pick it.
    #[allow(clippy::too_many_arguments)]
    fn ptext(&mut self, part: Part, s: &str, at: Point, size: f64, color: Rgba, bold: bool, align: f64, angle: f64) -> f64 {
        let lk = self.c.look(part);
        if lk.hidden || s.trim().is_empty() {
            return 0.0;
        }
        let size = lk.size.unwrap_or(size).clamp(2.0, 400.0);
        let bold = lk.bold.unwrap_or(bold);
        let at = at + Vec2::new(lk.dx, lk.dy);
        let w = self.text(s, at, size, lk.color.unwrap_or(color), bold, align, angle);
        let x0 = -align * w;
        let r = Rect::new(x0, -size * 0.85, x0 + w, size * 0.3);
        let rect = (Affine::translate(at.to_vec2()) * Affine::rotate(angle)).transform_rect_bbox(r);
        self.regions.push(Region { part, rect, index: None });
        w
    }
    /// `s` cut with «…» to fit `max` points.
    fn fit_text(&self, s: &str, size: f64, max: f64) -> String {
        if self.tw(s, size, false) <= max {
            return s.to_string();
        }
        let mut t: Vec<char> = s.chars().collect();
        while !t.is_empty() {
            t.pop();
            let cand: String = t.iter().collect::<String>() + "…";
            if self.tw(&cand, size, false) <= max {
                return cand;
            }
        }
        "…".into()
    }
    fn muted(&self) -> Rgba {
        with_alpha(self.c.ink, 0.62)
    }
    fn scolor(&self, s: usize) -> Rgba {
        self.c.series.get(s).and_then(|x| x.color).unwrap_or(self.pal[s % 8])
    }
    fn pcolor(&self, i: usize) -> Rgba {
        self.c.point_colors.get(i).copied().flatten().unwrap_or(self.pal[i % 8])
    }
    fn fmt(&self, v: f64) -> String {
        self.c.number.format(v, auto_decimals(v))
    }
    fn pct(&self, v: f64) -> String {
        format!("{}\u{a0}%", plain(v, if v.abs() < 10.0 && auto_decimals(v) > 0 { 1 } else { 0 }, false, self.c.number.point))
    }
    fn role(&self, s: usize) -> Role {
        match self.c.kind {
            ChartKind::Line => Role::Line,
            ChartKind::Area => Role::Area,
            ChartKind::Combo => match self.c.series.get(s).map(|x| x.shape).unwrap_or_default() {
                SeriesAs::Column => Role::Bar,
                SeriesAs::Line => Role::Line,
                SeriesAs::Area => Role::Area,
                SeriesAs::Auto => {
                    if s == 0 {
                        Role::Bar
                    } else {
                        Role::Line
                    }
                }
            },
            _ => Role::Bar,
        }
    }
    /// A data label: the series, the category, the value and its share, as asked for.
    fn label_text(&self, s: usize, i: usize, v: f64, share: Option<f64>) -> String {
        let c = self.c;
        let mut parts = vec![];
        if c.show_series {
            if let Some(x) = c.series.get(s) {
                parts.push(x.name.clone());
            }
        }
        if c.show_category {
            parts.push(c.category(i));
        }
        if c.show_values {
            parts.push(self.fmt(v));
        }
        if c.show_percent {
            if let Some(p) = share {
                parts.push(self.pct(p));
            }
        }
        parts.join(", ")
    }

    // -- Titles and legend

    fn titles(&mut self, area: &mut Rect, pad: f64) {
        let c = self.c;
        let (lt, ls) = (c.look(Part::Title), c.look(Part::Subtitle));
        if c.show_title && !lt.hidden && !c.title.trim().is_empty() {
            let size = lt.size.unwrap_or(c.size * 1.45).clamp(2.0, 400.0);
            let t = self.fit_text(c.title.trim(), size, area.width());
            self.ptext(Part::Title, &t, Point::new(area.center().x, area.y0 + size * 0.92), size, c.ink, true, 0.5, 0.0);
            area.y0 += size * 1.32;
        }
        if !ls.hidden && !c.subtitle.trim().is_empty() {
            let size = ls.size.unwrap_or(c.size).clamp(2.0, 400.0);
            let m = self.muted();
            let t = self.fit_text(c.subtitle.trim(), size, area.width());
            self.ptext(Part::Subtitle, &t, Point::new(area.center().x, area.y0 + size * 0.95), size, m, false, 0.5, 0.0);
            area.y0 += size * 1.45;
        }
        if area.y0 > pad + 0.5 {
            area.y0 += c.size * 0.5;
        }
    }
    fn legend_entries(&self) -> Vec<Entry> {
        let c = self.c;
        let cats = |vary: bool| -> Vec<Entry> { (0..c.rows()).map(|i| Entry { name: c.category(i), color: if vary { self.pcolor(i) } else { self.scolor(0) }, line: false, marker: false }).collect() };
        match c.kind {
            ChartKind::Pie | ChartKind::Donut | ChartKind::Treemap => cats(true),
            ChartKind::Funnel => {
                if c.vary {
                    cats(true)
                } else {
                    vec![]
                }
            }
            ChartKind::Waterfall => vec![
                Entry { name: "Aumento".into(), color: c.up, line: false, marker: false },
                Entry { name: "Disminución".into(), color: c.down, line: false, marker: false },
                Entry { name: "Total".into(), color: c.total, line: false, marker: false },
            ],
            ChartKind::Histogram => {
                if c.pareto {
                    vec![Entry { name: c.series.first().map(|s| s.name.clone()).unwrap_or_else(|| "Frecuencia".into()), color: self.scolor(0), line: false, marker: false }, Entry { name: "Pareto".into(), color: self.scolor(1), line: true, marker: true }]
                } else {
                    vec![]
                }
            }
            ChartKind::BoxPlot => vec![],
            ChartKind::Stock => vec![Entry { name: "Sube".into(), color: c.up, line: false, marker: false }, Entry { name: "Baja".into(), color: c.down, line: false, marker: false }],
            ChartKind::Column | ChartKind::Bar if c.vary && c.series.len() == 1 => cats(true),
            _ => c
                .series
                .iter()
                .enumerate()
                .map(|(s, x)| {
                    let line = match c.kind {
                        ChartKind::Line | ChartKind::Scatter => true,
                        ChartKind::Radar => !c.radar_fill,
                        ChartKind::Combo => self.role(s) == Role::Line,
                        _ => false,
                    };
                    let marker = line && c.marker != Marker::None;
                    Entry { name: x.name.clone(), color: self.scolor(s), line: line && !(c.kind == ChartKind::Scatter && !c.join), marker: marker || (c.kind == ChartKind::Scatter && !c.join) }
                })
                .map(|mut e| {
                    // Scatter points without lines show their marker only.
                    if !e.line && e.marker {
                        e.line = true;
                    }
                    e
                })
                .collect(),
        }
    }
    fn legend(&mut self, area: &mut Rect, entries: &[Entry]) {
        let c = self.c;
        let lk = c.look(Part::Legend);
        if c.legend == LegendPos::None || entries.is_empty() || lk.hidden {
            return;
        }
        let size = lk.size.unwrap_or(c.size * 0.95).clamp(2.0, 400.0);
        let bold = lk.bold.unwrap_or(false);
        let sw = size * 0.85;
        let gap = size * 0.45;
        let item_gap = size * 1.3;
        let row_h = size * 1.55;
        let widths: Vec<f64> = entries.iter().map(|e| (if e.line { sw * 1.9 } else { sw }) + gap + self.tw(&e.name, size, bold)).collect();
        match c.legend {
            LegendPos::Top | LegendPos::Bottom => {
                let maxw = area.width();
                let mut rows: Vec<Vec<usize>> = vec![vec![]];
                let mut cur = 0.0;
                for (i, w) in widths.iter().enumerate() {
                    let empty = rows.last().is_none_or(|r| r.is_empty());
                    let need = if empty { *w } else { cur + item_gap + w };
                    if need > maxw && !empty {
                        rows.push(vec![i]);
                        cur = *w;
                    } else {
                        if let Some(r) = rows.last_mut() {
                            r.push(i);
                        }
                        cur = need;
                    }
                }
                // At most a third of the chart's height.
                let most = ((area.height() / 3.0) / row_h).floor().max(1.0) as usize;
                rows.truncate(most);
                let total_h = rows.len() as f64 * row_h;
                let top = c.legend == LegendPos::Top;
                let y0 = if top { area.y0 } else { area.y1 - total_h };
                for (r, row) in rows.iter().enumerate() {
                    let rw: f64 = row.iter().map(|i| widths[*i]).sum::<f64>() + item_gap * row.len().saturating_sub(1) as f64;
                    let mut x = area.center().x - rw.min(maxw) / 2.0;
                    let cy = y0 + r as f64 * row_h + row_h / 2.0;
                    for i in row {
                        self.legend_item(&entries[*i], *i, x, cy, size, sw, gap);
                        x += widths[*i] + item_gap;
                    }
                }
                if top {
                    area.y0 += total_h + size * 0.6;
                } else {
                    area.y1 -= total_h + size * 0.6;
                }
            }
            LegendPos::Left | LegendPos::Right => {
                let colw = widths.iter().cloned().fold(0.0, f64::max).min(area.width() * 0.4);
                let fit = ((area.height() / row_h).floor().max(1.0) as usize).min(entries.len());
                let total_h = fit as f64 * row_h;
                let y0 = area.center().y - total_h / 2.0;
                let left = c.legend == LegendPos::Left;
                let x = if left { area.x0 } else { area.x1 - colw };
                for (i, e) in entries.iter().take(fit).enumerate() {
                    self.legend_item(e, i, x, y0 + i as f64 * row_h + row_h / 2.0, size, sw, gap);
                }
                if left {
                    area.x0 += colw + size;
                } else {
                    area.x1 -= colw + size;
                }
            }
            LegendPos::None => {}
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn legend_item(&mut self, e: &Entry, i: usize, x: f64, cy: f64, size: f64, sw: f64, gap: f64) {
        let c = self.c;
        // Moved by hand as a whole, in its own colour and weight.
        let lk = c.look(Part::Legend);
        let (x, cy) = (x + lk.dx, cy + lk.dy);
        let tx = if e.line {
            if !(c.kind == ChartKind::Scatter && !c.join) {
                self.seg(Point::new(x, cy), Point::new(x + sw * 1.9, cy), e.color, c.line_w.clamp(1.0, 3.0));
            }
            if e.marker {
                let m = if c.marker == Marker::None { Marker::Circle } else { c.marker };
                let p = marker_path(m, Point::new(x + sw * 0.95, cy), size * 0.62);
                self.fill(p, e.color);
            }
            x + sw * 1.9 + gap
        } else {
            let r = Rect::new(x, cy - sw / 2.0, x + sw, cy + sw / 2.0);
            self.fill(kurbo::RoundedRect::from_rect(r, sw * 0.22).to_path(0.1), e.color);
            x + sw + gap
        };
        let w = self.text(&e.name, Point::new(tx, base(cy, size)), size, lk.color.unwrap_or(c.ink), lk.bold.unwrap_or(false), 0.0, 0.0);
        self.regions.push(Region { part: Part::Legend, rect: Rect::new(x - 2.0, cy - size * 0.75, tx + w + 2.0, cy + size * 0.75), index: Some(i) });
    }

    // -- What a chart on axes shows

    fn plan(&self) -> Plan {
        let c = self.c;
        let n = c.rows();
        let ns = c.series.len();
        let mut p = Plan { group_gap: c.group_gap, ..Default::default() };
        match c.kind {
            ChartKind::Waterfall => {
                p.labels = (0..n).map(|i| c.category(i)).collect();
                let mut run = 0.0;
                for i in 0..n {
                    let total = c.totals.get(i).copied().unwrap_or(false);
                    let raw = c.value(0, i);
                    let (v0, v1, color, shown) = if total {
                        let t = raw.unwrap_or(run);
                        run = t;
                        (0.0, t, c.total, t)
                    } else if let Some(v) = raw {
                        let a = run;
                        run += v;
                        (a, run, if v >= 0.0 { c.up } else { c.down }, v)
                    } else {
                        p.links.push((i, run));
                        continue;
                    };
                    p.bars.push(BarSeg { series: 0, point: i, slot: i, lane: 0, lanes: 1, v0, v1, color, axis2: false, outer: true, value: shown, share: None });
                    grow(&mut p.r1, v0);
                    grow(&mut p.r1, v1);
                    p.links.push((i, run));
                }
                p.zero = true;
            }
            ChartKind::Histogram => {
                let vals: Vec<f64> = c.series.first().map(|s| s.values.iter().flatten().copied().filter(|v| v.is_finite()).collect()).unwrap_or_default();
                if vals.is_empty() {
                    return p;
                }
                let lo = vals.iter().cloned().fold(f64::INFINITY, f64::min);
                let hi = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let span = (hi - lo).max(1e-9);
                let (nb, width) = match (c.bins, c.bin_width.filter(|w| *w > 0.0)) {
                    (_, Some(w)) => (((span / w).ceil() as usize).clamp(1, 200), w),
                    (k, None) if k > 0 => (k.min(200) as usize, span / k.min(200) as f64),
                    _ => {
                        let k = ((vals.len() as f64).log2() + 1.0).ceil().clamp(1.0, 50.0) as usize;
                        let w = nice_step(span, k as f64);
                        (((span / w).ceil() as usize).max(1), w)
                    }
                };
                let start = if c.bin_width.is_some() || c.bins > 0 { lo } else { (lo / width).floor() * width };
                let nb = if start + nb as f64 * width < hi { nb + 1 } else { nb };
                let mut counts = vec![0usize; nb];
                for v in &vals {
                    let k = (((v - start) / width).floor() as isize).clamp(0, nb as isize - 1) as usize;
                    counts[k] += 1;
                }
                let dec = decimals_of(width).max(decimals_of(start)).min(3);
                let mut bins: Vec<(String, usize)> = (0..nb)
                    .map(|k| {
                        let a = start + k as f64 * width;
                        (format!("{}–{}", plain(a, dec, true, c.number.point), plain(a + width, dec, true, c.number.point)), counts[k])
                    })
                    .collect();
                if c.pareto {
                    bins.sort_by(|a, b| b.1.cmp(&a.1));
                }
                let total = vals.len() as f64;
                p.labels = bins.iter().map(|b| b.0.clone()).collect();
                let mut cum = 0.0;
                let mut line = LineSer { series: 1, area: false, axis2: true, color: self.scolor(1), bubbles: false, pareto: true, pts: vec![] };
                for (k, (_, cnt)) in bins.iter().enumerate() {
                    let v = *cnt as f64;
                    p.bars.push(BarSeg { series: 0, point: k, slot: k, lane: 0, lanes: 1, v0: 0.0, v1: v, color: self.scolor(0), axis2: false, outer: true, value: v, share: Some(v / total * 100.0) });
                    grow(&mut p.r1, v);
                    cum += v;
                    line.pts.push(Some(LPt { x: k as f64, y: cum / total * 100.0, base: 0.0, size: 0.0, value: cum / total * 100.0, share: None }));
                }
                if c.pareto {
                    p.lines.push(line);
                    p.r2 = Some((0.0, 100.0));
                    p.percent2 = true;
                    p.zero2 = true;
                }
                p.group_gap = c.group_gap.min(12.0);
                p.zero = true;
            }
            ChartKind::BoxPlot => {
                p.labels = c.series.iter().map(|s| s.name.clone()).collect();
                for (si, s) in c.series.iter().enumerate() {
                    let mut v: Vec<f64> = s.values.iter().flatten().copied().filter(|v| v.is_finite()).collect();
                    if v.is_empty() {
                        continue;
                    }
                    v.sort_by(|a, b| a.total_cmp(b));
                    let (q1, med, q3) = (quantile(&v, 0.25), quantile(&v, 0.5), quantile(&v, 0.75));
                    let iqr = q3 - q1;
                    let (lo_f, hi_f) = if c.outliers { (q1 - 1.5 * iqr, q3 + 1.5 * iqr) } else { (f64::NEG_INFINITY, f64::INFINITY) };
                    let lo = v.iter().copied().filter(|x| *x >= lo_f).fold(f64::INFINITY, f64::min);
                    let hi = v.iter().copied().filter(|x| *x <= hi_f).fold(f64::NEG_INFINITY, f64::max);
                    let out: Vec<f64> = v.iter().copied().filter(|x| *x < lo_f || *x > hi_f).collect();
                    let mean = v.iter().sum::<f64>() / v.len() as f64;
                    grow(&mut p.r1, v[0]);
                    grow(&mut p.r1, v[v.len() - 1]);
                    p.boxes.push(BoxStat { slot: si, series: si, lo, q1, med, q3, hi, mean, out });
                }
            }
            ChartKind::Stock => {
                p.labels = (0..n).map(|i| c.category(i)).collect();
                let idx = if ns >= 4 {
                    Some((Some(0), 1, 2, 3))
                } else if ns == 3 {
                    Some((None, 0, 1, 2))
                } else {
                    None
                };
                if let Some((o, hi, lo, cl)) = idx {
                    for i in 0..n {
                        let open = o.and_then(|k| c.value(k, i));
                        let (Some(h), Some(l), Some(close)) = (c.value(hi, i), c.value(lo, i), c.value(cl, i)) else { continue };
                        p.candles.push(Candle { slot: i, open, high: h.max(l), low: h.min(l), close });
                        grow(&mut p.r1, h);
                        grow(&mut p.r1, l);
                    }
                }
            }
            ChartKind::Scatter | ChartKind::Bubble => {
                let xs: Vec<f64> = (0..n).map(|i| c.categories.get(i).and_then(|s| parse_number(s)).unwrap_or(i as f64 + 1.0)).collect();
                for s in 0..ns {
                    let mut ls = LineSer { series: s, area: false, axis2: c.series[s].axis2, color: self.scolor(s), bubbles: c.kind == ChartKind::Bubble, pareto: false, pts: vec![] };
                    for (i, x) in xs.iter().enumerate() {
                        match c.value(s, i) {
                            Some(v) => {
                                let size = c.series[s].sizes.get(i).copied().flatten().unwrap_or(1.0).abs();
                                ls.pts.push(Some(LPt { x: *x, y: v, base: 0.0, size, value: v, share: None }));
                                if ls.axis2 {
                                    grow(&mut p.r2, v);
                                } else {
                                    grow(&mut p.r1, v);
                                }
                                grow(&mut p.xr, *x);
                            }
                            None => ls.pts.push(None),
                        }
                    }
                    p.lines.push(ls);
                }
                // Room for the bubbles at the edges.
                if c.kind == ChartKind::Bubble {
                    for r in [&mut p.xr, &mut p.r1] {
                        if let Some((a, b)) = *r {
                            let m = (b - a).max(1e-9) * 0.1;
                            *r = Some((a - m, b + m));
                        }
                    }
                }
                p.zero = p.r1.is_some_and(|(lo, hi)| !(lo > 0.0 && (hi - lo) / hi < 0.5)) && c.kind == ChartKind::Scatter && p.r1.is_some_and(|(lo, _)| lo >= 0.0);
            }
            _ => {
                let roles: Vec<Role> = (0..ns).map(|s| self.role(s)).collect();
                let stacked = c.grouping != Grouping::Clustered && c.kind.groups();
                let percent = c.grouping == Grouping::Percent && c.kind.groups();
                p.stacked = stacked;
                p.percent = percent;
                p.percent2 = percent;
                let bar_series: Vec<usize> = (0..ns).filter(|s| roles[*s] == Role::Bar).collect();
                let lanes = if stacked { 1 } else { bar_series.len().max(1) };
                let vary = c.vary && ns == 1;
                p.labels = (0..n).map(|i| c.category(i)).collect();
                let mut lines: Vec<LineSer> = (0..ns).filter(|s| roles[*s] != Role::Bar).map(|s| LineSer { series: s, area: roles[s] == Role::Area, axis2: c.series[s].axis2, color: self.scolor(s), bubbles: false, pareto: false, pts: Vec::with_capacity(n) }).collect();
                let key = |s: usize| -> usize { (match roles[s] { Role::Bar => 0, Role::Area => 2, Role::Line => 4 }) + c.series[s].axis2 as usize };
                for i in 0..n {
                    let mut tot = [0.0f64; 6];
                    for s in 0..ns {
                        if let Some(v) = c.value(s, i) {
                            tot[key(s)] += v.abs();
                        }
                    }
                    let mut pos = [0.0f64; 6];
                    let mut neg = [0.0f64; 6];
                    let mut last_pos = [None::<usize>; 6];
                    let mut last_neg = [None::<usize>; 6];
                    for s in 0..ns {
                        let k = key(s);
                        let raw = c.value(s, i);
                        let share = raw.and_then(|v| (tot[k] > 0.0).then(|| v / tot[k] * 100.0));
                        // Stacked lines and areas count a missing value as nothing.
                        let v = match raw {
                            Some(v) => Some(if percent { share.unwrap_or(0.0) } else { v }),
                            None if stacked && roles[s] != Role::Bar => Some(0.0),
                            None => None,
                        };
                        let Some(v) = v else {
                            if roles[s] != Role::Bar {
                                if let Some(l) = lines.iter_mut().find(|l| l.series == s) {
                                    l.pts.push(None);
                                }
                            }
                            continue;
                        };
                        let (b0, b1) = if stacked {
                            if v >= 0.0 {
                                let a = pos[k];
                                pos[k] += v;
                                (a, pos[k])
                            } else {
                                let a = neg[k];
                                neg[k] += v;
                                (a, neg[k])
                            }
                        } else {
                            (0.0, v)
                        };
                        let axis2 = c.series[s].axis2;
                        let r = if axis2 { &mut p.r2 } else { &mut p.r1 };
                        if roles[s] == Role::Bar {
                            let lane = if stacked { 0 } else { bar_series.iter().position(|x| *x == s).unwrap_or(0) };
                            p.bars.push(BarSeg { series: s, point: i, slot: i, lane, lanes, v0: b0, v1: b1, color: if vary { self.pcolor(i) } else { self.scolor(s) }, axis2, outer: !stacked, value: raw.unwrap_or(0.0), share });
                            if stacked {
                                if v >= 0.0 {
                                    last_pos[k] = Some(p.bars.len() - 1);
                                } else {
                                    last_neg[k] = Some(p.bars.len() - 1);
                                }
                            }
                            grow(r, b0);
                            grow(r, b1);
                        } else if let Some(l) = lines.iter_mut().find(|l| l.series == s) {
                            l.pts.push(Some(LPt { x: i as f64, y: b1, base: b0, size: 0.0, value: raw.unwrap_or(0.0), share }));
                            grow(r, b1);
                            if l.area {
                                grow(r, b0);
                            }
                        }
                    }
                    for k in 0..6 {
                        if let Some(j) = last_pos[k] {
                            p.bars[j].outer = true;
                        }
                        if let Some(j) = last_neg[k] {
                            p.bars[j].outer = true;
                        }
                    }
                }
                let bars_or_areas = |axis2: bool| p.bars.iter().any(|b| b.axis2 == axis2) || lines.iter().any(|l| l.area && l.axis2 == axis2);
                let near_zero = |r: Option<(f64, f64)>| r.map(|(lo, hi)| !(lo > 0.0 && (hi - lo) / hi < 0.2)).unwrap_or(true);
                p.zero = percent || bars_or_areas(false) || near_zero(p.r1);
                p.zero2 = percent || bars_or_areas(true) || near_zero(p.r2);
                p.lines = lines;
            }
        }
        p
    }

    fn cartesian(&mut self, area: Rect) {
        let c = self.c;
        let plan = self.plan();
        let horizontal = c.kind == ChartKind::Bar;
        let xy = c.kind.xy();
        let lab = c.size * 0.92;
        let muted = self.muted();
        let n = plan.labels.len().max(1);
        let vlen = if horizontal { area.width() } else { area.height() } - lab * 4.0;
        let neg = plan.r1.is_some_and(|(lo, _)| lo < 0.0);
        let s1 = if plan.percent { Scale::percent(neg, &c.y) } else { Scale::new(plan.r1.map(|r| r.0).unwrap_or(0.0), plan.r1.map(|r| r.1).unwrap_or(1.0), &c.y, vlen, plan.zero) };
        let s2 = plan.r2.map(|r| if plan.percent2 { Scale::percent(r.0 < 0.0, &c.y2) } else { Scale::new(r.0, r.1, &c.y2, vlen, plan.zero2) });
        let sx = plan.xr.map(|r| Scale::new(r.0, r.1, &c.x, if horizontal { area.height() } else { area.width() } - lab * 6.0, false));
        let axis_text = |b: &B, v: f64, s: &Scale, pct: bool| -> String {
            if pct {
                format!("{}\u{a0}%", plain(v, 0, false, b.c.number.point))
            } else if s.log {
                b.c.number.format(v, decimals_of(v).min(6))
            } else {
                b.c.number.format(v, s.decimals())
            }
        };
        let t1: Vec<(f64, String)> = s1.ticks().into_iter().map(|v| (v, axis_text(self, v, &s1, plan.percent))).collect();
        let t2: Vec<(f64, String)> = s2.as_ref().map(|s| s.ticks().into_iter().map(|v| (v, axis_text(self, v, s, plan.percent2))).collect()).unwrap_or_default();
        let tx: Vec<(f64, String)> = sx.as_ref().map(|s| s.ticks().into_iter().map(|v| (v, plain(v, s.decimals(), true, c.number.point))).collect()).unwrap_or_default();
        let w1 = t1.iter().map(|(_, s)| self.tw(s, lab, false)).fold(0.0, f64::max);
        let w2 = t2.iter().map(|(_, s)| self.tw(s, lab, false)).fold(0.0, f64::max);
        let title_h = c.size * 1.5;
        let labels_on = c.show_values || c.show_percent || c.show_category || c.show_series;
        let labels_out = labels_on && matches!(c.label_pos, LabelPos::Auto | LabelPos::Outside) && !plan.stacked;
        // Room round the plot for the labels and titles of the axes.
        let (left, right, top, bottom);
        let mut angle = 0.0;
        let mut every = 1usize;
        let mut cap = f64::INFINITY;
        if horizontal {
            let catw = plan.labels.iter().map(|s| self.tw(s, lab, false)).fold(0.0, f64::max).min(area.width() * 0.32);
            cap = catw;
            left = (if c.x.show { catw + 8.0 } else { 2.0 }) + if c.x.title.is_empty() { 0.0 } else { title_h };
            bottom = (if c.y.show { lab * 1.4 + 4.0 } else { 2.0 }) + if c.y.title.is_empty() { 0.0 } else { title_h };
            right = lab * 0.8 + if labels_out { lab * 3.6 } else { 0.0 };
            top = lab * 0.5;
        } else {
            left = (if c.y.show { w1 + 7.0 } else { 2.0 }) + if c.y.title.is_empty() { 0.0 } else { title_h };
            right = (if s2.is_some() && c.y2.show { w2 + 7.0 } else { lab * 0.9 }) + if s2.is_some() && !c.y2.title.is_empty() { title_h } else { 0.0 };
            top = lab * 0.7 + if labels_out { lab * 1.3 } else { 0.0 };
            let slot = ((area.x1 - right) - (area.x0 + left)).max(10.0) / n as f64;
            let widest = plan.labels.iter().map(|s| self.tw(s, lab, false)).fold(0.0, f64::max);
            if !xy {
                angle = c.x.angle.unwrap_or(if widest <= slot * 0.94 {
                    0.0
                } else if lab * 1.6 < slot {
                    45.0
                } else {
                    90.0
                });
                cap = (area.height() * 0.3).max(lab * 3.0);
                let need = if angle == 0.0 { widest * 1.08 + lab * 0.5 } else { lab * 1.35 / (angle as f64).to_radians().sin().max(0.2) };
                every = if c.x.every > 0 { c.x.every as usize } else { (need / slot).ceil().max(1.0) as usize };
            }
            let a = (angle as f64).to_radians();
            let lab_h = if xy || angle == 0.0 { lab * 1.35 } else { widest.min(cap) * a.sin() + lab * a.cos() + 2.0 };
            bottom = (if c.x.show { lab_h + 6.0 } else { 2.0 }) + if c.x.title.is_empty() { 0.0 } else { title_h };
        }
        let x0 = area.x0 + left;
        let x1 = (area.x1 - right).max(x0 + 10.0);
        let y0 = area.y0 + top;
        let y1 = (area.y1 - bottom).max(y0 + 10.0);
        let plot = Rect::new(x0, y0, x1, y1);
        if let Some(bg) = c.plot_bg {
            self.fill(plot.to_path(0.1), bg);
        }
        let vpos = |s: &Scale, v: f64| -> f64 {
            let t = s.frac(v);
            let t = if t.is_finite() { t } else { 0.0 };
            if horizontal {
                plot.x0 + t * plot.width()
            } else {
                plot.y1 - t * plot.height()
            }
        };
        let xpos = |v: f64| -> f64 {
            match &sx {
                Some(s) => {
                    let t = s.frac(v);
                    plot.x0 + if t.is_finite() { t } else { 0.0 } * plot.width()
                }
                None => plot.x0,
            }
        };
        let slot = |i: usize| -> (f64, f64) {
            let k = if c.x.reverse { n - 1 - i.min(n - 1) } else { i };
            let len = if horizontal { plot.height() } else { plot.width() } / n as f64;
            let a = if horizontal { plot.y0 } else { plot.x0 } + k as f64 * len;
            (a, a + len)
        };
        let across = |v: f64, along: f64| -> Point {
            if horizontal {
                Point::new(v, along)
            } else {
                Point::new(along, v)
            }
        };
        let s_of = |axis2: bool| if axis2 { s2.as_ref().unwrap_or(&s1) } else { &s1 };
        // Gridlines.
        let grid = c.grid_color;
        let fine = with_alpha(grid, 0.5);
        let gridline = |b: &mut B, v: f64, col: Rgba, w: f64| {
            if horizontal {
                b.seg(Point::new(v, plot.y0), Point::new(v, plot.y1), col, w);
            } else {
                b.seg(Point::new(plot.x0, v), Point::new(plot.x1, v), col, w);
            }
        };
        if c.y.minor_grid {
            for v in s1.minor_ticks() {
                gridline(self, vpos(&s1, v), fine, 0.5);
            }
        }
        if c.y.grid {
            for (v, _) in &t1 {
                gridline(self, vpos(&s1, *v), grid, 0.75);
            }
        }
        if let Some(s) = &s2 {
            if c.y2.grid {
                for (v, _) in &t2 {
                    gridline(self, vpos(s, *v), with_alpha(grid, 0.7), 0.75);
                }
            }
        }
        if c.x.grid || c.x.minor_grid {
            match &sx {
                Some(s) => {
                    if c.x.minor_grid {
                        for v in s.minor_ticks() {
                            let x = xpos(v);
                            self.seg(Point::new(x, plot.y0), Point::new(x, plot.y1), fine, 0.5);
                        }
                    }
                    if c.x.grid {
                        for (v, _) in &tx {
                            let x = xpos(*v);
                            self.seg(Point::new(x, plot.y0), Point::new(x, plot.y1), grid, 0.75);
                        }
                    }
                }
                None => {
                    let len = (if horizontal { plot.height() } else { plot.width() }) / n as f64;
                    for i in 0..=n {
                        let a = (if horizontal { plot.y0 } else { plot.x0 }) + i as f64 * len;
                        if horizontal {
                            self.seg(Point::new(plot.x0, a), Point::new(plot.x1, a), grid, 0.75);
                        } else {
                            self.seg(Point::new(a, plot.y0), Point::new(a, plot.y1), grid, 0.75);
                        }
                    }
                }
            }
        }
        // Where each value is drawn, for its error bar: series, category, the point, the value.
        let mut anchors: Vec<(usize, usize, Point, f64, bool)> = vec![];
        // Areas, at the back.
        for ls in plan.lines.iter().filter(|l| l.area) {
            let s = s_of(ls.axis2);
            let pts: Vec<Option<(Point, Point)>> = ls
                .pts
                .iter()
                .map(|q| {
                    q.map(|q| {
                        let (a, b) = slot(q.x as usize);
                        let along = (a + b) / 2.0;
                        (across(vpos(s, q.y), along), across(vpos(s, q.base), along))
                    })
                })
                .collect();
            for run in runs(&pts, c.missing == Missing::Connect) {
                let top_pts: Vec<Point> = run.iter().map(|(_, q)| q.0).collect();
                let base_pts: Vec<Point> = run.iter().rev().map(|(_, q)| q.1).collect();
                let mut path = line_path(&top_pts, c.line, horizontal);
                let back = line_path(&base_pts, c.line, horizontal);
                if let Some(first) = base_pts.first() {
                    path.line_to(*first);
                }
                for el in back.elements().iter().skip(1) {
                    path.push(*el);
                }
                path.close_path();
                self.fill(path.clone(), with_alpha(ls.color, c.fill_opacity.clamp(0.05, 1.0)));
                self.stroke(line_path(&top_pts, c.line, horizontal), ls.color, (c.line_w * 0.75).max(0.5), None);
                for (i, q) in &run {
                    self.marks.push(Mark { series: ls.series, point: *i, path: kurbo::Circle::new(q.0, 6.0).to_path(0.1) });
                }
            }
        }
        // Bars.
        let mut boxes: Vec<(Rect, BarSeg, bool)> = vec![];
        for bar in &plan.bars {
            let s = s_of(bar.axis2);
            let (a0, a1) = slot(bar.slot);
            let lanes = bar.lanes.max(1) as f64;
            let (gg, gb) = (plan.group_gap.max(0.0) / 100.0, c.bar_gap.max(0.0) / 100.0);
            let bw = (a1 - a0) / (lanes + (lanes - 1.0) * gb + gg);
            let lane = if c.x.reverse && horizontal { bar.lanes - 1 - bar.lane.min(bar.lanes - 1) } else { bar.lane };
            let s0 = a0 + bw * gg / 2.0 + lane as f64 * bw * (1.0 + gb);
            let v0 = if s.log && bar.v0 <= 0.0 { s.floor() } else { bar.v0 };
            let (p0, p1) = (vpos(s, v0), vpos(s, bar.v1));
            let r = if horizontal { Rect::new(p0.min(p1), s0, p0.max(p1), s0 + bw) } else { Rect::new(s0, p0.min(p1), s0 + bw, p0.max(p1)) };
            let outward = if horizontal { p1 >= p0 } else { p1 <= p0 };
            let rad = if bar.outer { c.bar_radius.max(0.0).min(bw / 2.0).min(if horizontal { r.width() } else { r.height() }) } else { 0.0 };
            let path = if rad > 0.05 {
                let radii = match (horizontal, outward) {
                    (false, true) => kurbo::RoundedRectRadii::new(rad, rad, 0.0, 0.0),
                    (false, false) => kurbo::RoundedRectRadii::new(0.0, 0.0, rad, rad),
                    (true, true) => kurbo::RoundedRectRadii::new(0.0, rad, rad, 0.0),
                    (true, false) => kurbo::RoundedRectRadii::new(rad, 0.0, 0.0, rad),
                };
                kurbo::RoundedRect::from_rect(r, radii).to_path(0.1)
            } else {
                r.to_path(0.1)
            };
            match c.series.get(bar.series).and_then(|s| s.symbol) {
                Some(sym) => {
                    self.fill(path.clone(), with_alpha(bar.color, 0.16));
                    self.symbols.push((path.clone(), sym, horizontal));
                }
                None => self.fill(path.clone(), bar.color),
            }
            self.marks.push(Mark { series: bar.series, point: bar.point, path });
            let end = if horizontal { Point::new(p1, s0 + bw / 2.0) } else { Point::new(s0 + bw / 2.0, p1) };
            anchors.push((bar.series, bar.point, end, bar.v1, bar.axis2));
            boxes.push((r, bar.clone(), outward));
        }
        // Waterfall: dotted lines from each bar's end to the next bar.
        if c.kind == ChartKind::Waterfall && c.connectors {
            let gg = plan.group_gap.max(0.0) / 100.0;
            for w in plan.links.windows(2) {
                let ((i, v), (j, _)) = (w[0], w[1]);
                if j != i + 1 {
                    continue;
                }
                let (a0, a1) = slot(i);
                let (b0, b1) = slot(j);
                let bw_a = (a1 - a0) / (1.0 + gg);
                let bw_b = (b1 - b0) / (1.0 + gg);
                let from = a0 + bw_a * gg / 2.0 + bw_a;
                let to = b0 + bw_b * gg / 2.0;
                let y = vpos(&s1, v);
                let mut p = BezPath::new();
                p.move_to(across(y, from.min(to)));
                p.line_to(across(y, from.max(to)));
                self.stroke(p, c.axis_color, 0.75, Some((2.0, 2.0)));
            }
        }
        // Box and whisker.
        for bx in &plan.boxes {
            let (a0, a1) = slot(bx.slot);
            let (w, cx) = ((a1 - a0) * 0.46, (a0 + a1) / 2.0);
            let col = self.scolor(bx.series);
            let y = |v: f64| vpos(&s1, v);
            let ink = c.ink;
            self.seg(Point::new(cx, y(bx.hi)), Point::new(cx, y(bx.q3)), ink, 1.0);
            self.seg(Point::new(cx, y(bx.q1)), Point::new(cx, y(bx.lo)), ink, 1.0);
            self.seg(Point::new(cx - w / 4.0, y(bx.hi)), Point::new(cx + w / 4.0, y(bx.hi)), ink, 1.0);
            self.seg(Point::new(cx - w / 4.0, y(bx.lo)), Point::new(cx + w / 4.0, y(bx.lo)), ink, 1.0);
            let r = Rect::new(cx - w / 2.0, y(bx.q3), cx + w / 2.0, y(bx.q1));
            let path = kurbo::RoundedRect::from_rect(r, c.bar_radius.min(w / 4.0)).to_path(0.1);
            self.fill(path.clone(), with_alpha(col, 0.88));
            self.stroke(path.clone(), darker(col, 0.25), 1.0, None);
            self.seg(Point::new(r.x0, y(bx.med)), Point::new(r.x1, y(bx.med)), ink_on(col), 1.6);
            if c.mean {
                let m = Point::new(cx, y(bx.mean));
                let k = (w * 0.12).clamp(2.5, 5.0);
                self.seg(m + Vec2::new(-k, -k), m + Vec2::new(k, k), ink_on(col), 1.3);
                self.seg(m + Vec2::new(-k, k), m + Vec2::new(k, -k), ink_on(col), 1.3);
            }
            for o in &bx.out {
                self.stroke(kurbo::Circle::new(Point::new(cx, y(*o)), 2.6).to_path(0.05), col, 1.2, None);
            }
            self.marks.push(Mark { series: bx.series, point: 0, path });
        }
        // Stock candles.
        for cd in &plan.candles {
            let (a0, a1) = slot(cd.slot);
            let cx = (a0 + a1) / 2.0;
            let w = (a1 - a0) / (1.0 + plan.group_gap.max(0.0) / 100.0);
            let up = cd.close >= cd.open.unwrap_or(cd.close);
            let col = if up { c.up } else { c.down };
            let y = |v: f64| vpos(&s1, v);
            self.seg(Point::new(cx, y(cd.high)), Point::new(cx, y(cd.low)), col, 1.2);
            match cd.open {
                Some(o) => {
                    let r = Rect::new(cx - w / 2.0, y(o).min(y(cd.close)), cx + w / 2.0, y(o).max(y(cd.close)).max(y(o).min(y(cd.close)) + 1.0));
                    let path = r.to_path(0.1);
                    self.fill(path.clone(), col);
                    self.marks.push(Mark { series: 3, point: cd.slot, path });
                }
                None => {
                    self.seg(Point::new(cx, y(cd.close)), Point::new(cx + w / 2.0, y(cd.close)), col, 1.5);
                    self.marks.push(Mark { series: 2, point: cd.slot, path: Rect::new(cx - 3.0, y(cd.high), cx + 3.0, y(cd.low)).to_path(0.1) });
                }
            }
        }
        // Lines, bubbles and scatter points.
        let max_size = plan.lines.iter().filter(|l| l.bubbles).flat_map(|l| l.pts.iter().flatten().map(|q| q.size)).fold(0.0, f64::max);
        let mut point_labels: Vec<(usize, usize, Point, f64, Option<f64>, Rgba)> = vec![];
        for ls in plan.lines.iter().filter(|l| !l.area) {
            let s = s_of(ls.axis2);
            let pts: Vec<Option<Point>> = ls
                .pts
                .iter()
                .map(|q| {
                    q.map(|q| {
                        let along = if xy {
                            xpos(q.x)
                        } else {
                            let (a, b) = slot(q.x as usize);
                            (a + b) / 2.0
                        };
                        across(vpos(s, q.y), along)
                    })
                })
                .collect();
            if ls.bubbles {
                let biggest = plot.width().min(plot.height()) * 0.11 * c.bubble_scale.clamp(0.2, 3.0);
                for (i, (q, p)) in ls.pts.iter().zip(&pts).enumerate() {
                    let (Some(q), Some(p)) = (q, p) else { continue };
                    let r = if max_size > 0.0 { (q.size / max_size).sqrt() * biggest } else { biggest * 0.5 }.max(1.5);
                    let path = kurbo::Circle::new(*p, r).to_path(0.05);
                    self.fill(path.clone(), with_alpha(ls.color, c.fill_opacity.clamp(0.05, 1.0)));
                    self.stroke(path.clone(), ls.color, 1.0, None);
                    self.marks.push(Mark { series: ls.series, point: i, path });
                    point_labels.push((ls.series, i, *p, q.value, q.share, ls.color));
                }
                continue;
            }
            let joined = !xy || c.join;
            if joined {
                for run in runs(&pts, c.missing == Missing::Connect) {
                    let ps: Vec<Point> = if xy {
                        let mut v: Vec<(f64, Point)> = run.iter().map(|(i, p)| (ls.pts[*i].map(|q| q.x).unwrap_or(0.0), *p)).collect();
                        v.sort_by(|a, b| a.0.total_cmp(&b.0));
                        v.into_iter().map(|x| x.1).collect()
                    } else {
                        run.iter().map(|(_, p)| *p).collect()
                    };
                    let lw = if ls.pareto { 1.8 } else { c.line_w };
                    let lp = line_path(&ps, if ls.pareto { LineKind::Straight } else { c.line }, horizontal);
                    match c.series.get(ls.series) {
                        Some(sr) if !ls.pareto => {
                            let (dash, a0, a1) = (sr.dash.clone(), sr.arrow_start, sr.arrow_end);
                            self.dashed(lp, ls.color, lw, &dash);
                            self.line_ends(&ps, a0, a1, ls.color, lw);
                        }
                        _ => self.stroke(lp, ls.color, lw, None),
                    }
                }
            }
            let marker = if ls.pareto {
                Marker::Circle
            } else if xy && c.marker == Marker::None {
                Marker::Circle
            } else {
                c.marker
            };
            let msize = if ls.pareto { 4.5 } else { c.marker_size.max(2.0) };
            for (i, p) in pts.iter().enumerate() {
                let Some(p) = p else { continue };
                if marker != Marker::None {
                    let m = marker_path(marker, *p, msize);
                    self.fill(m.clone(), ls.color);
                    self.stroke(m, Rgba::WHITE, 0.8, None);
                }
                self.marks.push(Mark { series: ls.series, point: i, path: kurbo::Circle::new(*p, (msize / 2.0).max(5.0)).to_path(0.1) });
                if let Some(q) = ls.pts[i] {
                    anchors.push((ls.series, i, *p, q.y, ls.axis2));
                    if !ls.pareto {
                        point_labels.push((ls.series, i, *p, q.value, q.share, ls.color));
                    }
                }
            }
        }
        // Trend lines.
        for (si, ser) in c.series.iter().enumerate() {
            if ser.trend == TrendKind::None || matches!(c.kind, ChartKind::Waterfall | ChartKind::Histogram | ChartKind::BoxPlot | ChartKind::Stock) || horizontal {
                continue;
            }
            let s = s_of(ser.axis2);
            let xs_of = |i: usize| -> f64 {
                if xy {
                    c.categories.get(i).and_then(|t| parse_number(t)).unwrap_or(i as f64 + 1.0)
                } else {
                    i as f64 + 1.0
                }
            };
            let along = |x: f64| -> f64 {
                if xy {
                    xpos(x)
                } else {
                    let len = plot.width() / n as f64;
                    let k = if c.x.reverse { n as f64 - x } else { x - 1.0 };
                    plot.x0 + (k + 0.5) * len
                }
            };
            let mut pts: Vec<(f64, f64)> = (0..c.rows()).filter_map(|i| c.value(si, i).map(|v| (xs_of(i), v))).collect();
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            if pts.len() < 2 {
                continue;
            }
            let col = darker(self.scolor(si), 0.2);
            let inside = |v: f64| -> bool {
                let t = s.frac(v);
                t.is_finite() && (-0.001..=1.001).contains(&t)
            };
            if ser.trend == TrendKind::Moving {
                let per = (ser.trend_n.max(2) as usize).min(pts.len());
                let mut path = BezPath::new();
                for k in per - 1..pts.len() {
                    let avg = pts[k + 1 - per..=k].iter().map(|p| p.1).sum::<f64>() / per as f64;
                    let q = Point::new(along(pts[k].0), vpos(s, avg));
                    if k + 1 == per {
                        path.move_to(q);
                    } else {
                        path.line_to(q);
                    }
                }
                self.stroke(path, col, 1.5, Some((5.0, 3.0)));
                continue;
            }
            let mut path = BezPath::new();
            let mut open = false;
            let mut last = None;
            let Some(f) = fit(ser.trend, ser.trend_n, &pts) else { continue };
            let (xa, xb) = (pts[0].0, pts[pts.len() - 1].0);
            let steps = if ser.trend == TrendKind::Linear { 1 } else { 60 };
            for k in 0..=steps {
                let x = xa + (xb - xa) * k as f64 / steps as f64;
                let y = f.eval(x);
                if !y.is_finite() || !inside(y) {
                    open = false;
                    continue;
                }
                let q = Point::new(along(x), vpos(s, y));
                if open {
                    path.line_to(q);
                } else {
                    path.move_to(q);
                    open = true;
                }
                last = Some(q);
            }
            self.stroke(path, col, 1.5, Some((5.0, 3.0)));
            if let (Some(q), true) = (last, ser.trend_eq || ser.trend_r2) {
                let mut lines = vec![];
                if ser.trend_eq {
                    lines.push(f.equation(c.number.point));
                }
                if ser.trend_r2 {
                    lines.push(format!("R² = {}", plain(f.r2, 4, false, c.number.point)));
                }
                let size = lab * 0.92;
                let wmax = lines.iter().map(|l| self.tw(l, size, false)).fold(0.0, f64::max);
                let x = (q.x - wmax).max(plot.x0 + 2.0);
                for (k, l) in lines.iter().enumerate() {
                    self.ptext(Part::Values, l, Point::new(x, q.y - size * 0.8 - (lines.len() - 1 - k) as f64 * size * 1.25), size, col, false, 0.0, 0.0);
                }
            }
        }
        // Error bars.
        for (si, ser) in c.series.iter().enumerate() {
            if ser.errors == ErrKind::None {
                continue;
            }
            let vals: Vec<f64> = ser.values.iter().flatten().copied().collect();
            let m = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
            let sd = (vals.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (vals.len().max(2) - 1) as f64).sqrt();
            let se = sd / (vals.len().max(1) as f64).sqrt();
            for (s, _i, p, v, axis2) in anchors.iter().filter(|a| a.0 == si) {
                let e = match ser.errors {
                    ErrKind::Fixed => ser.err_value.abs(),
                    ErrKind::Percent => v.abs() * ser.err_value.abs() / 100.0,
                    ErrKind::StdDev => ser.err_value.abs().max(0.1) * sd,
                    ErrKind::StdErr => se,
                    ErrKind::None => 0.0,
                };
                let _ = s;
                let sc = s_of(*axis2);
                let (a, b) = (vpos(sc, v - e), vpos(sc, v + e));
                let col = c.ink;
                let cap = 3.5;
                if horizontal {
                    self.seg(Point::new(a, p.y), Point::new(b, p.y), col, 1.0);
                    self.seg(Point::new(a, p.y - cap), Point::new(a, p.y + cap), col, 1.0);
                    self.seg(Point::new(b, p.y - cap), Point::new(b, p.y + cap), col, 1.0);
                } else {
                    self.seg(Point::new(p.x, a), Point::new(p.x, b), col, 1.0);
                    self.seg(Point::new(p.x - cap, a), Point::new(p.x + cap, a), col, 1.0);
                    self.seg(Point::new(p.x - cap, b), Point::new(p.x + cap, b), col, 1.0);
                }
            }
        }
        // The axes' lines and tick marks.
        let axc = c.axis_color;
        let base_v = if !s1.log && s1.lo < 0.0 && s1.hi > 0.0 { vpos(&s1, 0.0) } else { vpos(&s1, s1.floor()) };
        let base_v = if xy { if horizontal { plot.x0 } else { plot.y1 } } else { base_v };
        if c.x.line {
            if horizontal {
                self.seg(Point::new(base_v, plot.y0), Point::new(base_v, plot.y1), axc, 1.0);
            } else {
                self.seg(Point::new(plot.x0, base_v), Point::new(plot.x1, base_v), axc, 1.0);
            }
        }
        if c.y.line {
            if horizontal {
                self.seg(Point::new(plot.x0, plot.y1), Point::new(plot.x1, plot.y1), axc, 1.0);
            } else {
                self.seg(Point::new(plot.x0, plot.y0), Point::new(plot.x0, plot.y1), axc, 1.0);
            }
        }
        if s2.is_some() && c.y2.line {
            self.seg(Point::new(plot.x1, plot.y0), Point::new(plot.x1, plot.y1), axc, 1.0);
        }
        let tick = |t: Ticks| -> (f64, f64) {
            match t {
                Ticks::None => (0.0, 0.0),
                Ticks::Outside => (0.0, 4.0),
                Ticks::Inside => (-4.0, 0.0),
                Ticks::Cross => (-3.0, 3.0),
            }
        };
        let (ti, to) = tick(c.x.ticks);
        if ti != to {
            if let Some(s) = &sx {
                for (v, _) in &tx {
                    let x = xpos(*v);
                    self.seg(Point::new(x, plot.y1 - to), Point::new(x, plot.y1 - ti), axc, 1.0);
                    let _ = s;
                }
            } else {
                let len = (if horizontal { plot.height() } else { plot.width() }) / n as f64;
                for i in 0..=n {
                    let a = (if horizontal { plot.y0 } else { plot.x0 }) + i as f64 * len;
                    if horizontal {
                        self.seg(Point::new(base_v - to, a), Point::new(base_v - ti, a), axc, 1.0);
                    } else {
                        self.seg(Point::new(a, base_v + ti), Point::new(a, base_v + to), axc, 1.0);
                    }
                }
            }
        }
        let (vi, vo) = tick(c.y.ticks);
        if vi != vo {
            for (v, _) in &t1 {
                let p = vpos(&s1, *v);
                if horizontal {
                    self.seg(Point::new(p, plot.y1 + vi), Point::new(p, plot.y1 + vo), axc, 1.0);
                } else {
                    self.seg(Point::new(plot.x0 - vo, p), Point::new(plot.x0 - vi, p), axc, 1.0);
                }
            }
        }
        // The labels of the axes.
        if c.y.show {
            for (v, s) in &t1 {
                let p = vpos(&s1, *v);
                if horizontal {
                    self.ptext(Part::YLabels, s, Point::new(p, plot.y1 + 5.0 + lab * 0.95), lab, muted, false, 0.5, 0.0);
                } else {
                    self.ptext(Part::YLabels, s, Point::new(plot.x0 - 6.0, base(p, lab)), lab, muted, false, 1.0, 0.0);
                }
            }
        }
        if let Some(sc) = &s2 {
            if c.y2.show {
                for (v, s) in &t2 {
                    self.ptext(Part::YLabels, s, Point::new(plot.x1 + 6.0, base(vpos(sc, *v), lab)), lab, muted, false, 0.0, 0.0);
                }
            }
        }
        if c.x.show {
            if xy {
                for (v, s) in &tx {
                    self.ptext(Part::XLabels, s, Point::new(xpos(*v), plot.y1 + 5.0 + lab * 0.95), lab, muted, false, 0.5, 0.0);
                }
            } else {
                for (i, l) in plan.labels.iter().enumerate() {
                    if every > 1 && i % every != 0 {
                        continue;
                    }
                    let (a, b) = slot(i);
                    let mid = (a + b) / 2.0;
                    if horizontal {
                        let t = self.fit_text(l, lab, cap);
                        self.ptext(Part::XLabels, &t, Point::new(plot.x0 - 7.0, base(mid, lab)), lab, muted, false, 1.0, 0.0);
                    } else if angle == 0.0 {
                        self.ptext(Part::XLabels, l, Point::new(mid, plot.y1 + 5.0 + lab * 0.95), lab, muted, false, 0.5, 0.0);
                    } else {
                        let t = self.fit_text(l, lab, cap);
                        let ar = (angle as f64).to_radians();
                        self.ptext(Part::XLabels, &t, Point::new(mid + lab * 0.35 * ar.sin(), plot.y1 + 5.0 + lab * 0.35 * ar.cos()), lab, muted, false, 1.0, -ar);
                    }
                }
            }
        }
        // The axes' titles.
        let tsize = c.size * 0.95;
        if !c.x.title.is_empty() {
            if horizontal {
                self.ptext(Part::XTitle, &c.x.title, Point::new(area.x0 + tsize * 0.75 + tsize * 0.35, plot.center().y), tsize, muted, false, 0.5, -FRAC_PI_2);
            } else {
                self.ptext(Part::XTitle, &c.x.title, Point::new(plot.center().x, area.y1 - tsize * 0.3), tsize, muted, false, 0.5, 0.0);
            }
        }
        if !c.y.title.is_empty() {
            if horizontal {
                self.ptext(Part::YTitle, &c.y.title, Point::new(plot.center().x, area.y1 - tsize * 0.3), tsize, muted, false, 0.5, 0.0);
            } else {
                self.ptext(Part::YTitle, &c.y.title, Point::new(area.x0 + tsize * 0.75 + tsize * 0.35, plot.center().y), tsize, muted, false, 0.5, -FRAC_PI_2);
            }
        }
        if s2.is_some() && !c.y2.title.is_empty() {
            self.ptext(Part::YTitle, &c.y2.title, Point::new(area.x1 - tsize * 0.75 - tsize * 0.35, plot.center().y), tsize, muted, false, 0.5, FRAC_PI_2);
        }
        // Data labels.
        if labels_on {
            for (r, bar, outward) in &boxes {
                let t = self.label_text(bar.series, bar.point, bar.value, bar.share);
                if t.is_empty() {
                    continue;
                }
                let tw = self.tw(&t, lab, false);
                let pos = match c.label_pos {
                    LabelPos::Auto => {
                        if plan.stacked {
                            LabelPos::Center
                        } else {
                            LabelPos::Outside
                        }
                    }
                    p => p,
                };
                let len = if horizontal { r.width() } else { r.height() };
                let fits = if horizontal { tw + 6.0 <= len && lab * 1.1 <= r.height() } else { lab * 1.3 <= len && tw <= r.width() + 4.0 };
                let pos = if pos != LabelPos::Outside && !fits { LabelPos::Outside } else { pos };
                let col = if pos == LabelPos::Outside { c.ink } else { ink_on(bar.color) };
                if horizontal {
                    let (x, align) = match (pos, *outward) {
                        (LabelPos::Outside, true) => (r.x1 + 4.0, 0.0),
                        (LabelPos::Outside, false) => (r.x0 - 4.0, 1.0),
                        (LabelPos::InsideEnd, true) => (r.x1 - 4.0, 1.0),
                        (LabelPos::InsideEnd, false) => (r.x0 + 4.0, 0.0),
                        (LabelPos::InsideBase, true) => (r.x0 + 4.0, 0.0),
                        (LabelPos::InsideBase, false) => (r.x1 - 4.0, 1.0),
                        _ => (r.center().x, 0.5),
                    };
                    self.ptext(Part::Values, &t, Point::new(x, base(r.center().y, lab)), lab, col, false, align, 0.0);
                } else {
                    let y = match (pos, *outward) {
                        (LabelPos::Outside, true) => r.y0 - 4.0,
                        (LabelPos::Outside, false) => r.y1 + lab + 2.0,
                        (LabelPos::InsideEnd, true) => r.y0 + lab + 3.0,
                        (LabelPos::InsideEnd, false) => r.y1 - 4.0,
                        (LabelPos::InsideBase, true) => r.y1 - 4.0,
                        (LabelPos::InsideBase, false) => r.y0 + lab + 3.0,
                        _ => base(r.center().y, lab),
                    };
                    self.ptext(Part::Values, &t, Point::new(r.center().x, y), lab, col, false, 0.5, 0.0);
                }
            }
            for (s, i, p, v, share, col) in point_labels {
                let t = self.label_text(s, i, v, share);
                if t.is_empty() {
                    continue;
                }
                let r = (c.marker_size / 2.0).max(3.0);
                let (at, align) = match c.label_pos {
                    LabelPos::Center => (Point::new(p.x, base(p.y, lab)), 0.5),
                    LabelPos::InsideBase => (Point::new(p.x, p.y + r + lab + 1.0), 0.5),
                    LabelPos::InsideEnd => (Point::new(p.x + r + 3.0, base(p.y, lab)), 0.0),
                    _ => (Point::new(p.x, p.y - r - 4.0), 0.5),
                };
                let colr = if c.label_pos == LabelPos::Center && c.kind == ChartKind::Bubble { ink_on(col) } else { c.ink };
                self.ptext(Part::Values, &t, at, lab, colr, false, align, 0.0);
            }
        }
    }

    // -- Pie and donut

    fn pie_label(&self, s: usize, i: usize, v: f64, total: f64) -> Vec<String> {
        let c = self.c;
        let mut out = vec![];
        if c.show_series {
            if let Some(x) = c.series.get(s) {
                out.push(x.name.clone());
            }
        }
        if c.show_category {
            out.push(c.category(i));
        }
        let mut l = vec![];
        if c.show_values {
            l.push(self.fmt(v));
        }
        if c.show_percent && total > 0.0 {
            l.push(self.pct(v / total * 100.0));
        }
        if !l.is_empty() {
            out.push(l.join(" · "));
        }
        out
    }
    fn pie(&mut self, area: Rect, donut: bool) {
        let c = self.c;
        let n = c.rows();
        let rings: Vec<usize> = if donut { (0..c.series.len()).filter(|s| (0..n).any(|i| c.value(*s, i).is_some_and(|v| v > 0.0))).collect() } else { vec![0] };
        let values = |s: usize| -> Vec<(usize, f64)> { (0..n).filter_map(|i| c.value(s, i).filter(|v| *v > 0.0).map(|v| (i, v))).collect() };
        let first = rings.first().map(|s| values(*s)).unwrap_or_default();
        let lab = c.size * 0.92;
        let muted = self.muted();
        if first.is_empty() {
            self.text("Un circular necesita valores positivos", Point::new(area.center().x, base(area.center().y, lab)), lab, muted, false, 0.5, 0.0);
            return;
        }
        let labels_on = c.show_values || c.show_percent || c.show_category || c.show_series;
        let total0: f64 = first.iter().map(|x| x.1).sum();
        // Which labels of the outer ring go outside, and how wide they are.
        let outside: Vec<bool> = first
            .iter()
            .map(|(_, v)| {
                labels_on
                    && match c.label_pos {
                        LabelPos::Outside => true,
                        LabelPos::Auto => v / total0 * TAU < 0.42,
                        _ => false,
                    }
            })
            .collect();
        let widest_out = first
            .iter()
            .zip(&outside)
            .filter(|(_, o)| **o)
            .map(|((i, v), _)| self.pie_label(rings[0], *i, *v, total0).iter().map(|l| self.tw(l, lab, false)).fold(0.0, f64::max))
            .fold(0.0, f64::max);
        let any_out = outside.iter().any(|x| *x);
        let mut r = area.width().min(area.height()) / 2.0 - 2.0;
        if any_out {
            r = r.min(area.height() / 2.0 - lab * 1.8).min(area.width() / 2.0 - widest_out - lab * 2.4);
        }
        let r = r.max(area.width().min(area.height()) * 0.18);
        let pulled_any = c.pulled.iter().any(|x| *x);
        let explode = c.explode.clamp(0.0, 0.5);
        let r = r / (1.0 + explode + if pulled_any { 0.08 } else { 0.0 });
        let center = area.center();
        let inner = if donut { r * c.hole.clamp(0.1, 0.92) } else { 0.0 };
        let thick = (r - inner) / rings.len().max(1) as f64;
        let start = -FRAC_PI_2 + c.start_angle.to_radians();
        let dir = if c.clockwise { 1.0 } else { -1.0 };
        let mut outer_labels: Vec<(f64, Point, Vec<String>)> = vec![];
        for (k, &s) in rings.iter().enumerate() {
            let r_out = r - k as f64 * thick;
            let r_in = if donut { (r_out - thick).max(inner) } else { 0.0 };
            let vals = values(s);
            let total: f64 = vals.iter().map(|x| x.1).sum();
            if total <= 0.0 {
                continue;
            }
            let mut a = start;
            for (j, (i, v)) in vals.iter().enumerate() {
                let sweep = v / total * TAU;
                let (a0, a1) = if dir > 0.0 { (a, a + sweep) } else { (a - sweep, a) };
                a += dir * sweep;
                let mid = (a0 + a1) / 2.0;
                let off = (explode + if c.pulled.get(*i).copied().unwrap_or(false) { 0.08 } else { 0.0 }) * r;
                let ctr = center + unit(mid) * off;
                let path = if sweep >= TAU - 1e-6 {
                    if r_in > 0.0 {
                        // A whole ring: the inner circle is its hole (filled even-odd).
                        let mut p = kurbo::Circle::new(ctr, r_out).to_path(0.05);
                        for el in kurbo::Circle::new(ctr, r_in).to_path(0.05).elements() {
                            p.push(*el);
                        }
                        p
                    } else {
                        kurbo::Circle::new(ctr, r_out).to_path(0.05)
                    }
                } else {
                    kurbo::CircleSegment::new(ctr, r_out, r_in, a0, a1 - a0).to_path(0.05)
                };
                let col = self.pcolor(*i);
                match self.c.series.get(s).and_then(|x| x.symbol) {
                    Some(sym) => {
                        self.fill(path.clone(), with_alpha(col, 0.2));
                        self.symbols.push((path.clone(), sym, false));
                    }
                    None => self.fill(path.clone(), col),
                }
                self.stroke(path.clone(), Rgba::WHITE, 1.0, None);
                self.marks.push(Mark { series: s, point: *i, path });
                if !labels_on {
                    continue;
                }
                let lines = self.pie_label(s, *i, *v, total);
                if lines.is_empty() {
                    continue;
                }
                if k == 0 && outside.get(j).copied().unwrap_or(false) {
                    outer_labels.push((mid, ctr + unit(mid) * r_out, lines));
                } else {
                    let rr = if donut || rings.len() > 1 { (r_out + r_in) / 2.0 } else { r_out * 0.64 };
                    let p = ctr + unit(mid) * rr;
                    let lh = lab * 1.2;
                    let y0 = p.y - (lines.len() as f64 - 1.0) * lh / 2.0;
                    for (m, l) in lines.iter().enumerate() {
                        self.ptext(Part::Values, l, Point::new(p.x, base(y0 + m as f64 * lh, lab)), lab, ink_on(col), false, 0.5, 0.0);
                    }
                }
            }
        }
        // Labels outside, each side in order and apart, with lines to their slices.
        let lh = lab * 1.2;
        for right in [true, false] {
            let mut side: Vec<(f64, f64, Point, Vec<String>)> = outer_labels.iter().filter(|(m, _, _)| (m.cos() >= 0.0) == right).map(|(m, e, l)| (center.y + m.sin() * (r + lab * 0.9), *m, *e, l.clone())).collect();
            side.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut last = f64::NEG_INFINITY;
            for it in side.iter_mut() {
                let h = it.3.len() as f64 * lh;
                let top = it.0 - h / 2.0;
                if top < last {
                    it.0 += last - top;
                }
                last = it.0 + h / 2.0 + 2.0;
            }
            // Pushed past the bottom: back up.
            let mut floor = area.y1;
            for it in side.iter_mut().rev() {
                let h = it.3.len() as f64 * lh;
                if it.0 + h / 2.0 > floor {
                    it.0 = floor - h / 2.0;
                }
                floor = it.0 - h / 2.0 - 2.0;
            }
            for (y, m, edge, lines) in side {
                let reach = r * (1.0 + explode) + lab * 1.4;
                let x_text = center.x + if right { reach } else { -reach };
                if c.leader {
                    let bend = Point::new(center.x + m.cos() * (r * (1.0 + explode) + lab * 0.6), y);
                    let mut p = BezPath::new();
                    p.move_to(edge);
                    p.line_to(bend);
                    p.line_to(Point::new(x_text + if right { -3.0 } else { 3.0 }, y));
                    self.stroke(p, muted, 0.75, None);
                }
                let y0 = y - (lines.len() as f64 - 1.0) * lh / 2.0;
                for (k, l) in lines.iter().enumerate() {
                    self.ptext(Part::Values, l, Point::new(x_text, base(y0 + k as f64 * lh, lab)), lab, c.ink, false, if right { 0.0 } else { 1.0 }, 0.0);
                }
            }
        }
        if donut && c.hole_total && rings.len() == 1 && inner > lab * 3.0 {
            let t = self.fmt(total0);
            let size = (inner * 0.42).min(c.size * 2.4);
            self.ptext(Part::Values, &t, Point::new(center.x, center.y + size * 0.3), size, c.ink, true, 0.5, 0.0);
            self.ptext(Part::Values, "Total", Point::new(center.x, center.y + size * 0.3 + lab * 1.3), lab, muted, false, 0.5, 0.0);
        }
    }

    // -- Radar

    fn radar(&mut self, area: Rect) {
        let c = self.c;
        let n = c.rows();
        let lab = c.size * 0.92;
        let muted = self.muted();
        if n < 3 {
            self.text("Un gráfico radial necesita tres categorías o más", Point::new(area.center().x, base(area.center().y, lab)), lab, muted, false, 0.5, 0.0);
            return;
        }
        let widest = (0..n).map(|i| self.tw(&c.category(i), lab, false)).fold(0.0, f64::max).min(area.width() * 0.25);
        let r = (area.width() / 2.0 - widest - 10.0).min(area.height() / 2.0 - lab * 1.6).max(20.0);
        let ctr = area.center();
        let mut range = None;
        for s in 0..c.series.len() {
            for i in 0..n {
                if let Some(v) = c.value(s, i) {
                    grow(&mut range, v);
                }
            }
        }
        let (lo, hi) = range.unwrap_or((0.0, 1.0));
        let sc = Scale::new(lo.min(0.0), hi, &Axis { log: false, ..c.y.clone() }, r, true);
        let dir = if c.x.reverse { -1.0 } else { 1.0 };
        let ang = |i: usize| -FRAC_PI_2 + dir * i as f64 * TAU / n as f64;
        let at = |i: usize, v: f64| ctr + unit(ang(i)) * (sc.frac(v).clamp(0.0, 1.1) * r);
        let grid = c.grid_color;
        if c.y.grid {
            for t in sc.ticks() {
                let rr = sc.frac(t) * r;
                if rr <= 0.5 {
                    continue;
                }
                let path = if c.radar_round { kurbo::Circle::new(ctr, rr).to_path(0.1) } else { polygon(&(0..n).map(|i| ctr + unit(ang(i)) * rr).collect::<Vec<_>>()) };
                self.stroke(path, grid, 0.75, None);
            }
        }
        if c.x.grid || c.x.line {
            for i in 0..n {
                self.seg(ctr, ctr + unit(ang(i)) * r, grid, 0.75);
            }
        }
        if c.y.show {
            for t in sc.ticks() {
                let p = ctr + unit(ang(0)) * (sc.frac(t) * r);
                let s = c.number.format(t, sc.decimals());
                self.ptext(Part::YLabels, &s, Point::new(p.x + 4.0, base(p.y, lab * 0.85)), lab * 0.85, muted, false, 0.0, 0.0);
            }
        }
        if c.x.show {
            for i in 0..n {
                let a = ang(i);
                let p = ctr + unit(a) * (r + 8.0);
                let align = if a.cos() > 0.25 {
                    0.0
                } else if a.cos() < -0.25 {
                    1.0
                } else {
                    0.5
                };
                let y = p.y + a.sin() * lab * 0.5;
                let t = self.fit_text(&c.category(i), lab, widest + 2.0);
                self.ptext(Part::XLabels, &t, Point::new(p.x, base(y, lab)), lab, c.ink, false, align, 0.0);
            }
        }
        for s in 0..c.series.len() {
            let col = self.scolor(s);
            let pts: Vec<Point> = (0..n).map(|i| at(i, c.value(s, i).unwrap_or(sc.lo))).collect();
            let path = polygon(&pts);
            if c.radar_fill {
                self.fill(path.clone(), with_alpha(col, (c.fill_opacity * 0.45).clamp(0.05, 1.0)));
            }
            self.stroke(path.clone(), col, c.line_w, None);
            for (i, p) in pts.iter().enumerate() {
                if c.marker != Marker::None {
                    self.fill(marker_path(c.marker, *p, c.marker_size * 0.85), col);
                }
                self.marks.push(Mark { series: s, point: i, path: kurbo::Circle::new(*p, 6.0).to_path(0.1) });
                if c.show_values || c.show_category || c.show_series {
                    if let Some(v) = c.value(s, i) {
                        let t = self.label_text(s, i, v, None);
                        self.ptext(Part::Values, &t, Point::new(p.x, p.y - 5.0), lab * 0.9, c.ink, false, 0.5, 0.0);
                    }
                }
            }
        }
    }

    // -- Funnel

    fn funnel(&mut self, area: Rect) {
        let c = self.c;
        let n = c.rows();
        let lab = c.size * 0.92;
        let vals: Vec<f64> = (0..n).map(|i| c.value(0, i).unwrap_or(0.0).abs()).collect();
        let max = vals.iter().cloned().fold(0.0, f64::max);
        if max <= 0.0 || n == 0 {
            return;
        }
        let catw = if c.x.show { (0..n).map(|i| self.tw(&c.category(i), lab, false)).fold(0.0, f64::max).min(area.width() * 0.3) } else { 0.0 };
        let plot = Rect::new(area.x0 + if c.x.show { catw + 10.0 } else { 0.0 }, area.y0, area.x1, area.y1);
        let h = plot.height() / n as f64;
        let gg = c.group_gap.max(0.0) / 100.0;
        let gap = (h * gg / (1.0 + gg)).min(h * 0.6);
        let first = vals.first().copied().unwrap_or(0.0);
        for (i, v) in vals.iter().enumerate() {
            let w = (v / max * plot.width()).max(1.0);
            let r = Rect::new(plot.center().x - w / 2.0, plot.y0 + i as f64 * h + gap / 2.0, plot.center().x + w / 2.0, plot.y0 + (i + 1) as f64 * h - gap / 2.0);
            let col = if c.vary { self.pcolor(i) } else { self.scolor(0) };
            let path = kurbo::RoundedRect::from_rect(r, c.bar_radius.min(r.height() / 2.0)).to_path(0.1);
            self.fill(path.clone(), col);
            self.marks.push(Mark { series: 0, point: i, path });
            let share = (first > 0.0).then(|| v / first * 100.0);
            let t = self.label_text(0, i, *v, share);
            if !t.is_empty() {
                let tw = self.tw(&t, lab, false);
                if tw + 8.0 <= r.width() {
                    self.ptext(Part::Values, &t, Point::new(r.center().x, base(r.center().y, lab)), lab, ink_on(col), false, 0.5, 0.0);
                } else {
                    self.ptext(Part::Values, &t, Point::new(r.x1 + 5.0, base(r.center().y, lab)), lab, c.ink, false, 0.0, 0.0);
                }
            }
            if c.x.show {
                let t = self.fit_text(&c.category(i), lab, catw);
                let m = self.muted();
                self.ptext(Part::XLabels, &t, Point::new(plot.x0 - 8.0, base(r.center().y, lab)), lab, m, false, 1.0, 0.0);
            }
        }
    }

    // -- Treemap

    fn treemap(&mut self, area: Rect) {
        let c = self.c;
        let n = c.rows();
        let lab = c.size * 0.92;
        let mut items: Vec<(usize, f64)> = (0..n).filter_map(|i| c.value(0, i).filter(|v| *v > 0.0).map(|v| (i, v))).collect();
        items.sort_by(|a, b| b.1.total_cmp(&a.1));
        let total: f64 = items.iter().map(|x| x.1).sum();
        for (i, r) in squarify(&items, area) {
            let rr = Rect::new(r.x0 + 1.0, r.y0 + 1.0, (r.x1 - 1.0).max(r.x0 + 1.5), (r.y1 - 1.0).max(r.y0 + 1.5));
            let col = self.pcolor(i);
            let path = kurbo::RoundedRect::from_rect(rr, c.bar_radius.min(rr.width().min(rr.height()) / 4.0)).to_path(0.1);
            self.fill(path.clone(), col);
            self.marks.push(Mark { series: 0, point: i, path });
            if rr.width() > lab * 3.0 && rr.height() > lab * 1.6 {
                let ink = ink_on(col);
                let name = self.fit_text(&c.category(i), lab, rr.width() - 10.0);
                self.ptext(Part::XLabels, &name, Point::new(rr.x0 + 5.0, rr.y0 + 4.0 + lab), lab, ink, true, 0.0, 0.0);
                if rr.height() > lab * 3.0 {
                    let v = c.value(0, i).unwrap_or(0.0);
                    let mut parts = vec![];
                    if c.show_values {
                        parts.push(self.fmt(v));
                    }
                    if c.show_percent && total > 0.0 {
                        parts.push(self.pct(v / total * 100.0));
                    }
                    let t = self.fit_text(&parts.join(" · "), lab, rr.width() - 10.0);
                    self.ptext(Part::Values, &t, Point::new(rr.x0 + 5.0, rr.y0 + 4.0 + lab * 2.25), lab, with_alpha(ink, 0.85), false, 0.0, 0.0);
                }
            }
        }
    }
}

/// Tiles of areas proportional to the values, as square as can be (squarified treemap).
fn squarify(items: &[(usize, f64)], r: Rect) -> Vec<(usize, Rect)> {
    let total: f64 = items.iter().map(|x| x.1).sum();
    let mut out = vec![];
    if total <= 0.0 || r.width() <= 0.0 || r.height() <= 0.0 {
        return out;
    }
    let k = r.area() / total;
    let areas: Vec<(usize, f64)> = items.iter().map(|(i, v)| (*i, v * k)).collect();
    let worst = |row: &[(usize, f64)], side: f64| -> f64 {
        let s: f64 = row.iter().map(|x| x.1).sum();
        let mx = row.iter().map(|x| x.1).fold(0.0, f64::max);
        let mn = row.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        let (s2, w2) = (s * s, side * side);
        (w2 * mx / s2).max(s2 / (w2 * mn).max(1e-12))
    };
    let lay = |row: &[(usize, f64)], rest: Rect, out: &mut Vec<(usize, Rect)>| -> Rect {
        let s: f64 = row.iter().map(|x| x.1).sum();
        if rest.width() >= rest.height() {
            let w = s / rest.height().max(1e-9);
            let mut y = rest.y0;
            for (i, a) in row {
                let h = a / w.max(1e-9);
                out.push((*i, Rect::new(rest.x0, y, rest.x0 + w, y + h)));
                y += h;
            }
            Rect::new(rest.x0 + w, rest.y0, rest.x1, rest.y1)
        } else {
            let h = s / rest.width().max(1e-9);
            let mut x = rest.x0;
            for (i, a) in row {
                let w = a / h.max(1e-9);
                out.push((*i, Rect::new(x, rest.y0, x + w, rest.y0 + h)));
                x += w;
            }
            Rect::new(rest.x0, rest.y0 + h, rest.x1, rest.y1)
        }
    };
    let mut rest = r;
    let mut row: Vec<(usize, f64)> = vec![];
    let mut i = 0;
    while i < areas.len() {
        let side = rest.width().min(rest.height());
        let mut cand = row.clone();
        cand.push(areas[i]);
        if row.is_empty() || worst(&cand, side) <= worst(&row, side) {
            row = cand;
            i += 1;
        } else {
            rest = lay(&row, rest, &mut out);
            row.clear();
        }
    }
    if !row.is_empty() {
        lay(&row, rest, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Drawing

/// Draws a chart (its pieces, built again when they are out of date) with transform `a`.
pub fn draw(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, c: &Chart, a: Affine, clip: Option<&tiny_skia::Mask>) {
    use crate::render::{skia_xf, to_skia_path};
    // Its pieces as last built (kept up to date when the document changes): not checked again
    // on every redraw.
    let built = match &c.built {
        Some(b) => b.clone(),
        None => Arc::new(c.build(ctx.fonts)),
    };
    draw_prims(ctx, target, c, &built, a, clip);
    // Bars and slices filled with a symbol: its copies one after another, clipped to them.
    for (path, sym, across) in &built.symbols {
        let Some(s) = ctx.doc.symbols.iter().find(|x| x.id == *sym) else { continue };
        let Some(sp) = to_skia_path(path) else { continue };
        let Some(mut mask) = tiny_skia::Mask::new(target.width(), target.height()) else { continue };
        mask.fill_path(&sp, tiny_skia::FillRule::Winding, true, skia_xf(a));
        if let Some(cl) = clip {
            for (v, k) in mask.data_mut().iter_mut().zip(cl.data()) {
                *v = ((*v as u32 * *k as u32) / 255) as u8;
            }
        }
        let r = kurbo::Shape::bounding_box(path);
        let (sw, sh) = (s.w.max(1e-6), s.h.max(1e-6));
        let tiles: Vec<Rect> = if *across {
            let th = r.height();
            let tw = th * sw / sh;
            (0..((r.width() / tw.max(1e-6)).ceil() as usize).min(200)).map(|i| Rect::new(r.x0 + i as f64 * tw, r.y0, r.x0 + (i + 1) as f64 * tw, r.y1)).collect()
        } else if r.width() >= r.height() * 0.8 && r.height() > 0.0 && (r.width() / r.height()) < 1.6 && path.elements().len() > 6 {
            // A slice: one copy as large as fits.
            let k = (r.width() / sw).min(r.height() / sh) * 0.7;
            let (w, h) = (sw * k, sh * k);
            vec![Rect::from_center_size(r.center(), (w, h))]
        } else {
            let tw = r.width();
            let th = tw * sh / sw;
            (0..((r.height() / th.max(1e-6)).ceil() as usize).min(200)).map(|i| Rect::new(r.x0, r.y1 - (i + 1) as f64 * th, r.x1, r.y1 - i as f64 * th)).collect()
        };
        for t in tiles {
            let m = a * Affine::translate((t.x0, t.y0)) * Affine::scale_non_uniform(t.width() / sw, t.height() / sh);
            for n in &s.nodes {
                crate::render::render_node(ctx, n, target, m, Some(&mask));
            }
        }
    }
}

/// A chart's pieces: shapes, lines and texts.
fn draw_prims(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, c: &Chart, built: &Built, a: Affine, clip: Option<&tiny_skia::Mask>) {
    use crate::render::{skia_color, skia_xf, to_skia_path};
    let xf = skia_xf(a);
    let faces = Faces::new(ctx.fonts, &c.font);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    for p in &built.prims {
        match p {
            Prim::Fill { path, color } => {
                if let Some(sp) = to_skia_path(path) {
                    paint.set_color(skia_color(*color));
                    target.fill_path(&sp, &paint, tiny_skia::FillRule::EvenOdd, xf, clip);
                }
            }
            Prim::Line { path, color, width, dash } => {
                if let Some(sp) = to_skia_path(path) {
                    paint.set_color(skia_color(*color));
                    let mut st = tiny_skia::Stroke { width: *width as f32, line_cap: tiny_skia::LineCap::Butt, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
                    if let Some((on, off)) = dash {
                        st.dash = tiny_skia::StrokeDash::new(vec![*on as f32, *off as f32], 0.0);
                    }
                    target.stroke_path(&sp, &paint, &st, xf, clip);
                }
            }
            Prim::Text(t) => {
                let Some(face) = faces.get(t.bold) else { continue };
                paint.set_color(skia_color(t.color));
                let at = a * Affine::translate(t.at.to_vec2()) * Affine::rotate(t.angle) * Affine::translate((-t.align * t.width, 0.0));
                let mut x = 0.0;
                for g in face.shape(&t.text).iter() {
                    if let Some(gp) = face.glyph_path(g.gid) {
                        let ga = at * Affine::translate((x + g.dx * t.size, -g.dy * t.size)) * Affine::scale(t.size);
                        target.fill_path(&gp, &paint, tiny_skia::FillRule::Winding, skia_xf(ga), clip);
                    }
                    x += g.adv * t.size;
                }
            }
        }
    }
}

/// Builds again every chart of a document that changed (each frame, before it is drawn).
pub fn rebuild_doc(doc: &mut crate::model::Document, fonts: &FontDb) -> bool {
    let mut changed = false;
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |n| {
                    if let crate::model::Kind::Shape(s) = &mut n.kind {
                        if let crate::model::Geom::Chart(ch) = &mut s.geom {
                            changed |= ch.rebuild(fonts);
                        }
                    }
                });
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_and_written_the_spanish_way() {
        assert_eq!(parse_number("1.234,5"), Some(1234.5));
        assert_eq!(parse_number("1,234.5"), Some(1234.5));
        assert_eq!(parse_number("3,25"), Some(3.25));
        assert_eq!(parse_number("0.5"), Some(0.5));
        assert_eq!(parse_number("1.234"), Some(1234.0));
        assert_eq!(parse_number("12 %"), Some(12.0));
        assert_eq!(parse_number("−4"), Some(-4.0));
        assert_eq!(parse_number("abc"), None);
        let f = NumFmt::default();
        assert_eq!(f.format(1234.5, 1), "1.234,5");
        assert_eq!(NumFmt { kind: NumKind::Currency, ..NumFmt::default() }.format(12.0, 2), "12,00\u{a0}€");
        assert_eq!(NumFmt { kind: NumKind::Percent, ..NumFmt::default() }.format(0.25, 2), "25\u{a0}%");
        assert_eq!(NumFmt { units: Units::Thousands, ..NumFmt::default() }.format(12000.0, 0), "12 mil");
    }

    #[test]
    fn trend_lines_fit() {
        let pts: Vec<(f64, f64)> = (1..=6).map(|x| (x as f64, 2.0 * x as f64 + 1.0)).collect();
        let f = fit(TrendKind::Linear, 2, &pts).unwrap();
        assert!((f.coef[1] - 2.0).abs() < 1e-9 && (f.coef[0] - 1.0).abs() < 1e-9 && (f.r2 - 1.0).abs() < 1e-9);
        let q: Vec<(f64, f64)> = (0..8).map(|x| (x as f64, (x * x) as f64 - 3.0 * x as f64 + 2.0)).collect();
        let g = fit(TrendKind::Poly, 2, &q).unwrap();
        assert!((g.coef[2] - 1.0).abs() < 1e-6 && (g.coef[1] + 3.0).abs() < 1e-6);
    }

    #[test]
    fn treemap_tiles_cover_the_area() {
        let items = vec![(0, 6.0), (1, 6.0), (2, 4.0), (3, 3.0), (4, 2.0), (5, 2.0), (6, 1.0)];
        let r = Rect::new(0.0, 0.0, 600.0, 400.0);
        let tiles = squarify(&items, r);
        assert_eq!(tiles.len(), items.len());
        let a: f64 = tiles.iter().map(|t| t.1.area()).sum();
        assert!((a - r.area()).abs() < 1e-6);
    }

    #[test]
    fn pasted_tables() {
        let mut c = Chart::new(ChartKind::Column);
        assert!(c.from_table("\tA\tB\nUno\t1\t2\nDos\t3,5\t4\n"));
        assert_eq!(c.categories, vec!["Uno".to_string(), "Dos".to_string()]);
        assert_eq!(c.series.len(), 2);
        assert_eq!(c.series[0].values, vec![Some(1.0), Some(3.5)]);
        c.transpose();
        assert_eq!(c.series.len(), 2);
        assert_eq!(c.categories, vec!["A".to_string(), "B".to_string()]);
    }
}
