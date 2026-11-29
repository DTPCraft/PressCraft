//! Trace: pictures turned into editable curves — the job of VectorAI 2, Vectorize 2 and CorelDRAW's
//! PowerTRACE, done by PressCraft's own engine (no code of theirs):
//!
//! 1. The picture is brought to a working size (large ones reduced; small ones enlarged and
//!    sharpened when asked) and its colours reduced: k-means in L*a*b* for colour, grey levels, a
//!    black-and-white threshold (Otsu's when automatic), the document's swatches, or a palette the
//!    person edited.
//! 2. The colour map is cleaned: a majority filter evens ragged edges, specks smaller than the
//!    chosen size join the neighbour they share most border with, and the background (the colour
//!    most common along the picture's edge, or one picked on it) can be left out.
//! 3. Every region's outline follows the pixel edges. Each stretch of border between two regions —
//!    from one point where three or more meet to the next — is smoothed and fitted with Bézier
//!    curves once, so neighbours share exactly the same curve and never leave gaps; turns sharper
//!    than the chosen angle stay corners, straight stretches become lines.
//! 4. Regions are drawn largest first. Stacked (the default), a region also covers the holes that
//!    later regions fill, so no seam shows between them; regions of one colour can be merged into
//!    one path, and each path can take a linear gradient fitted to the picture.
//! 5. For ink drawings, «Línea central» thins the strokes to their centre lines instead and fits
//!    open curves drawn with the strokes' width.

use crate::model::Rgba;
use kurbo::{BezPath, Point, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Pictures are traced at most this many pixels across (larger ones are reduced first).
const MAX_SIDE: u32 = 2000;
/// «Ampliar» enlarges pictures smaller than this across (up to four times).
const ENLARGE_BELOW: u32 = 1000;
/// A pixel left out of the trace (transparent, or the background removed).
const REMOVED: u16 = u16::MAX;
/// Outside the picture.
const OUT: u32 = u32::MAX;

// ---------------------------------------------------------------------------------------------
// Options

/// Outline traces filled regions of colour; Centerline traces strokes as lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TraceKind {
    Outline,
    Centerline,
}

/// The colours the trace works in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TraceColors {
    Color,
    Gray,
    Mono,
}

/// What is left out of the trace: nothing, the background around the picture (its colour where it
/// touches the edge), or every region of the background's colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Background {
    Keep,
    Edge,
    Whole,
}

/// Starting points for each kind of picture (TraceDraw's «Tipo de imagen»).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Preset {
    Logo,
    Illustration,
    Ink,
    Lines,
    Photo,
    Poster,
    /// The most faithful copy: many colours, every detail, edges placed to a fraction of a pixel.
    Faithful,
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 8] = [Preset::Logo, Preset::Illustration, Preset::Ink, Preset::Lines, Preset::Photo, Preset::Poster, Preset::Faithful, Preset::Custom];
    pub fn name(self) -> &'static str {
        match self {
            Preset::Logo => "Logotipo",
            Preset::Illustration => "Ilustración",
            Preset::Ink => "Dibujo a tinta",
            Preset::Lines => "Líneas (centro del trazo)",
            Preset::Photo => "Foto detallada",
            Preset::Poster => "Foto en póster",
            Preset::Faithful => "Copia fiel",
            Preset::Custom => "Personalizado",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Preset::Logo => "Pocos colores planos, esquinas nítidas y sin el fondo.",
            Preset::Illustration => "Dibujos a color: colores planos con curvas suaves.",
            Preset::Ink => "Blanco y negro: las manchas de tinta como formas, sin el papel.",
            Preset::Lines => "Bocetos y letras a mano: el centro de cada trazo como una línea.",
            Preset::Photo => "Fotos con muchos colores y detalle.",
            Preset::Poster => "Fotos reducidas a pocos colores, al estilo de un póster.",
            Preset::Faithful => "La copia más fiel de la imagen: muchos colores, cada detalle y los bordes colocados a una fracción de píxel (más trazados).",
            Preset::Custom => "Los ajustes que elijas.",
        }
    }
}

/// Every setting of a trace (remembered between runs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TraceOpts {
    pub preset: Preset,
    pub kind: TraceKind,
    pub mode: TraceColors,
    /// Colours (or grey levels) in the trace, 2..=256.
    pub colors: u32,
    /// Black and white: Otsu's threshold, or `threshold` (0..=255).
    pub auto_threshold: bool,
    pub threshold: u8,
    /// 0..=100: fewer paths ↔ more detail.
    pub detail: f32,
    /// 0..=100: no smoothing ↔ smooth curves.
    pub smooth: f32,
    /// 0..=100: rounded ↔ sharp corners.
    pub corners: f32,
    /// 0..=100: specks this big (relative to the picture) join their neighbours.
    pub specks: f32,
    pub background: Background,
    /// The background's colour, picked on the picture; None: the most common along its edge.
    pub bg_color: Option<[u8; 3]>,
    /// Regions cover the holes later regions fill (no seams); off, each keeps its exact shape.
    pub stacked: bool,
    /// Regions of one colour become one path.
    pub merge: bool,
    /// One group per colour.
    pub by_color: bool,
    /// Vectorize's comic contours: every path outlined in near black, this wide (points).
    pub contours: bool,
    pub contour_width: f32,
    /// A linear gradient fitted to the picture in each path, where its colour changes enough
    /// (shading the flat zones).
    pub gradients: bool,
    /// Gradients found in the picture: areas where the colour passes gently from one tone to
    /// others become one path with a linear or radial gradient of several colours, instead of
    /// bands of flat colour.
    pub detect_gradients: bool,
    /// Radial gradients too (glows, spheres, vignettes), besides linear ones.
    pub gradient_radial: bool,
    /// 0..=100: how much a colour may change from one pixel to the next inside a gradient.
    pub gradient_soft: f32,
    /// The most colours (stops) a found gradient keeps, 2..=8.
    pub gradient_stops: u32,
    /// Small pictures enlarged (and sharpened) before tracing.
    pub enlarge: bool,
    /// The document's swatches as the palette.
    pub swatches: bool,
    /// Centre lines: their width in points; 0 measures the strokes.
    pub line_width: f32,
    /// Edges placed to a fraction of a pixel, read from the picture's own anti-aliasing (the
    /// soft pixels along every edge say where it really runs).
    pub subpixel: bool,
}

impl Default for TraceOpts {
    fn default() -> Self {
        let mut o = TraceOpts {
            preset: Preset::Illustration,
            kind: TraceKind::Outline,
            mode: TraceColors::Color,
            colors: 12,
            auto_threshold: true,
            threshold: 128,
            detail: 70.0,
            smooth: 50.0,
            corners: 55.0,
            specks: 12.0,
            background: Background::Keep,
            bg_color: None,
            stacked: true,
            merge: false,
            by_color: false,
            contours: false,
            contour_width: 1.5,
            gradients: false,
            detect_gradients: true,
            gradient_radial: true,
            gradient_soft: 50.0,
            gradient_stops: 5,
            enlarge: true,
            swatches: false,
            line_width: 0.0,
            subpixel: true,
        };
        o.apply_preset(Preset::Illustration);
        o
    }
}

impl TraceOpts {
    /// Sets everything a kind of picture starts from.
    pub fn apply_preset(&mut self, p: Preset) {
        use Background as B;
        use TraceColors as C;
        use TraceKind as K;
        // The last value: gradients found in the picture (a poster keeps its bands on purpose).
        let (kind, mode, colors, detail, smooth, corners, specks, bg, merge, found) = match p {
            Preset::Logo => (K::Outline, C::Color, 6, 75.0, 55.0, 70.0, 12.0, B::Edge, true, true),
            Preset::Illustration => (K::Outline, C::Color, 12, 70.0, 50.0, 55.0, 12.0, B::Keep, false, true),
            Preset::Ink => (K::Outline, C::Mono, 2, 75.0, 50.0, 60.0, 10.0, B::Edge, true, false),
            Preset::Lines => (K::Centerline, C::Mono, 2, 70.0, 60.0, 50.0, 15.0, B::Keep, false, false),
            Preset::Photo => (K::Outline, C::Color, 48, 80.0, 40.0, 30.0, 10.0, B::Keep, false, true),
            Preset::Poster => (K::Outline, C::Color, 8, 45.0, 60.0, 35.0, 30.0, B::Keep, false, false),
            Preset::Faithful => (K::Outline, C::Color, 96, 97.0, 12.0, 72.0, 1.0, B::Keep, false, true),
            Preset::Custom => {
                self.preset = p;
                return;
            }
        };
        *self = TraceOpts { preset: p, kind, mode, colors, auto_threshold: true, detail, smooth, corners, specks, background: bg, bg_color: None, stacked: true, merge, gradients: false, detect_gradients: found, contours: false, line_width: 0.0, subpixel: true, ..self.clone() };
    }

    /// A number that changes with any option (what a preview was made with).
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(self).unwrap_or_default().hash(&mut h);
        h.finish()
    }
}

/// A palette the person changed in the Colours list: the colours pixels are sorted by
/// (`centres`), the colour each is drawn in (`colors`) and which colour each one became when
/// colours were merged (`map`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaletteFix {
    pub centres: Vec<[u8; 3]>,
    pub colors: Vec<[u8; 3]>,
    pub map: Vec<usize>,
    /// The entries that were gradients found in the picture (no pixel is sorted by them: they're
    /// found again).
    #[serde(default)]
    pub gradient: Vec<bool>,
}

// ---------------------------------------------------------------------------------------------
// Results

/// How a traced path is filled (in the working picture's pixels).
#[derive(Clone, Debug, PartialEq)]
pub enum TFill {
    Solid(Rgba),
    Linear { a: Point, b: Point, c0: Rgba, c1: Rgba },
    /// A gradient found in the picture: linear from `a` to `b`, or radial round `a` out to `b`,
    /// with its colours along the way (0..1).
    Gradient { radial: bool, a: Point, b: Point, stops: Vec<(f32, Rgba)> },
}

/// One traced path, in the working picture's pixels; `stroke` width in points.
#[derive(Clone, Debug)]
pub struct TShape {
    pub path: BezPath,
    pub fill: Option<TFill>,
    pub stroke: Option<(Rgba, f64)>,
    /// Its colour in `Traced::palette`.
    pub color: usize,
}

/// A colour of the trace: the one pixels were sorted by, the one it is drawn in, the share of the
/// picture it covers and how many paths have it.
#[derive(Clone, Debug)]
pub struct PaletteEntry {
    pub centre: [u8; 3],
    pub color: [u8; 3],
    pub share: f32,
    pub curves: usize,
    /// A gradient found in the picture (its paths' fill), with `color` its average.
    pub gradient: Option<TFill>,
}

/// A finished trace: paths bottom to top in a `w` × `h` working picture (the source scaled by
/// `w / source width`), its colours, its node count and, when grouped by colour, the paths of
/// each colour's group (colour, range of `shapes`).
#[derive(Clone, Debug, Default)]
pub struct Traced {
    pub w: u32,
    pub h: u32,
    pub shapes: Vec<TShape>,
    pub palette: Vec<PaletteEntry>,
    pub nodes: usize,
    pub groups: Vec<(usize, std::ops::Range<usize>)>,
    /// The centre lines' width in points (Centerline).
    pub line_width: f64,
    /// How alike the trace and the picture look (0..100, drawn side by side).
    pub fidelity: Option<f32>,
}

/// What a trace starts from.
pub struct Job {
    pub pic: Arc<tiny_skia::Pixmap>,
    pub opts: TraceOpts,
    pub fix: Option<PaletteFix>,
    pub swatches: Vec<[u8; 3]>,
    /// Source pixels per point on the page (for stroke widths).
    pub px_per_pt: f64,
}

/// A picture as straight (not premultiplied) RGBA bytes.
#[derive(Clone)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn from_pixmap(pm: &tiny_skia::Pixmap) -> Picture {
        let mut rgba = Vec::with_capacity(pm.data().len());
        for c in pm.pixels() {
            let c = c.demultiply();
            rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        Picture { w: pm.width(), h: pm.height(), rgba }
    }
    fn rgb(&self, i: usize) -> [u8; 3] {
        [self.rgba[i * 4], self.rgba[i * 4 + 1], self.rgba[i * 4 + 2]]
    }
    fn opaque(&self, i: usize) -> bool {
        self.rgba[i * 4 + 3] >= 128
    }
}

/// Traces a job; None when `cancel` was set meanwhile. Also draws the preview (the working
/// picture's size).
pub fn run(job: &Job, cancel: &AtomicBool) -> Option<(Traced, Option<tiny_skia::Pixmap>)> {
    let src = Picture::from_pixmap(&job.pic);
    let work = working(&src, job.opts.enlarge);
    let scale = work.w as f64 / src.w.max(1) as f64;
    let px_per_pt = job.px_per_pt * scale;
    let traced = match job.opts.kind {
        TraceKind::Outline => trace_outline(&work, &job.opts, job.fix.as_ref(), &job.swatches, cancel)?,
        TraceKind::Centerline => trace_lines(&work, &job.opts, px_per_pt, cancel)?,
    };
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let preview = render(&traced, px_per_pt);
    let mut traced = traced;
    traced.fidelity = preview.as_ref().map(|p| fidelity(&work, p));
    Some((traced, preview))
}

/// How alike a trace's drawing and the picture are: 100 less the mean colour distance (in
/// L*a*b*, ΔE) over the picture's opaque pixels, sampled.
fn fidelity(work: &Picture, drawn: &tiny_skia::Pixmap) -> f32 {
    let (w, h) = (work.w.min(drawn.width()) as usize, work.h.min(drawn.height()) as usize);
    if w == 0 || h == 0 {
        return 0.0;
    }
    let step = ((w * h) as f64 / 250_000.0).sqrt().ceil().max(1.0) as usize;
    let px = drawn.pixels();
    let (mut sum, mut n) = (0.0f64, 0u64);
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = y * work.w as usize + x;
            if !work.opaque(i) {
                continue;
            }
            let d = px[y * drawn.width() as usize + x].demultiply();
            // Over white, as the preview shows it.
            let a = d.alpha() as f32 / 255.0;
            let over = |c: u8| (c as f32 * a + 255.0 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            let e = dist2(to_lab(work.rgb(i)), to_lab([over(d.red()), over(d.green()), over(d.blue())])).sqrt();
            sum += e as f64;
            n += 1;
        }
    }
    if n == 0 {
        return 100.0;
    }
    (100.0 - sum / n as f64).clamp(0.0, 100.0) as f32
}

/// Where an edge between two colours really runs across a pixel boundary: the picture sampled at
/// four points along the normal (bilinear, pixel centres at half pixels) gives the share of the
/// right side's colour; a sharp step at `e` would give 2 − e of it. Zero when the two colours are
/// too alike to tell.
fn edge_offset(pic: &Picture, p: Point, n: Vec2, right: [f32; 3], left: [f32; 3]) -> f64 {
    let d = [right[0] - left[0], right[1] - left[1], right[2] - left[2]];
    let dd = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if dd < 24.0 * 24.0 {
        return 0.0;
    }
    let (w, h) = (pic.w as i64, pic.h as i64);
    let sample = |q: Point| -> Option<[f32; 3]> {
        let (fx, fy) = (q.x - 0.5, q.y - 0.5);
        let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
        let (tx, ty) = ((fx - x0 as f64) as f32, (fy - y0 as f64) as f32);
        let mut acc = [0.0f32; 3];
        for (dx, dy, k) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
            let (x, y) = ((x0 + dx).clamp(0, w - 1), (y0 + dy).clamp(0, h - 1));
            let i = (y * w + x) as usize;
            if !pic.opaque(i) {
                return None;
            }
            let c = pic.rgb(i);
            for j in 0..3 {
                acc[j] += c[j] as f32 * k;
            }
        }
        Some(acc)
    };
    let mut share = 0.0f32;
    for s in [-1.5, -0.5, 0.5, 1.5] {
        let Some(c) = sample(p + n * s) else { return 0.0 };
        let f = ((c[0] - left[0]) * d[0] + (c[1] - left[1]) * d[1] + (c[2] - left[2]) * d[2]) / dd;
        share += f.clamp(0.0, 1.0);
    }
    (2.0 - share as f64).clamp(-0.7, 0.7)
}

/// A chain of pixel-corner points moved onto the picture's real edge: each point (not the ends of
/// an open chain, where other chains meet it, nor the picture's own border) along its normal by
/// the edge's offset there; then a light pass evens out the moves.
fn refine_chain(pts: &mut [Point], closed: bool, pic: &Picture, right: [f32; 3], left: [f32; 3]) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    let (w, h) = (pic.w as f64, pic.h as f64);
    let src: Vec<Point> = pts.to_vec();
    let mut moves = vec![0.0f64; n];
    let mut normals = vec![Vec2::ZERO; n];
    for i in 0..n {
        if !closed && (i == 0 || i + 1 == n) {
            continue;
        }
        let p = src[i];
        if p.x <= 0.0 || p.y <= 0.0 || p.x >= w || p.y >= h {
            continue;
        }
        let (a, b) = if closed { (src[(i + n - 2) % n], src[(i + 2) % n]) } else { (src[i.saturating_sub(2)], src[(i + 2).min(n - 1)]) };
        let t = (b - a).normalize();
        if !t.is_finite() {
            continue;
        }
        // The region on the right of the walk: its side of the normal.
        let nr = Vec2::new(-t.y, t.x);
        normals[i] = nr;
        moves[i] = edge_offset(pic, p, nr, right, left);
    }
    for i in 0..n {
        if normals[i] == Vec2::ZERO {
            continue;
        }
        let (pm, pn) = if closed { (moves[(i + n - 1) % n], moves[(i + 1) % n]) } else { (moves[i.saturating_sub(1)], moves[(i + 1).min(n - 1)]) };
        let m = moves[i] * 0.5 + (pm + pn) * 0.25;
        pts[i] = src[i] + normals[i] * m;
    }
}

/// The working picture: reduced to MAX_SIDE, or enlarged up to four times and sharpened.
fn working(pic: &Picture, enlarge: bool) -> Picture {
    use image::imageops::{self, FilterType};
    let side = pic.w.max(pic.h);
    let Some(img) = image::RgbaImage::from_raw(pic.w, pic.h, pic.rgba.clone()) else { return pic.clone() };
    if side > MAX_SIDE {
        let s = MAX_SIDE as f64 / side as f64;
        let (nw, nh) = (((pic.w as f64 * s).round() as u32).max(1), ((pic.h as f64 * s).round() as u32).max(1));
        let out = imageops::resize(&img, nw, nh, FilterType::Triangle);
        return Picture { w: nw, h: nh, rgba: out.into_raw() };
    }
    if enlarge && side > 0 && side < ENLARGE_BELOW {
        let f = ((ENLARGE_BELOW as f64 / side as f64).ceil() as u32).clamp(2, 4);
        let out = imageops::resize(&img, pic.w * f, pic.h * f, FilterType::CatmullRom);
        let out = imageops::unsharpen(&out, 0.8, 2);
        return Picture { w: pic.w * f, h: pic.h * f, rgba: out.into_raw() };
    }
    pic.clone()
}

/// A 3 × 3 median of each colour channel, `passes` times: noise and dithering go, edges stay
/// sharp (no in-between colours appear along them, as a blur would make).
fn median_filter(p: &mut Picture, passes: u32) {
    let (w, h) = (p.w as usize, p.h as usize);
    if w < 3 || h < 3 {
        return;
    }
    for _ in 0..passes {
        let src = p.rgba.clone();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = (y * w + x) * 4;
                for c in 0..3 {
                    let mut v = [0u8; 9];
                    let mut k = 0;
                    for dy in 0..3 {
                        for dx in 0..3 {
                            v[k] = src[((y + dy - 1) * w + x + dx - 1) * 4 + c];
                            k += 1;
                        }
                    }
                    v.sort_unstable();
                    p.rgba[i + c] = v[4];
                }
            }
        }
    }
}

/// An edge-keeping blur (a bilateral filter, done along rows then columns): colours are averaged
/// with neighbours of similar colour only, so the noise inside a sky or a skin evens out while the
/// edge of a hill or a letter stays where it is.
fn bilateral(p: &mut Picture, sigma_s: f32, sigma_r: f32) {
    let (w, h) = (p.w as usize, p.h as usize);
    if w < 3 || h < 3 || sigma_s <= 0.0 {
        return;
    }
    let r = (2.0 * sigma_s).ceil() as isize;
    let spatial: Vec<f32> = (-r..=r).map(|i| (-((i * i) as f32) / (2.0 * sigma_s * sigma_s)).exp()).collect();
    // The weight of a colour difference, by its squared length (in steps of 16).
    let range: Vec<f32> = (0..(3 * 255 * 255 / 16 + 2)).map(|d| (-((d * 16) as f32) / (2.0 * sigma_r * sigma_r)).exp()).collect();
    for pass in 0..2 {
        let src = p.rgba.clone();
        let (len, step) = if pass == 0 { (w, 1usize) } else { (h, w) };
        let lines = if pass == 0 { h } else { w };
        for line in 0..lines {
            let base = if pass == 0 { line * w } else { line };
            for i in 0..len {
                let pi = base + i * step;
                if src[pi * 4 + 3] < 128 {
                    continue;
                }
                let c0 = [src[pi * 4] as i32, src[pi * 4 + 1] as i32, src[pi * 4 + 2] as i32];
                let (mut acc, mut ws) = ([0.0f32; 3], 0.0f32);
                for (k, sw) in spatial.iter().enumerate() {
                    let j = i as isize + k as isize - r;
                    if j < 0 || j >= len as isize {
                        continue;
                    }
                    let q = base + j as usize * step;
                    if src[q * 4 + 3] < 128 {
                        continue;
                    }
                    let c = [src[q * 4] as i32, src[q * 4 + 1] as i32, src[q * 4 + 2] as i32];
                    let d2 = (c[0] - c0[0]).pow(2) + (c[1] - c0[1]).pow(2) + (c[2] - c0[2]).pow(2);
                    let wgt = sw * range[(d2 >> 4) as usize];
                    acc[0] += wgt * c[0] as f32;
                    acc[1] += wgt * c[1] as f32;
                    acc[2] += wgt * c[2] as f32;
                    ws += wgt;
                }
                if ws > 0.0 {
                    for c in 0..3 {
                        p.rgba[pi * 4 + c] = (acc[c] / ws).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Colours

fn linear_table() -> &'static [f32; 256] {
    static T: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0.0f32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let c = i as f32 / 255.0;
            *v = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        }
        t
    })
}

/// sRGB → CIE L*a*b* (D65).
fn to_lab(c: [u8; 3]) -> [f32; 3] {
    let t = linear_table();
    let (r, g, b) = (t[c[0] as usize], t[c[1] as usize], t[c[2] as usize]);
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
    let f = |v: f32| if v > 0.008_856 { v.cbrt() } else { 7.787 * v + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

fn lum(c: [u8; 3]) -> u8 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32).round().clamp(0.0, 255.0) as u8
}

/// Otsu's threshold of a luminance histogram.
fn otsu(hist: &[u64; 256]) -> u8 {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return 128;
    }
    let sum: f64 = hist.iter().enumerate().map(|(i, &n)| i as f64 * n as f64).sum();
    let (mut sum_b, mut w_b, mut best, mut best_t) = (0.0f64, 0u64, -1.0f64, 128u8);
    for (t, &n) in hist.iter().enumerate() {
        w_b += n;
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as f64 * n as f64;
        let (m_b, m_f) = (sum_b / w_b as f64, (sum - sum_b) / w_f as f64);
        let between = w_b as f64 * w_f as f64 * (m_b - m_f).powi(2);
        if between > best {
            best = between;
            best_t = t as u8;
        }
    }
    best_t.saturating_add(1)
}

/// A small deterministic random number generator (the same picture always traces the same).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// k-means (k-means++ start) of L*a*b* samples; the centres sorted dark to light.
fn kmeans(samples: &[[f32; 3]], k: usize) -> Vec<[f32; 3]> {
    if samples.is_empty() {
        return vec![[0.0; 3]];
    }
    let k = k.clamp(1, samples.len());
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut centres = vec![samples[(rng.next() % samples.len() as u64) as usize]];
    let mut d: Vec<f32> = samples.iter().map(|s| dist2(*s, centres[0])).collect();
    while centres.len() < k {
        let total: f64 = d.iter().map(|v| *v as f64).sum();
        if total <= 0.0 {
            break;
        }
        let mut pick = rng.unit() * total;
        let mut idx = samples.len() - 1;
        for (i, v) in d.iter().enumerate() {
            pick -= *v as f64;
            if pick <= 0.0 {
                idx = i;
                break;
            }
        }
        centres.push(samples[idx]);
        for (i, s) in samples.iter().enumerate() {
            d[i] = d[i].min(dist2(*s, samples[idx]));
        }
    }
    let mut assign = vec![usize::MAX; samples.len()];
    for _ in 0..14 {
        let mut moved = false;
        for (i, s) in samples.iter().enumerate() {
            let best = nearest(&centres, *s);
            if best != assign[i] {
                assign[i] = best;
                moved = true;
            }
        }
        let mut acc = vec![[0.0f64; 4]; centres.len()];
        for (i, s) in samples.iter().enumerate() {
            let a = &mut acc[assign[i]];
            a[0] += s[0] as f64;
            a[1] += s[1] as f64;
            a[2] += s[2] as f64;
            a[3] += 1.0;
        }
        for (c, a) in centres.iter_mut().zip(&acc) {
            if a[3] > 0.0 {
                *c = [(a[0] / a[3]) as f32, (a[1] / a[3]) as f32, (a[2] / a[3]) as f32];
            }
        }
        if !moved {
            break;
        }
    }
    centres.sort_by(|a, b| a[0].total_cmp(&b[0]));
    centres
}

fn nearest(centres: &[[f32; 3]], s: [f32; 3]) -> usize {
    let mut best = (f32::MAX, 0);
    for (j, c) in centres.iter().enumerate() {
        let d = dist2(s, *c);
        if d < best.0 {
            best = (d, j);
        }
    }
    best.1
}

/// Nearest-centre table over 64 levels per channel (fast and the same for every pixel).
fn lab_table(centres: &[[f32; 3]]) -> Vec<u8> {
    let mut t = vec![0u8; 1 << 18];
    for r in 0..64u32 {
        for g in 0..64u32 {
            for b in 0..64u32 {
                let c = [(r * 4 + 2) as u8, (g * 4 + 2) as u8, (b * 4 + 2) as u8];
                t[((r << 12) | (g << 6) | b) as usize] = nearest(centres, to_lab(c)) as u8;
            }
        }
    }
    t
}

fn table_index(c: [u8; 3]) -> usize {
    ((c[0] as usize >> 2) << 12) | ((c[1] as usize >> 2) << 6) | (c[2] as usize >> 2)
}

/// The colour map: one label per pixel (REMOVED where transparent) and the number of labels.
/// Pixels marked in `skip` (the gradients found) get a label but don't shape the colours.
fn quantize(pic: &Picture, opts: &TraceOpts, fix: Option<&PaletteFix>, swatches: &[[u8; 3]], skip: &[bool]) -> (Vec<u16>, usize) {
    let n = (pic.w * pic.h) as usize;
    let mut labels = vec![REMOVED; n];
    let counts = |i: usize| pic.opaque(i) && !skip.get(i).copied().unwrap_or(false);
    // A palette given (edited, or the document's swatches): every pixel takes its nearest colour
    // (not the gradients an edited palette lists: they are found again).
    let given: Option<Vec<[u8; 3]>> = fix.map(|f| f.centres.clone()).or_else(|| (opts.swatches && opts.mode == TraceColors::Color && !swatches.is_empty()).then(|| swatches.iter().take(256).copied().collect()));
    if let Some(cols) = given.filter(|c| !c.is_empty()) {
        let usable: Vec<usize> = (0..cols.len()).filter(|i| !fix.is_some_and(|f| f.gradient.get(*i).copied().unwrap_or(false))).collect();
        let usable = if usable.is_empty() { (0..cols.len()).collect() } else { usable };
        let centres: Vec<[f32; 3]> = usable.iter().map(|i| to_lab(cols[*i])).collect();
        let table = lab_table(&centres);
        for (i, l) in labels.iter_mut().enumerate() {
            if pic.opaque(i) {
                *l = usable[table[table_index(pic.rgb(i))] as usize] as u16;
            }
        }
        if let Some(f) = fix {
            for l in labels.iter_mut().filter(|l| **l != REMOVED) {
                *l = f.map.get(*l as usize).copied().unwrap_or(*l as usize) as u16;
            }
        }
        return (labels, cols.len());
    }
    match opts.mode {
        TraceColors::Mono => {
            let mut hist = [0u64; 256];
            for i in 0..n {
                if counts(i) {
                    hist[lum(pic.rgb(i)) as usize] += 1;
                }
            }
            let t = if opts.auto_threshold { otsu(&hist) } else { opts.threshold.max(1) };
            for (i, l) in labels.iter_mut().enumerate() {
                if pic.opaque(i) {
                    *l = if lum(pic.rgb(i)) < t { 0 } else { 1 };
                }
            }
            (labels, 2)
        }
        TraceColors::Gray => {
            let mut hist = [0u64; 256];
            for i in 0..n {
                if counts(i) {
                    hist[lum(pic.rgb(i)) as usize] += 1;
                }
            }
            if hist.iter().all(|c| *c == 0) {
                hist[128] = 1;
            }
            let k = (opts.colors as usize).clamp(2, 256);
            // One-dimensional k-means on the histogram, started at its quantiles.
            let total: u64 = hist.iter().sum::<u64>().max(1);
            let mut centres: Vec<f64> = (0..k)
                .map(|j| {
                    let target = (j as f64 + 0.5) / k as f64 * total as f64;
                    let mut acc = 0u64;
                    for (v, &c) in hist.iter().enumerate() {
                        acc += c;
                        if acc as f64 >= target {
                            return v as f64;
                        }
                    }
                    255.0
                })
                .collect();
            centres.dedup();
            let closest = |centres: &[f64], v: f64| centres.iter().enumerate().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).map(|(j, _)| j).unwrap_or(0);
            for _ in 0..30 {
                let mut acc = vec![(0.0f64, 0.0f64); centres.len()];
                for (v, &c) in hist.iter().enumerate() {
                    if c == 0 {
                        continue;
                    }
                    let j = closest(&centres, v as f64);
                    acc[j].0 += v as f64 * c as f64;
                    acc[j].1 += c as f64;
                }
                for (c, a) in centres.iter_mut().zip(&acc) {
                    if a.1 > 0.0 {
                        *c = a.0 / a.1;
                    }
                }
            }
            let mut table = [0u16; 256];
            for (v, t) in table.iter_mut().enumerate() {
                *t = closest(&centres, v as f64) as u16;
            }
            for (i, l) in labels.iter_mut().enumerate() {
                if pic.opaque(i) {
                    *l = table[lum(pic.rgb(i)) as usize];
                }
            }
            (labels, centres.len())
        }
        TraceColors::Color => {
            let k = (opts.colors as usize).clamp(2, 256);
            let opaque: Vec<usize> = (0..n).filter(|i| pic.opaque(*i)).collect();
            // The colours come from what isn't a gradient (all of it when everything is).
            let flat: Vec<usize> = opaque.iter().copied().filter(|i| counts(*i)).collect();
            let from = if flat.is_empty() { &opaque } else { &flat };
            // More samples when more colours are asked for (rare colours still get theirs).
            let budget = 40_000usize.max(k * 400);
            let step = (from.len() / budget).max(1);
            let samples: Vec<[f32; 3]> = from.iter().step_by(step).map(|i| to_lab(pic.rgb(*i))).collect();
            let centres = kmeans(&samples, k);
            let table = lab_table(&centres);
            for i in opaque {
                labels[i] = table[table_index(pic.rgb(i))] as u16;
            }
            (labels, centres.len())
        }
    }
}

/// A majority filter: a pixel takes the label of six or more of its eight neighbours (stray pixels
/// and one-pixel spikes go; a square's corner, with three neighbours of its own, stays).
fn majority(labels: &mut [u16], w: usize, h: usize, passes: u32) {
    if w < 3 || h < 3 {
        return;
    }
    let mut out = labels.to_vec();
    for _ in 0..passes {
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                if labels[i] == REMOVED {
                    continue;
                }
                let mut counts: [(u16, u8); 9] = [(REMOVED, 0); 9];
                let mut used = 0;
                for dy in 0..3 {
                    for dx in 0..3 {
                        let l = labels[(y + dy - 1) * w + x + dx - 1];
                        if l == REMOVED || (dx == 1 && dy == 1) {
                            continue;
                        }
                        match counts[..used].iter_mut().find(|c| c.0 == l) {
                            Some(c) => c.1 += 1,
                            None => {
                                counts[used] = (l, 1);
                                used += 1;
                            }
                        }
                    }
                }
                if let Some(best) = counts[..used].iter().max_by_key(|c| c.1) {
                    if best.1 >= 6 && best.0 != labels[i] {
                        out[i] = best.0;
                    }
                }
            }
        }
        labels.copy_from_slice(&out);
    }
}

/// 4-connected components: each pixel's component, and for each component its first pixel (in
/// reading order), size and label. Components are numbered in the order of their first pixels.
fn components(labels: &[u16], w: usize, h: usize) -> (Vec<u32>, Vec<u32>, Vec<u32>, Vec<u16>) {
    let n = w * h;
    let mut comp = vec![OUT; n];
    let (mut first, mut size, mut label) = (vec![], vec![], vec![]);
    let mut stack: Vec<usize> = vec![];
    for start in 0..n {
        if comp[start] != OUT {
            continue;
        }
        let id = first.len() as u32;
        let l = labels[start];
        first.push(start as u32);
        label.push(l);
        let mut count = 0u32;
        comp[start] = id;
        stack.push(start);
        while let Some(p) = stack.pop() {
            count += 1;
            let (x, y) = (p % w, p / w);
            let mut visit = |q: usize| {
                if comp[q] == OUT && labels[q] == l {
                    comp[q] = id;
                    stack.push(q);
                }
            };
            if x > 0 {
                visit(p - 1);
            }
            if x + 1 < w {
                visit(p + 1);
            }
            if y > 0 {
                visit(p - w);
            }
            if y + 1 < h {
                visit(p + w);
            }
        }
        size.push(count);
    }
    (comp, first, size, label)
}

/// Specks smaller than `min_area` pixels take the label they share most border with (ties: the
/// nearest colour); repeated while specks merge into specks.
fn merge_specks(labels: &mut [u16], w: usize, h: usize, min_area: u32, labs: &[[f32; 3]], cancel: &AtomicBool) {
    if min_area <= 1 {
        return;
    }
    for _ in 0..6 {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let (comp, _first, size, clabel) = components(labels, w, h);
        let small: Vec<u32> = (0..size.len() as u32).filter(|c| size[*c as usize] < min_area).collect();
        if small.is_empty() || small.len() == size.len() {
            return;
        }
        let mut slot = vec![u32::MAX; size.len()];
        for (j, c) in small.iter().enumerate() {
            slot[*c as usize] = j as u32;
        }
        let mut pixels: Vec<Vec<u32>> = vec![vec![]; small.len()];
        for (p, c) in comp.iter().enumerate() {
            let s = slot[*c as usize];
            if s != u32::MAX {
                pixels[s as usize].push(p as u32);
            }
        }
        let mut order: Vec<usize> = (0..small.len()).collect();
        order.sort_by_key(|j| size[small[*j] as usize]);
        let mut changed = false;
        for j in order {
            let c = small[j];
            let own = clabel[c as usize];
            let mut counts: Vec<(u16, u32)> = vec![];
            for &p in &pixels[j] {
                let p = p as usize;
                let (x, y) = (p % w, p / w);
                let mut look = |q: usize| {
                    if comp[q] != c {
                        let l = labels[q];
                        match counts.iter_mut().find(|e| e.0 == l) {
                            Some(e) => e.1 += 1,
                            None => counts.push((l, 1)),
                        }
                    }
                };
                if x > 0 {
                    look(p - 1);
                }
                if x + 1 < w {
                    look(p + 1);
                }
                if y > 0 {
                    look(p - w);
                }
                if y + 1 < h {
                    look(p + w);
                }
            }
            let near = |l: u16| if l == REMOVED || own == REMOVED { f32::MAX } else { dist2(labs.get(l as usize).copied().unwrap_or([0.0; 3]), labs.get(own as usize).copied().unwrap_or([0.0; 3])) };
            let best = counts.iter().filter(|e| e.0 != own).max_by(|a, b| a.1.cmp(&b.1).then_with(|| near(b.0).total_cmp(&near(a.0))));
            if let Some(&(l, _)) = best {
                for &p in &pixels[j] {
                    labels[p as usize] = l;
                }
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

/// Leaves out the background: the label most common along the picture's edge (or `pick`), where
/// it touches the edge (`whole` = false) or everywhere.
fn remove_background(labels: &mut [u16], w: usize, h: usize, pick: Option<usize>, whole: bool) {
    let bg = match pick {
        Some(l) => l as u16,
        None => {
            let mut counts: HashMap<u16, u32> = HashMap::new();
            for x in 0..w {
                *counts.entry(labels[x]).or_default() += 1;
                *counts.entry(labels[(h - 1) * w + x]).or_default() += 1;
            }
            for y in 0..h {
                *counts.entry(labels[y * w]).or_default() += 1;
                *counts.entry(labels[y * w + w - 1]).or_default() += 1;
            }
            match counts.into_iter().filter(|(l, _)| *l != REMOVED).max_by_key(|(l, c)| (*c, u16::MAX - *l)) {
                Some((l, _)) => l,
                None => return,
            }
        }
    };
    if whole {
        for l in labels.iter_mut().filter(|l| **l == bg) {
            *l = REMOVED;
        }
        return;
    }
    let mut stack: Vec<usize> = vec![];
    let push = |p: usize, labels: &mut [u16], stack: &mut Vec<usize>| {
        if labels[p] == bg {
            labels[p] = REMOVED;
            stack.push(p);
        }
    };
    for x in 0..w {
        push(x, labels, &mut stack);
        push((h - 1) * w + x, labels, &mut stack);
    }
    for y in 0..h {
        push(y * w, labels, &mut stack);
        push(y * w + w - 1, labels, &mut stack);
    }
    while let Some(p) = stack.pop() {
        let (x, y) = (p % w, p / w);
        if x > 0 {
            push(p - 1, labels, &mut stack);
        }
        if x + 1 < w {
            push(p + 1, labels, &mut stack);
        }
        if y > 0 {
            push(p - w, labels, &mut stack);
        }
        if y + 1 < h {
            push(p + w, labels, &mut stack);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Outlines along the pixel edges

const DX: [i32; 4] = [1, 0, -1, 0];
const DY: [i32; 4] = [0, 1, 0, -1];

/// The region map seen from the corners of its pixels (the vertices of the outlines).
struct Grid<'a> {
    reg: &'a [u32],
    w: i32,
    h: i32,
}

impl Grid<'_> {
    #[inline]
    fn at(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            OUT
        } else {
            self.reg[(y * self.w + x) as usize]
        }
    }
    /// The regions on the right and on the left of the step from vertex (x, y) towards `d`
    /// (east, south, west, north; y grows downwards).
    #[inline]
    fn sides(&self, x: i32, y: i32, d: usize) -> (u32, u32) {
        match d {
            0 => (self.at(x, y), self.at(x, y - 1)),
            1 => (self.at(x - 1, y), self.at(x, y)),
            2 => (self.at(x - 1, y - 1), self.at(x - 1, y)),
            _ => (self.at(x, y - 1), self.at(x - 1, y - 1)),
        }
    }
    /// How many borders meet at a vertex: three or four make it a meeting point, where a shared
    /// stretch of border ends.
    #[inline]
    fn degree(&self, x: i32, y: i32) -> u8 {
        let (tl, tr, bl, br) = (self.at(x - 1, y - 1), self.at(x, y - 1), self.at(x - 1, y), self.at(x, y));
        (tl != tr) as u8 + (bl != br) as u8 + (tl != bl) as u8 + (tr != br) as u8
    }
}

/// One closed outline: the region on its right, where it starts, its steps and twice its signed
/// area (positive round the outside of a region, negative round a hole).
struct Loop {
    region: u32,
    x0: i32,
    y0: i32,
    dirs: Vec<u8>,
    area2: i64,
}

impl Loop {
    fn vertices(&self) -> Vec<(i32, i32)> {
        let mut v = Vec::with_capacity(self.dirs.len());
        let (mut x, mut y) = (self.x0, self.y0);
        for d in &self.dirs {
            v.push((x, y));
            x += DX[*d as usize];
            y += DY[*d as usize];
        }
        v
    }
}

/// Every region's outlines (the outside and each hole), walking with the region on the right and
/// turning right first at every vertex (regions are 4-connected). `twin` gets, for each region,
/// the outline running along the top edge of its first pixel from above (the region it lies in or
/// next to).
fn trace_loops(g: &Grid, first: &[u32], twin: &mut [u32], cancel: &AtomicBool) -> Option<Vec<Loop>> {
    let (w, h) = (g.w, g.h);
    let vw = (w + 1) as usize;
    let mut seen = vec![0u64; ((vw * (h as usize + 1)) * 4).div_ceil(64)];
    let idx = |x: i32, y: i32, d: usize| (y as usize * vw + x as usize) * 4 + d;
    let mut loops = vec![];
    for y in 0..=h {
        if y % 64 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        for x in 0..=w {
            for d in 0..4usize {
                let (r, l) = g.sides(x, y, d);
                if r == OUT || r == l {
                    continue;
                }
                let i = idx(x, y, d);
                if (seen[i >> 6] >> (i & 63)) & 1 != 0 {
                    continue;
                }
                let id = loops.len() as u32;
                let (mut cx, mut cy, mut cd) = (x, y, d);
                let mut dirs = vec![];
                let mut area2 = 0i64;
                loop {
                    let i = idx(cx, cy, cd);
                    seen[i >> 6] |= 1 << (i & 63);
                    if cd == 2 {
                        // Westwards along the top of pixel (cx - 1, cy): the twin of that pixel's
                        // top edge when it is its region's first pixel.
                        let (px, py) = (cx - 1, cy);
                        if px >= 0 && py < h {
                            let p = (py * w + px) as usize;
                            let rl = g.reg[p];
                            if rl != OUT && first[rl as usize] == p as u32 {
                                twin[rl as usize] = id;
                            }
                        }
                    }
                    dirs.push(cd as u8);
                    area2 += cx as i64 * DY[cd] as i64 - cy as i64 * DX[cd] as i64;
                    cx += DX[cd];
                    cy += DY[cd];
                    let mut nd = usize::MAX;
                    for t in [1usize, 0, 3] {
                        let c = (cd + t) % 4;
                        let (rr, ll) = g.sides(cx, cy, c);
                        if rr == r && ll != r {
                            nd = c;
                            break;
                        }
                    }
                    if nd == usize::MAX || (cx == x && cy == y && nd == d) {
                        break;
                    }
                    cd = nd;
                }
                loops.push(Loop { region: r, x0: x, y0: y, dirs, area2 });
            }
        }
    }
    Some(loops)
}

/// A curve segment of a traced outline.
#[derive(Clone, Copy, Debug)]
enum Seg {
    Line(Point, Point),
    Cubic(Point, Point, Point, Point),
}

impl Seg {
    fn rev(self) -> Seg {
        match self {
            Seg::Line(a, b) => Seg::Line(b, a),
            Seg::Cubic(a, b, c, d) => Seg::Cubic(d, c, b, a),
        }
    }
    fn start(&self) -> Point {
        match self {
            Seg::Line(a, _) | Seg::Cubic(a, ..) => *a,
        }
    }
}

fn reversed(segs: &[Seg]) -> Vec<Seg> {
    segs.iter().rev().map(|s| s.rev()).collect()
}

/// How outlines are smoothed and fitted (from Detail, Smoothing and Corners).
struct FitParams {
    /// Corners are measured over this many pixels on each side.
    k: usize,
    corner_cos: f64,
    sigma: f64,
    tol: f64,
}

impl FitParams {
    fn new(opts: &TraceOpts) -> FitParams {
        let lerp = |a: f64, b: f64, t: f32| a + (b - a) * (t.clamp(0.0, 100.0) as f64 / 100.0);
        let angle = lerp(125.0, 35.0, opts.corners).to_radians();
        FitParams { k: (2.0 + opts.smooth.clamp(0.0, 100.0) as f64 / 100.0 * 4.0).round() as usize, corner_cos: angle.cos(), sigma: lerp(0.7, 3.6, opts.smooth), tol: lerp(2.2, 0.3, opts.detail) }
    }
}

fn pack(v: (i32, i32)) -> u64 {
    ((v.1 as u32 as u64) << 32) | v.0 as u32 as u64
}

fn to_pt(v: (i32, i32)) -> Point {
    Point::new(v.0 as f64, v.1 as f64)
}

/// Where a sequence of points turns sharper than the corner angle (local sharpest turns).
fn find_corners(pts: &[Point], closed: bool, k: usize, cos_t: f64) -> Vec<usize> {
    let n = pts.len();
    if n < 3 {
        return vec![];
    }
    let k = k.min(((n - 1) / 2).max(1));
    let get = |i: isize| -> Point {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let range = if closed { 0..n } else { 1..n - 1 };
    let turn = |i: usize, k: usize| -> Option<f64> {
        let a = get(i as isize) - get(i as isize - k as isize);
        let b = get(i as isize + k as isize) - get(i as isize);
        let (la, lb) = (a.hypot(), b.hypot());
        (la > 1e-9 && lb > 1e-9).then(|| a.dot(b) / (la * lb))
    };
    let k2 = (2 * k).min(((n - 1) / 2).max(1));
    let mut sharp = vec![0.0f64; n];
    for i in range.clone() {
        let Some(c) = turn(i, k) else { continue };
        if c < cos_t && turn(i, k2).is_some_and(|c2| c2 < cos_t.max(0.0) + 0.25) {
            sharp[i] = 1.0 - c;
        }
    }
    let mut out = vec![];
    for i in range {
        if sharp[i] <= 0.0 {
            continue;
        }
        let mut best = true;
        'look: for j in 1..=k as isize {
            for s in [-j, j] {
                let q = i as isize + s;
                let q = if closed {
                    q.rem_euclid(n as isize) as usize
                } else if q < 0 || q >= n as isize {
                    continue;
                } else {
                    q as usize
                };
                // The sharpest wins; between equals, the first.
                if sharp[q] > sharp[i] || (sharp[q] == sharp[i] && q < i) {
                    best = false;
                    break 'look;
                }
            }
        }
        if best {
            out.push(i);
        }
    }
    out
}

/// Gaussian smoothing of a run whose two ends stay put (the window shrinks near them, evenly on
/// both sides, so points don't slide along the line).
fn smooth_run(pts: &mut [Point], sigma: f64) {
    let n = pts.len();
    if n < 3 || sigma <= 0.0 {
        return;
    }
    let r = (2.0 * sigma).ceil() as isize;
    let weights: Vec<f64> = (-r..=r).map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp()).collect();
    let src = pts.to_vec();
    for i in 1..n - 1 {
        let rr = r.min(i as isize).min((n - 1 - i) as isize);
        let (mut acc, mut ws) = (Vec2::ZERO, 0.0);
        for j in -rr..=rr {
            let wgt = weights[(j + r) as usize];
            acc += src[(i as isize + j) as usize].to_vec2() * wgt;
            ws += wgt;
        }
        pts[i] = (acc / ws).to_point();
    }
}

/// Gaussian smoothing round a closed ring of points.
fn smooth_ring(pts: &mut [Point], sigma: f64) {
    let n = pts.len();
    if n < 4 || sigma <= 0.0 {
        return;
    }
    let r = ((2.0 * sigma).ceil() as isize).min(n as isize / 2 - 1).max(1);
    let weights: Vec<f64> = (-r..=r).map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp()).collect();
    let ws: f64 = weights.iter().sum();
    let src = pts.to_vec();
    for (i, p) in pts.iter_mut().enumerate() {
        let mut acc = Vec2::ZERO;
        for j in -r..=r {
            acc += src[(i as isize + j).rem_euclid(n as isize) as usize].to_vec2() * weights[(j + r) as usize];
        }
        *p = (acc / ws).to_point();
    }
}

/// The direction from `pts[0]` into the run, measured a few points along.
fn start_tangent(pts: &[Point]) -> Vec2 {
    let n = pts.len();
    for m in [3usize, 2, 1] {
        if m < n {
            let v = pts[m] - pts[0];
            if v.hypot() > 1e-9 {
                return v.normalize();
            }
        }
    }
    Vec2::new(1.0, 0.0)
}

/// Fits a stretch of border: corners found, the runs between them smoothed and fitted with
/// Béziers (open: its two ends stay put).
fn fit_chain(raw: &[Point], closed: bool, fp: &FitParams) -> Vec<Seg> {
    let n = raw.len();
    let mut out = vec![];
    if n < 2 {
        return out;
    }
    if !closed && n == 2 {
        out.push(Seg::Line(raw[0], raw[1]));
        return out;
    }
    let corners = find_corners(raw, closed, fp.k, fp.corner_cos);
    if closed && corners.is_empty() {
        // A smooth closed curve (a dot, a ring): smoothed round, fitted from its first point
        // with the same tangent at both ends.
        let mut pts = raw.to_vec();
        smooth_ring(&mut pts, fp.sigma);
        let t = (pts[1] - pts[n - 1]).normalize();
        let t = if t.is_finite() { t } else { Vec2::new(1.0, 0.0) };
        pts.push(pts[0]);
        schneider(&pts, t, -t, fp.tol, &mut out, 0);
        return out;
    }
    // The fixed points: the ends (open) and the corners.
    let mut fixed: Vec<usize> = if closed { corners } else { std::iter::once(0).chain(corners).chain(std::iter::once(n - 1)).collect() };
    fixed.dedup();
    let runs: Vec<Vec<Point>> = if closed {
        let m = fixed.len();
        (0..m)
            .map(|j| {
                let (a, b) = (fixed[j], fixed[(j + 1) % m]);
                let len = if b > a { b - a } else { b + n - a };
                (0..=len).map(|t| raw[(a + t) % n]).collect()
            })
            .collect()
    } else {
        fixed.windows(2).map(|w| raw[w[0]..=w[1]].to_vec()).collect()
    };
    for mut run in runs {
        if run.len() < 2 {
            continue;
        }
        if run.len() == 2 {
            out.push(Seg::Line(run[0], run[1]));
            continue;
        }
        smooth_run(&mut run, fp.sigma);
        let t1 = start_tangent(&run);
        let back: Vec<Point> = run.iter().rev().copied().collect();
        let t2 = start_tangent(&back);
        schneider(&run, t1, t2, fp.tol, &mut out, 0);
    }
    out
}

/// Philip Schneider's curve fitting (Graphics Gems, 1990): one cubic through the points with the
/// given end tangents by least squares, re-parameterised with Newton's method, split at the worst
/// point when it misses by more than `tol`.
fn schneider(pts: &[Point], t1: Vec2, t2: Vec2, tol: f64, out: &mut Vec<Seg>, depth: u32) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    if n == 2 {
        out.push(Seg::Line(pts[0], pts[1]));
        return;
    }
    let tol2 = tol * tol;
    let mut u = chord_params(pts);
    let mut bez = generate(pts, &u, t1, t2);
    let (mut err, mut split) = max_error(pts, &bez, &u);
    if err <= tol2 {
        push_seg(bez, tol, out);
        return;
    }
    if err <= tol2 * 16.0 {
        for _ in 0..4 {
            u = reparameterize(pts, &u, &bez);
            bez = generate(pts, &u, t1, t2);
            let (e, s) = max_error(pts, &bez, &u);
            err = e;
            split = s;
            if err <= tol2 {
                push_seg(bez, tol, out);
                return;
            }
        }
    }
    if depth > 40 || n < 4 {
        push_seg(bez, tol, out);
        return;
    }
    let split = split.clamp(1, n - 2);
    let tc = (pts[split - 1] - pts[split + 1]).normalize();
    let tc = if tc.is_finite() { tc } else { (pts[split - 1] - pts[split]).normalize() };
    schneider(&pts[..=split], t1, tc, tol, out, depth + 1);
    schneider(&pts[split..], -tc, t2, tol, out, depth + 1);
}

fn chord_params(pts: &[Point]) -> Vec<f64> {
    let mut u = Vec::with_capacity(pts.len());
    u.push(0.0);
    for i in 1..pts.len() {
        let d = u[i - 1] + (pts[i] - pts[i - 1]).hypot();
        u.push(d);
    }
    let total = *u.last().unwrap_or(&1.0);
    if total > 0.0 {
        for v in &mut u {
            *v /= total;
        }
    }
    u
}

fn bez_at(b: &[Point; 4], t: f64) -> Point {
    let mt = 1.0 - t;
    let (a, c, d, e) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
    Point::new(a * b[0].x + c * b[1].x + d * b[2].x + e * b[3].x, a * b[0].y + c * b[1].y + d * b[2].y + e * b[3].y)
}

fn generate(pts: &[Point], u: &[f64], t1: Vec2, t2: Vec2) -> [Point; 4] {
    let (p0, p3) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let mt = 1.0 - t;
        let (b0, b1, b2, b3) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
        let (a1, a2) = (t1 * b1, t2 * b2);
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        let tmp = p.to_vec2() - (p0.to_vec2() * (b0 + b1) + p3.to_vec2() * (b2 + b3));
        x0 += a1.dot(tmp);
        x1 += a2.dot(tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let seg = (p3 - p0).hypot();
    let (mut al1, mut al2) = if det.abs() > 1e-12 { ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det) } else { (seg / 3.0, seg / 3.0) };
    let eps = 1e-6 * seg;
    if al1 < eps || al2 < eps || !al1.is_finite() || !al2.is_finite() {
        al1 = seg / 3.0;
        al2 = seg / 3.0;
    }
    [p0, p0 + t1 * al1, p3 + t2 * al2, p3]
}

fn max_error(pts: &[Point], b: &[Point; 4], u: &[f64]) -> (f64, usize) {
    let mut best = (0.0, pts.len() / 2);
    for i in 1..pts.len() - 1 {
        let d = (bez_at(b, u[i]) - pts[i]).hypot2();
        if d > best.0 {
            best = (d, i);
        }
    }
    best
}

fn reparameterize(pts: &[Point], u: &[f64], b: &[Point; 4]) -> Vec<f64> {
    let d1 = [b[1] - b[0], b[2] - b[1], b[3] - b[2]].map(|v| v * 3.0);
    let d2 = [d1[1] - d1[0], d1[2] - d1[1]].map(|v| v * 2.0);
    pts.iter()
        .zip(u)
        .map(|(p, &t)| {
            let q = bez_at(b, t);
            let mt = 1.0 - t;
            let q1 = d1[0] * (mt * mt) + d1[1] * (2.0 * mt * t) + d1[2] * (t * t);
            let q2 = d2[0] * mt + d2[1] * t;
            let diff = q - *p;
            let num = diff.dot(q1);
            let den = q1.dot(q1) + diff.dot(q2);
            if den.abs() < 1e-12 {
                t
            } else {
                (t - num / den).clamp(0.0, 1.0)
            }
        })
        .collect()
}

/// A fitted cubic, or a line when it runs straight.
fn push_seg(b: [Point; 4], tol: f64, out: &mut Vec<Seg>) {
    let chord = b[3] - b[0];
    let len = chord.hypot();
    if len < 1e-9 {
        out.push(Seg::Cubic(b[0], b[1], b[2], b[3]));
        return;
    }
    let nrm = Vec2::new(-chord.y, chord.x) / len;
    let lin = (0.3 * tol).max(0.15);
    let (d1, d2) = ((b[1] - b[0]).dot(nrm).abs(), (b[2] - b[0]).dot(nrm).abs());
    let (s1, s2) = ((b[1] - b[0]).dot(chord) / (len * len), (b[2] - b[0]).dot(chord) / (len * len));
    if d1 < lin && d2 < lin && (-0.05..=1.05).contains(&s1) && (-0.05..=1.05).contains(&s2) {
        out.push(Seg::Line(b[0], b[3]));
    } else {
        out.push(Seg::Cubic(b[0], b[1], b[2], b[3]));
    }
}

/// The fitted stretches of border, each fitted once and shared by the two regions it separates.
struct Chains<'a> {
    g: &'a Grid<'a>,
    fp: &'a FitParams,
    cache: HashMap<[u64; 4], Arc<Vec<Seg>>>,
    /// Sub-pixel edges: the picture and each region's mean colour (None: pixel corners).
    refine: Option<(&'a Picture, &'a [[f32; 3]])>,
}

impl Chains<'_> {
    fn fitted(&mut self, key: [u64; 4], sides: (u32, u32), pts: impl FnOnce() -> (Vec<Point>, bool)) -> Arc<Vec<Seg>> {
        if let Some(s) = self.cache.get(&key) {
            return s.clone();
        }
        let (mut p, closed) = pts();
        if let Some((pic, cols)) = self.refine {
            let (r, l) = sides;
            if let (Some(cr), Some(cl)) = (cols.get(r as usize), cols.get(l as usize)) {
                refine_chain(&mut p, closed, pic, *cr, *cl);
            }
        }
        let s = Arc::new(fit_chain(&p, closed, self.fp));
        self.cache.insert(key, s.clone());
        s
    }

    /// A region's outline as curve segments; the stretches next to a region for which `under`
    /// is true are moved `delta` pixels under it (so no seam shows where it overlaps them).
    fn outline(&mut self, lp: &Loop, under: &dyn Fn(u32) -> bool, delta: f64) -> Vec<Seg> {
        let v = lp.vertices();
        let n = v.len();
        if n == 0 {
            return vec![];
        }
        let left_of = |i: usize| self.g.sides(v[i % n].0, v[i % n].1, lp.dirs[i % n] as usize).1;
        let junctions: Vec<usize> = (0..n).filter(|i| self.g.degree(v[*i].0, v[*i].1) >= 3).collect();
        if junctions.is_empty() {
            // A closed stretch: one canonical start (its smallest vertex) and direction.
            let m = (0..n).min_by_key(|i| pack(v[*i])).unwrap_or(0);
            let (next, prev) = (v[(m + 1) % n], v[(m + n - 1) % n]);
            let fwd = pack(next) < pack(prev);
            let key = [pack(v[m]), pack(next).min(pack(prev)), u64::MAX, 0];
            // The regions on the right and the left of the walk as it is fitted.
            let sides = if fwd { (lp.region, left_of(0)) } else { (left_of(0), lp.region) };
            let segs = self.fitted(key, sides, || {
                let pts: Vec<Point> = (0..n).map(|t| to_pt(if fwd { v[(m + t) % n] } else { v[(m + n - t) % n] })).collect();
                (pts, true)
            });
            let segs = if fwd { segs.to_vec() } else { reversed(&segs) };
            return if under(left_of(0)) { offset_left(&segs, delta) } else { segs };
        }
        let mut out = vec![];
        let jn = junctions.len();
        for j in 0..jn {
            let a = junctions[j];
            let b = if j + 1 < jn { junctions[j + 1] } else { junctions[0] + n };
            let at = |t: usize| v[t % n];
            let kf = [pack(at(a)), pack(at(a + 1))];
            let kr = [pack(at(b)), pack(at(b - 1))];
            let fwd = kf <= kr;
            let key = if fwd { [kf[0], kf[1], kr[0], kr[1]] } else { [kr[0], kr[1], kf[0], kf[1]] };
            let sides = if fwd { (lp.region, left_of(a)) } else { (left_of(a), lp.region) };
            let segs = self.fitted(key, sides, || {
                let mut pts: Vec<Point> = (a..=b).map(|t| to_pt(at(t))).collect();
                if !fwd {
                    pts.reverse();
                }
                (pts, false)
            });
            let segs = if fwd { segs.to_vec() } else { reversed(&segs) };
            if under(left_of(a)) {
                out.extend(offset_left(&segs, delta));
            } else {
                out.extend(segs);
            }
        }
        out
    }
}

/// Segments moved `d` to the left of their direction (the neighbour's side of an outline that
/// keeps its region on the right): Tiller and Hanson's offset of each cubic's control polygon.
fn offset_left(segs: &[Seg], d: f64) -> Vec<Seg> {
    let nl = |t: Vec2| -> Vec2 {
        let t = t.normalize();
        if t.is_finite() {
            Vec2::new(t.y, -t.x) * d
        } else {
            Vec2::ZERO
        }
    };
    segs.iter()
        .map(|s| match *s {
            Seg::Line(a, b) => {
                let n = nl(b - a);
                Seg::Line(a + n, b + n)
            }
            Seg::Cubic(a, c1, c2, b) => {
                let t0 = if (c1 - a).hypot() > 1e-9 { c1 - a } else if (c2 - a).hypot() > 1e-9 { c2 - a } else { b - a };
                let t1 = if (b - c2).hypot() > 1e-9 { b - c2 } else if (b - c1).hypot() > 1e-9 { b - c1 } else { b - a };
                let (n0, n1) = (nl(t0), nl(t1));
                Seg::Cubic(a + n0, c1 + n0, c2 + n1, b + n1)
            }
        })
        .collect()
}

fn add_loop(b: &mut BezPath, segs: &[Seg]) -> usize {
    let Some(first) = segs.first() else { return 0 };
    b.move_to(first.start());
    let mut at = first.start();
    let mut count = segs.len();
    for s in segs {
        if (s.start() - at).hypot() > 1e-6 {
            b.line_to(s.start());
            count += 1;
        }
        match *s {
            Seg::Line(_, p) => {
                b.line_to(p);
                at = p;
            }
            Seg::Cubic(_, c1, c2, p) => {
                b.curve_to(c1, c2, p);
                at = p;
            }
        }
    }
    b.close_path();
    count
}

/// Running sums of a set of pixels' positions and colours (for the gradient that fits them).
#[derive(Clone, Copy, Default)]
struct Moments {
    n: f64,
    x: f64,
    y: f64,
    xx: f64,
    xy: f64,
    yy: f64,
    c: [f64; 3],
    xc: [f64; 3],
    yc: [f64; 3],
}

impl Moments {
    fn add(&mut self, x: f64, y: f64, c: [u8; 3]) {
        self.n += 1.0;
        self.x += x;
        self.y += y;
        self.xx += x * x;
        self.xy += x * y;
        self.yy += y * y;
        for k in 0..3 {
            let v = c[k] as f64;
            self.c[k] += v;
            self.xc[k] += x * v;
            self.yc[k] += y * v;
        }
    }
    fn merge(&mut self, o: &Moments) {
        self.n += o.n;
        self.x += o.x;
        self.y += o.y;
        self.xx += o.xx;
        self.xy += o.xy;
        self.yy += o.yy;
        for k in 0..3 {
            self.c[k] += o.c[k];
            self.xc[k] += o.xc[k];
            self.yc[k] += o.yc[k];
        }
    }
    /// Where the pixels are centred and the direction their colour changes most along (the main
    /// axis of the colour slopes fitted by least squares).
    fn direction(&self) -> Option<(Point, Vec2)> {
        if self.n < 2.0 {
            return None;
        }
        let n = self.n;
        let (mx, my) = (self.x / n, self.y / n);
        let (cxx, cxy, cyy) = (self.xx / n - mx * mx, self.xy / n - mx * my, self.yy / n - my * my);
        let det = cxx * cyy - cxy * cxy;
        if det.abs() < 1e-9 {
            return None;
        }
        let (mut a, mut b, mut d) = (0.0, 0.0, 0.0);
        for k in 0..3 {
            let mean = self.c[k] / n;
            let (sx, sy) = (self.xc[k] / n - mx * mean, self.yc[k] / n - my * mean);
            let g = Vec2::new((sx * cyy - sy * cxy) / det, (cxx * sy - cxy * sx) / det);
            a += g.x * g.x;
            b += g.x * g.y;
            d += g.y * g.y;
        }
        if a + d < 1e-12 {
            return None;
        }
        let ang = 0.5 * (2.0 * b).atan2(a - d);
        Some((Point::new(mx, my), Vec2::new(ang.cos(), ang.sin())))
    }
    /// The linear gradient that best follows the colours, when they change enough across the
    /// region (else None).
    fn gradient(&self) -> Option<TFill> {
        if self.n < 50.0 {
            return None;
        }
        let n = self.n;
        let (mx, my) = (self.x / n, self.y / n);
        let (cxx, cxy, cyy) = (self.xx / n - mx * mx, self.xy / n - mx * my, self.yy / n - my * my);
        let det = cxx * cyy - cxy * cxy;
        if det.abs() < 1e-9 {
            return None;
        }
        let mut grads = [Vec2::ZERO; 3];
        let mut mean = [0.0; 3];
        for k in 0..3 {
            mean[k] = self.c[k] / n;
            let (sx, sy) = (self.xc[k] / n - mx * mean[k], self.yc[k] / n - my * mean[k]);
            grads[k] = Vec2::new((sx * cyy - sy * cxy) / det, (cxx * sy - cxy * sx) / det);
        }
        // The direction the colour changes most: the main axis of Σ g gᵀ.
        let (mut a, mut b, mut d) = (0.0, 0.0, 0.0);
        for g in &grads {
            a += g.x * g.x;
            b += g.x * g.y;
            d += g.y * g.y;
        }
        let ang = 0.5 * (2.0 * b).atan2(a - d);
        let dir = Vec2::new(ang.cos(), ang.sin());
        let spread = (dir.x * dir.x * cxx + 2.0 * dir.x * dir.y * cxy + dir.y * dir.y * cyy).max(0.0).sqrt() * 1.7;
        if spread < 1.0 {
            return None;
        }
        let ends = |s: f64| -> [f64; 3] { [0, 1, 2].map(|k| (mean[k] + grads[k].dot(dir) * s).clamp(0.0, 255.0)) };
        let (c0, c1) = (ends(-spread), ends(spread));
        let diff = (0..3).map(|k| (c0[k] - c1[k]).abs()).fold(0.0, f64::max);
        if diff < 14.0 {
            return None;
        }
        let rgba = |c: [f64; 3]| Rgba::rgb(c[0].round() as u8, c[1].round() as u8, c[2].round() as u8);
        let centre = Point::new(mx + 0.5, my + 0.5);
        Some(TFill::Linear { a: centre - dir * spread, b: centre + dir * spread, c0: rgba(c0), c1: rgba(c1) })
    }
}

// ---------------------------------------------------------------------------------------------
// Gradients found in the picture

/// A gradient zone: pixels where the colour changes only gently from one to the next (no edge
/// inside them) yet across a real range of colour, and the gradient that paints them.
struct Zone {
    pixels: Vec<u32>,
    fill: TFill,
    mean: [u8; 3],
}

/// The colour along a direction (or out from a centre) through a zone, in bins.
struct Profile {
    lo: f64,
    hi: f64,
    /// Each bin's mean colour (sRGB).
    cols: Vec<[f64; 3]>,
    /// How far the pixels are from the gradient (ΔE, root mean square) and how much colour it
    /// spans (ΔE).
    rms: f32,
    span: f32,
}

const BINS: usize = 32;

fn rgb8(c: [f64; 3]) -> [u8; 3] {
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// The colour along `t` (the pixels' value of a position function) through the zone `px`.
fn profile(pic: &Picture, lab: &[[f32; 3]], px: &[u32], ts: &[f64]) -> Option<Profile> {
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for &t in ts {
        lo = lo.min(t);
        hi = hi.max(t);
    }
    if !(hi - lo >= 4.0) {
        return None;
    }
    let bin = |t: f64| (((t - lo) / (hi - lo)) * BINS as f64).floor().clamp(0.0, (BINS - 1) as f64) as usize;
    let mut acc = vec![[0.0f64; 4]; BINS];
    for (i, &p) in px.iter().enumerate() {
        let c = pic.rgb(p as usize);
        let a = &mut acc[bin(ts[i])];
        a[0] += c[0] as f64;
        a[1] += c[1] as f64;
        a[2] += c[2] as f64;
        a[3] += 1.0;
    }
    // Empty bins take their colour from the nearest bins that have pixels.
    let known: Vec<usize> = (0..BINS).filter(|b| acc[*b][3] > 0.0).collect();
    if known.len() < 2 {
        return None;
    }
    let mut cols = vec![[0.0f64; 3]; BINS];
    for b in 0..BINS {
        let a = acc[b];
        cols[b] = if a[3] > 0.0 {
            [a[0] / a[3], a[1] / a[3], a[2] / a[3]]
        } else {
            let before = known.iter().rev().find(|k| **k < b).copied();
            let after = known.iter().find(|k| **k > b).copied();
            let mean = |k: usize| [acc[k][0] / acc[k][3], acc[k][1] / acc[k][3], acc[k][2] / acc[k][3]];
            match (before, after) {
                (Some(x), Some(y)) => {
                    let f = (b - x) as f64 / (y - x) as f64;
                    let (cx, cy) = (mean(x), mean(y));
                    [0, 1, 2].map(|k| cx[k] + (cy[k] - cx[k]) * f)
                }
                (Some(x), None) => mean(x),
                (None, Some(y)) => mean(y),
                (None, None) => [0.0; 3],
            }
        };
    }
    let labs: Vec<[f32; 3]> = cols.iter().map(|c| to_lab(rgb8(*c))).collect();
    // The colour the gradient gives at t, between the bins' middles.
    let lab_at = |t: f64| -> [f32; 3] {
        let u = ((t - lo) / (hi - lo) * BINS as f64 - 0.5).clamp(0.0, (BINS - 1) as f64);
        let i = u.floor() as usize;
        let j = (i + 1).min(BINS - 1);
        let f = (u - i as f64) as f32;
        [0, 1, 2].map(|k| labs[i][k] + (labs[j][k] - labs[i][k]) * f)
    };
    let stride = (px.len() / 60_000).max(1);
    let (mut err, mut cnt) = (0.0f64, 0.0f64);
    for i in (0..px.len()).step_by(stride) {
        err += dist2(lab[px[i] as usize], lab_at(ts[i])) as f64;
        cnt += 1.0;
    }
    let rms = (err / cnt.max(1.0)).sqrt() as f32;
    let span = (0..BINS).map(|b| dist2(labs[b], labs[0]).max(dist2(labs[b], labs[BINS - 1]))).fold(0.0f32, f32::max).sqrt();
    Some(Profile { lo, hi, cols, rms, span })
}

/// A profile's colours as gradient stops (0..1 between `from` and 1): the ends, and the bins
/// that the colour turns at, up to `max` stops.
fn stops_of(cols: &[[f64; 3]], from: f64, max: usize, grey: bool) -> Vec<(f32, Rgba)> {
    let n = cols.len();
    let pos = |i: usize| -> f64 {
        let t = if i == 0 {
            0.0
        } else if i == n - 1 {
            1.0
        } else {
            (i as f64 + 0.5) / n as f64
        };
        from + (1.0 - from) * t
    };
    let labs: Vec<[f32; 3]> = cols.iter().map(|c| to_lab(rgb8(*c))).collect();
    let mut keep = vec![0, n - 1];
    while keep.len() < max.clamp(2, 8) {
        let mut worst = (2.4f32, None);
        for seg in keep.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            for i in a + 1..b {
                let f = ((pos(i) - pos(a)) / (pos(b) - pos(a)).max(1e-9)) as f32;
                let mix = [0, 1, 2].map(|k| labs[a][k] + (labs[b][k] - labs[a][k]) * f);
                let d = dist2(mix, labs[i]).sqrt();
                if d > worst.0 {
                    worst = (d, Some(i));
                }
            }
        }
        match worst.1 {
            Some(i) => {
                keep.push(i);
                keep.sort_unstable();
            }
            None => break,
        }
    }
    keep.iter()
        .map(|&i| {
            let c = rgb8(cols[i]);
            let c = if grey { [lum(c); 3] } else { c };
            (pos(i) as f32, Rgba::rgb(c[0], c[1], c[2]))
        })
        .collect()
}

/// The gradient that paints a zone: linear along the way its colour changes most, or radial
/// round its lightest or darkest spot when that follows the picture better. None when the zone
/// is one flat colour or no gradient follows it closely.
fn fit_zone(pic: &Picture, lab: &[[f32; 3]], px: &[u32], w: usize, opts: &TraceOpts) -> Option<Zone> {
    let at = |p: u32| ((p as usize % w) as f64 + 0.5, (p as usize / w) as f64 + 0.5);
    let mut mo = Moments::default();
    let mut sum = [0.0f64; 3];
    for &p in px {
        let c = pic.rgb(p as usize);
        let (x, y) = at(p);
        mo.add(x, y, c);
        for k in 0..3 {
            sum[k] += c[k] as f64;
        }
    }
    let m = px.len() as f64;
    let mean = rgb8(sum.map(|v| v / m));
    let (centre, dir) = mo.direction()?;
    let lin_t: Vec<f64> = px.iter().map(|&p| {
        let (x, y) = at(p);
        (x - centre.x) * dir.x + (y - centre.y) * dir.y
    }).collect();
    let linear = profile(pic, lab, px, &lin_t);
    // Radial: round the lightest and round the darkest spot (the mean place of their 3 %).
    let mut radial: Option<(Point, Profile)> = None;
    if opts.gradient_radial && px.len() >= 400 {
        let mut ls: Vec<f32> = px.iter().map(|p| lab[*p as usize][0]).collect();
        let k = (ls.len() / 33).max(1);
        let (_, low, _) = ls.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
        let low = *low;
        let kk = ls.len() - 1 - k;
        let (_, high, _) = ls.select_nth_unstable_by(kk, |a, b| a.total_cmp(b));
        let high = *high;
        for spot in [true, false] {
            let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
            for &p in px {
                let l = lab[p as usize][0];
                if (spot && l >= high) || (!spot && l <= low) {
                    let (x, y) = at(p);
                    sx += x;
                    sy += y;
                    n += 1.0;
                }
            }
            if n < 1.0 {
                continue;
            }
            let c = Point::new(sx / n, sy / n);
            let ts: Vec<f64> = px.iter().map(|&p| {
                let (x, y) = at(p);
                (x - c.x).hypot(y - c.y)
            }).collect();
            if let Some(pr) = profile(pic, lab, px, &ts) {
                if radial.as_ref().is_none_or(|(_, best)| pr.rms < best.rms) {
                    radial = Some((c, pr));
                }
            }
        }
    }
    let loose = opts.gradient_soft.clamp(0.0, 100.0) / 100.0;
    let fits = 2.5 + loose * 4.5;
    let stops = opts.gradient_stops.clamp(2, 8) as usize;
    let grey = opts.mode == TraceColors::Gray;
    let use_radial = match (&linear, &radial) {
        (Some(l), Some((_, r))) => r.rms < l.rms * 0.8,
        (None, Some(_)) => true,
        _ => false,
    };
    let fill = if use_radial {
        let (c, pr) = radial?;
        if pr.rms > fits || pr.span < 8.0 {
            return None;
        }
        let from = (pr.lo / pr.hi.max(1e-9)).clamp(0.0, 0.95);
        TFill::Gradient { radial: true, a: c, b: c + Vec2::new(pr.hi, 0.0), stops: stops_of(&pr.cols, from, stops, grey) }
    } else {
        let pr = linear?;
        if pr.rms > fits || pr.span < 8.0 {
            return None;
        }
        TFill::Gradient { radial: false, a: centre + dir * pr.lo, b: centre + dir * pr.hi, stops: stops_of(&pr.cols, 0.0, stops, grey) }
    };
    Some(Zone { pixels: px.to_vec(), fill, mean: if grey { [lum(mean); 3] } else { mean } })
}

/// The gradients in a picture: areas joined pixel to pixel by gentle colour changes (an edge
/// stops them), large enough, whose colour spans a real range and follows a linear or radial
/// gradient closely.
fn find_zones(pic: &Picture, opts: &TraceOpts, cancel: &AtomicBool) -> Option<Vec<Zone>> {
    let (w, h) = (pic.w as usize, pic.h as usize);
    let n = w * h;
    if w < 8 || h < 8 {
        return Some(vec![]);
    }
    let lab: Vec<[f32; 3]> = (0..n).map(|i| to_lab(pic.rgb(i))).collect();
    // How much the colour may change from a pixel to the next on a gradient (ΔE).
    let step = 1.2 + opts.gradient_soft.clamp(0.0, 100.0) / 100.0 * 4.8;
    let step2 = step * step;
    let min_area = (n / 400).max(300);
    let mut seen = vec![false; n];
    let mut zones = vec![];
    let mut stack: Vec<u32> = vec![];
    let mut members: Vec<u32> = vec![];
    for s in 0..n {
        if seen[s] || !pic.opaque(s) {
            continue;
        }
        if s % (w * 32) == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        seen[s] = true;
        stack.clear();
        members.clear();
        stack.push(s as u32);
        while let Some(p) = stack.pop() {
            let p = p as usize;
            members.push(p as u32);
            let (x, y) = (p % w, p / w);
            let lp = lab[p];
            for q in [(x > 0).then(|| p - 1), (x + 1 < w).then(|| p + 1), (y > 0).then(|| p - w), (y + 1 < h).then(|| p + w)].into_iter().flatten() {
                if !seen[q] && pic.opaque(q) && dist2(lab[q], lp) <= step2 {
                    seen[q] = true;
                    stack.push(q as u32);
                }
            }
        }
        if members.len() >= min_area {
            if let Some(z) = fit_zone(pic, &lab, &members, w, opts) {
                zones.push(z);
            }
        }
        // A label holds up to u16::MAX - 1 colours and gradients.
        if zones.len() >= 2000 {
            break;
        }
    }
    Some(zones)
}

/// Traces filled regions of colour.
fn trace_outline(work: &Picture, opts: &TraceOpts, fix: Option<&PaletteFix>, swatches: &[[u8; 3]], cancel: &AtomicBool) -> Option<Traced> {
    let (w, h) = (work.w as usize, work.h as usize);
    if w == 0 || h == 0 {
        return Some(Traced { w: work.w, h: work.h, ..Default::default() });
    }
    // Noise is evened out first (the less detail, the more), edges kept.
    let mut evened = work.clone();
    if opts.mode != TraceColors::Mono && opts.detail < 95.0 {
        let s = 1.5 + (100.0 - opts.detail.clamp(0.0, 100.0)) / 20.0;
        bilateral(&mut evened, s, 22.0);
        if opts.detail < 50.0 {
            bilateral(&mut evened, s, 22.0);
        }
    }
    median_filter(&mut evened, if opts.mode == TraceColors::Mono || opts.detail >= 90.0 { 0 } else { 1 });
    // The gradients in the picture first: each becomes one label of its own (after the flat
    // colours), and its pixels don't shape the flat colours.
    let zones = if opts.detect_gradients && opts.mode != TraceColors::Mono { find_zones(&evened, opts, cancel)? } else { vec![] };
    let mut skip = vec![false; w * h];
    for z in &zones {
        for &p in &z.pixels {
            skip[p as usize] = true;
        }
    }
    let (mut labels, k_flat) = quantize(&evened, opts, fix, swatches, &skip);
    for (zi, z) in zones.iter().enumerate() {
        let l = (k_flat + zi) as u16;
        for &p in &z.pixels {
            labels[p as usize] = l;
        }
    }
    let k = k_flat + zones.len();
    let zone_of = |l: usize| l.checked_sub(k_flat).and_then(|z| zones.get(z));
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let majority_passes = if opts.detail >= 85.0 { 1 } else if opts.detail >= 55.0 { 2 } else { 3 };
    majority(&mut labels, w, h, majority_passes);
    // Every label's mean colour (L*a*b* for matching, sRGB for drawing).
    let mean_colours = |labels: &[u16]| -> Vec<[u8; 3]> {
        let mut acc = vec![[0u64; 4]; k];
        for (i, l) in labels.iter().enumerate() {
            if *l != REMOVED && (*l as usize) < k {
                let c = work.rgb(i);
                let a = &mut acc[*l as usize];
                a[0] += c[0] as u64;
                a[1] += c[1] as u64;
                a[2] += c[2] as u64;
                a[3] += 1;
            }
        }
        acc.iter().map(|a| if a[3] == 0 { [0, 0, 0] } else { [(a[0] / a[3]) as u8, (a[1] / a[3]) as u8, (a[2] / a[3]) as u8] }).collect()
    };
    let labs: Vec<[f32; 3]> = mean_colours(&labels).into_iter().map(to_lab).collect();
    let min_area = {
        let s = (opts.specks.clamp(0.0, 100.0) / 100.0) as f64;
        (1.0 + s * s * 0.0015 * (w * h) as f64 + s * 8.0).round() as u32
    };
    merge_specks(&mut labels, w, h, min_area, &labs, cancel);
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    if opts.background != Background::Keep {
        let pick = opts.bg_color.map(|c| nearest(&labs, to_lab(c)));
        remove_background(&mut labels, w, h, pick, opts.background == Background::Whole);
    }
    // The colours each label is drawn in.
    let means = mean_colours(&labels);
    let colors: Vec<[u8; 3]> = (0..k)
        .map(|l| {
            if let Some(z) = zone_of(l) {
                return z.mean;
            }
            if let Some(f) = fix {
                return f.colors.get(l).copied().unwrap_or(means[l]);
            }
            match opts.mode {
                TraceColors::Mono => {
                    if l == 0 {
                        [0, 0, 0]
                    } else {
                        [255, 255, 255]
                    }
                }
                TraceColors::Gray => {
                    let v = lum(means[l]);
                    [v, v, v]
                }
                TraceColors::Color if opts.swatches && !swatches.is_empty() => swatches.get(l).copied().unwrap_or(means[l]),
                TraceColors::Color => means[l],
            }
        })
        .collect();
    let centres: Vec<[u8; 3]> = match fix {
        Some(f) => (0..k).map(|l| if l >= k_flat { means[l] } else { f.centres.get(l).copied().unwrap_or(means[l]) }).collect(),
        None => means.clone(),
    };

    // Regions (transparent and removed areas too: they tell holes apart).
    let (reg, first, _size, rlabel) = components(&labels, w, h);
    let nreg = first.len();
    let g = Grid { reg: &reg, w: w as i32, h: h as i32 };
    let mut twin = vec![u32::MAX; nreg];
    let loops = trace_loops(&g, &first, &mut twin, cancel)?;
    let removed = |r: usize| rlabel[r] == REMOVED;

    // Each region's outside and holes.
    let mut outer = vec![u32::MAX; nreg];
    let mut holes: Vec<Vec<u32>> = vec![vec![]; nreg];
    for (i, lp) in loops.iter().enumerate() {
        if lp.area2 > 0 {
            outer[lp.region as usize] = i as u32;
        } else {
            holes[lp.region as usize].push(i as u32);
        }
    }
    // Which hole of which region each region lies in.
    let mut parent = vec![OUT; nreg];
    let mut parent_hole = vec![u32::MAX; nreg];
    for r in 0..nreg {
        let t = twin[r];
        if t == u32::MAX {
            continue;
        }
        let lp = &loops[t as usize];
        let a = lp.region as usize;
        if lp.area2 < 0 {
            parent[r] = a as u32;
            parent_hole[r] = t;
        } else if a < r {
            parent[r] = parent[a];
            parent_hole[r] = parent_hole[a];
        }
    }
    let area = |r: usize| if outer[r] == u32::MAX { 0 } else { loops[outer[r] as usize].area2 / 2 };

    // The drawing order: largest first (by colour when grouped or merged).
    let real: Vec<usize> = (0..nreg).filter(|r| !removed(*r) && outer[*r] != u32::MAX && (rlabel[*r] as usize) < k).collect();
    let mut colour_area = vec![0i64; k];
    for &r in &real {
        colour_area[rlabel[r] as usize] += area(r);
    }
    let mut colour_order: Vec<usize> = (0..k).filter(|l| colour_area[*l] > 0).collect();
    colour_order.sort_by(|a, b| colour_area[*b].cmp(&colour_area[*a]).then(a.cmp(b)));
    let mut colour_pos = vec![usize::MAX; k];
    for (i, l) in colour_order.iter().enumerate() {
        colour_pos[*l] = i;
    }
    let mut by_area = real.clone();
    by_area.sort_by(|a, b| area(*b).cmp(&area(*a)).then(a.cmp(b)));
    let sequence: Vec<usize> = if opts.by_color || opts.merge {
        let mut s = by_area;
        s.sort_by_key(|r| colour_pos[rlabel[*r] as usize]);
        s
    } else {
        by_area
    };
    let mut pos = vec![i64::MIN; nreg];
    for (i, r) in sequence.iter().enumerate() {
        pos[*r] = if opts.merge { colour_pos[rlabel[*r] as usize] as i64 } else { i as i64 };
    }
    // Stacked: a hole is covered when everything in it (at any depth) is drawn later.
    let mut fill_hole = vec![false; loops.len()];
    if opts.stacked {
        let mut smin = pos.clone();
        for r in (0..nreg).rev() {
            let p = parent[r];
            if p != OUT {
                smin[p as usize] = smin[p as usize].min(smin[r]);
            }
        }
        let mut hole_min: HashMap<u32, i64> = HashMap::new();
        for r in 0..nreg {
            if parent_hole[r] != u32::MAX {
                let e = hole_min.entry(parent_hole[r]).or_insert(i64::MAX);
                *e = (*e).min(smin[r]);
            }
        }
        for &r in &real {
            for &hl in &holes[r] {
                if let Some(m) = hole_min.get(&hl) {
                    fill_hole[hl as usize] = *m > pos[r];
                }
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    // Gradients: each region's pixels.
    let moments: Vec<Moments> = if opts.gradients && opts.mode != TraceColors::Mono {
        let mut m = vec![Moments::default(); nreg];
        for (i, r) in reg.iter().enumerate() {
            if !removed(*r as usize) {
                m[*r as usize].add((i % w) as f64, (i / w) as f64, work.rgb(i));
            }
        }
        m
    } else {
        vec![]
    };

    // The paths.
    let fp = FitParams::new(opts);
    // Each region's mean colour in the picture, for edges placed to a fraction of a pixel.
    let reg_cols: Vec<[f32; 3]> = if opts.subpixel && opts.mode != TraceColors::Mono {
        let mut acc = vec![[0.0f64; 4]; nreg];
        for (i, r) in reg.iter().enumerate() {
            if (*r as usize) < nreg && work.opaque(i) {
                let c = work.rgb(i);
                let a = &mut acc[*r as usize];
                a[0] += c[0] as f64;
                a[1] += c[1] as f64;
                a[2] += c[2] as f64;
                a[3] += 1.0;
            }
        }
        acc.iter().map(|a| if a[3] > 0.0 { [(a[0] / a[3]) as f32, (a[1] / a[3]) as f32, (a[2] / a[3]) as f32] } else { [-1000.0; 3] }).collect()
    } else {
        vec![]
    };
    let refine = (!reg_cols.is_empty()).then_some((work, reg_cols.as_slice()));
    let mut chains = Chains { g: &g, fp: &fp, cache: HashMap::new(), refine };
    let mut shapes: Vec<TShape> = vec![];
    let mut nodes = 0;
    let contour = opts.contours.then(|| (Rgba::rgb(0x16, 0x16, 0x18), opts.contour_width.max(0.1) as f64));
    let color_of = |l: usize| {
        let c = colors[l];
        Rgba::rgb(c[0], c[1], c[2])
    };
    let stacked = opts.stacked;
    let add_region = |b: &mut BezPath, r: usize, chains: &mut Chains, nodes: &mut usize| {
        // Stacked: where it meets a region drawn later, a pixel under it (no seam shows, even
        // across a slanted edge).
        let under = |left: u32| stacked && left != OUT && !removed(left as usize) && pos[left as usize] > pos[r];
        let segs = chains.outline(&loops[outer[r] as usize], &under, 1.0);
        *nodes += add_loop(b, &segs);
        for &hl in &holes[r] {
            if !fill_hole[hl as usize] {
                let segs = chains.outline(&loops[hl as usize], &under, 1.0);
                *nodes += add_loop(b, &segs);
            }
        }
    };
    if opts.merge {
        for &l in &colour_order {
            let mut b = BezPath::new();
            let mut mo = Moments::default();
            for &r in sequence.iter().filter(|r| rlabel[**r] as usize == l) {
                add_region(&mut b, r, &mut chains, &mut nodes);
                if let Some(m) = moments.get(r) {
                    mo.merge(m);
                }
            }
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if !b.elements().is_empty() {
                let fill = zone_of(l).map(|z| z.fill.clone()).or_else(|| mo.gradient()).unwrap_or(TFill::Solid(color_of(l)));
                shapes.push(TShape { path: b, fill: Some(fill), stroke: contour, color: l });
            }
        }
    } else {
        for (i, &r) in sequence.iter().enumerate() {
            if i % 512 == 0 && cancel.load(Ordering::Relaxed) {
                return None;
            }
            let mut b = BezPath::new();
            add_region(&mut b, r, &mut chains, &mut nodes);
            let l = rlabel[r] as usize;
            let fill = zone_of(l).map(|z| z.fill.clone()).or_else(|| moments.get(r).and_then(|m| m.gradient())).unwrap_or(TFill::Solid(color_of(l)));
            shapes.push(TShape { path: b, fill: Some(fill), stroke: contour, color: l });
        }
    }
    // The colours, with their share of the picture and their paths.
    let total: f64 = colour_area.iter().map(|a| *a as f64).sum::<f64>().max(1.0);
    let mut palette: Vec<PaletteEntry> = (0..k).map(|l| PaletteEntry { centre: centres[l], color: colors[l], share: (colour_area[l] as f64 / total) as f32, curves: 0, gradient: zone_of(l).map(|z| z.fill.clone()) }).collect();
    for s in &shapes {
        palette[s.color].curves += 1;
    }
    let mut groups = vec![];
    if opts.by_color {
        let mut start = 0;
        while start < shapes.len() {
            let c = shapes[start].color;
            let mut end = start;
            while end < shapes.len() && shapes[end].color == c {
                end += 1;
            }
            groups.push((c, start..end));
            start = end;
        }
    }
    Some(Traced { w: work.w, h: work.h, shapes, palette, nodes, groups, line_width: 0.0, fidelity: None })
}

// ---------------------------------------------------------------------------------------------
// Centre lines

const RING: [(isize, isize); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

/// The 8 neighbours of (x, y) in a padded bitmap, clockwise from the north.
fn ring(img: &[u8], pw: usize, x: usize, y: usize) -> [u8; 8] {
    RING.map(|(dx, dy)| img[((y as isize + dy) as usize) * pw + (x as isize + dx) as usize])
}

/// How many separate branches leave a pixel (0 → 1 changes round its ring).
fn branches(r: &[u8; 8]) -> usize {
    (0..8).filter(|i| r[*i] == 0 && r[(i + 1) % 8] != 0).count()
}

/// Zhang and Suen's thinning (1984): strokes worn down to one pixel along their middle.
fn thin(img: &mut [u8], pw: usize, ph: usize, cancel: &AtomicBool) -> bool {
    let mut del: Vec<usize> = vec![];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let mut changed = false;
        for step in 0..2 {
            del.clear();
            for y in 1..ph - 1 {
                for x in 1..pw - 1 {
                    let p = y * pw + x;
                    if img[p] == 0 {
                        continue;
                    }
                    let r = ring(img, pw, x, y);
                    let b: u8 = r.iter().map(|v| (*v != 0) as u8).sum();
                    if !(2..=6).contains(&b) || branches(&r) != 1 {
                        continue;
                    }
                    let (n, e, s, wv) = (r[0] != 0, r[2] != 0, r[4] != 0, r[6] != 0);
                    let keep = if step == 0 { (n && e && s) || (e && s && wv) } else { (n && e && wv) || (n && s && wv) };
                    if !keep {
                        del.push(p);
                    }
                }
            }
            for p in &del {
                img[*p] = 0;
                changed = true;
            }
        }
        if !changed {
            return true;
        }
    }
}

/// Traces the centre lines of dark strokes.
fn trace_lines(work: &Picture, opts: &TraceOpts, px_per_pt: f64, cancel: &AtomicBool) -> Option<Traced> {
    let (w, h) = (work.w as usize, work.h as usize);
    if w == 0 || h == 0 {
        return Some(Traced { w: work.w, h: work.h, ..Default::default() });
    }
    let (pw, ph) = (w + 2, h + 2);
    let n = w * h;
    let mut hist = [0u64; 256];
    for i in 0..n {
        if work.opaque(i) {
            hist[lum(work.rgb(i)) as usize] += 1;
        }
    }
    let t = if opts.auto_threshold { otsu(&hist) } else { opts.threshold.max(1) };
    // The ink, cleaned of specks and pinholes.
    let mut ink: Vec<u16> = (0..n).map(|i| if work.opaque(i) && lum(work.rgb(i)) < t { 0 } else { 1 }).collect();
    let min_area = {
        let s = (opts.specks.clamp(0.0, 100.0) / 100.0) as f64;
        (1.0 + s * s * 0.0006 * n as f64 + s * 8.0).round() as u32
    };
    merge_specks(&mut ink, w, h, min_area, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]], cancel);
    let mut img = vec![0u8; pw * ph];
    for y in 0..h {
        for x in 0..w {
            if ink[y * w + x] == 0 {
                img[(y + 1) * pw + x + 1] = 1;
            }
        }
    }
    // Chamfer distance to the paper (3 straight, 4 diagonal), for the strokes' width.
    let mut dt: Vec<u32> = img.iter().map(|v| if *v != 0 { u32::MAX / 2 } else { 0 }).collect();
    for y in 1..ph - 1 {
        for x in 1..pw - 1 {
            let p = y * pw + x;
            if dt[p] != 0 {
                dt[p] = dt[p].min(dt[p - 1] + 3).min(dt[p - pw] + 3).min(dt[p - pw - 1] + 4).min(dt[p - pw + 1] + 4);
            }
        }
    }
    for y in (1..ph - 1).rev() {
        for x in (1..pw - 1).rev() {
            let p = y * pw + x;
            if dt[p] != 0 {
                dt[p] = dt[p].min(dt[p + 1] + 3).min(dt[p + pw] + 3).min(dt[p + pw + 1] + 4).min(dt[p + pw - 1] + 4);
            }
        }
    }
    if !thin(&mut img, pw, ph, cancel) {
        return None;
    }
    // The strokes' width: twice the distance to the paper along the middle, less the middle pixel.
    let mut widths: Vec<f64> = (0..pw * ph).filter(|p| img[*p] != 0).map(|p| (2.0 * dt[p] as f64 / 3.0 - 1.0).max(1.0)).collect();
    widths.sort_by(|a, b| a.total_cmp(b));
    let width_px = if opts.line_width > 0.0 { opts.line_width as f64 * px_per_pt } else { widths.get(widths.len() / 2).copied().unwrap_or(2.0).max(1.0) };
    // The skeleton's stretches, from meeting points and ends to the next.
    let node = |p: usize| -> bool { branches(&ring(&img, pw, p % pw, p / pw)) != 2 };
    let step_to = |p: usize, d: usize| -> usize { ((p / pw) as isize + RING[d].1) as usize * pw + ((p % pw) as isize + RING[d].0) as usize };
    let mut visited = vec![false; pw * ph];
    let mut pairs: std::collections::HashSet<(usize, usize)> = Default::default();
    let mut chains: Vec<(Vec<usize>, bool)> = vec![];
    // The next pixel along a stretch: one that doesn't touch `prev` (those belong to the branch we
    // came from), a straight neighbour before a diagonal one.
    let next_of = |cur: usize, prev: usize, visited: &[bool]| -> Option<usize> {
        let r = ring(&img, pw, cur % pw, cur / pw);
        let mut best: Option<(usize, bool)> = None;
        for d in 0..8 {
            if r[d] == 0 {
                continue;
            }
            let q = step_to(cur, d);
            if q == prev {
                continue;
            }
            let (qx, qy, px, py) = (q % pw, q / pw, prev % pw, prev / pw);
            if qx.abs_diff(px) <= 1 && qy.abs_diff(py) <= 1 {
                continue;
            }
            if visited[q] && !node(q) {
                continue;
            }
            let straight = d % 2 == 0;
            if best.map(|b| !b.1 && straight).unwrap_or(true) {
                best = Some((q, straight));
            }
        }
        best.map(|b| b.0)
    };
    let starts: Vec<usize> = (0..pw * ph).filter(|p| img[*p] != 0 && node(*p)).collect();
    for &s in &starts {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        for d in 0..8 {
            let q = step_to(s, d);
            if img[q] == 0 {
                continue;
            }
            if node(q) {
                let key = (s.min(q), s.max(q));
                if pairs.insert(key) {
                    chains.push((vec![s, q], false));
                }
                continue;
            }
            if visited[q] {
                continue;
            }
            let mut chain = vec![s, q];
            visited[q] = true;
            let (mut prev, mut cur) = (s, q);
            while let Some(nx) = next_of(cur, prev, &visited) {
                chain.push(nx);
                if node(nx) {
                    break;
                }
                visited[nx] = true;
                prev = cur;
                cur = nx;
            }
            chains.push((chain, false));
        }
    }
    // Rings with no ends.
    for p in 0..pw * ph {
        if img[p] == 0 || visited[p] || node(p) {
            continue;
        }
        let mut chain = vec![p];
        visited[p] = true;
        let mut prev = p;
        let Some(mut cur) = (0..8).map(|d| step_to(p, d)).find(|q| img[*q] != 0) else { continue };
        while !visited[cur] {
            visited[cur] = true;
            chain.push(cur);
            match next_of(cur, prev, &visited) {
                Some(nx) => {
                    prev = cur;
                    cur = nx;
                }
                None => break,
            }
        }
        chains.push((chain, true));
    }
    // Spurs and crumbs shorter than the stroke is wide are dropped.
    let is_end = |p: usize| branches(&ring(&img, pw, p % pw, p / pw)) <= 1;
    let spur = (width_px * 1.5).max(3.0) + min_area as f64 * 0.05;
    let fp = FitParams::new(opts);
    let mut shapes = vec![];
    let mut nodes = 0;
    let width_pt = width_px / px_per_pt.max(1e-6);
    for (chain, closed) in chains {
        let len = chain.len() as f64;
        let ends = !closed && (is_end(chain[0]) || is_end(*chain.last().unwrap()));
        if (ends && len < spur) || len < 2.0 {
            continue;
        }
        let pts: Vec<Point> = chain.iter().map(|p| Point::new((p % pw) as f64 - 0.5, (p / pw) as f64 - 0.5)).collect();
        let segs = fit_chain(&pts, closed, &fp);
        let Some(first) = segs.first() else { continue };
        let mut b = BezPath::new();
        b.move_to(first.start());
        for s in &segs {
            match *s {
                Seg::Line(_, p) => b.line_to(p),
                Seg::Cubic(_, c1, c2, p) => b.curve_to(c1, c2, p),
            }
        }
        if closed {
            b.close_path();
        }
        nodes += segs.len() + usize::from(!closed);
        shapes.push(TShape { path: b, fill: None, stroke: Some((Rgba::BLACK, width_pt)), color: 0 });
    }
    let palette = vec![PaletteEntry { centre: [0, 0, 0], color: [0, 0, 0], share: 1.0, curves: shapes.len(), gradient: None }];
    Some(Traced { w: work.w, h: work.h, shapes, palette, nodes, groups: vec![], line_width: width_pt, fidelity: None })
}

// ---------------------------------------------------------------------------------------------
// Preview

/// The trace drawn at the working picture's size (transparent where nothing is drawn).
pub fn render(t: &Traced, px_per_pt: f64) -> Option<tiny_skia::Pixmap> {
    let mut pm = tiny_skia::Pixmap::new(t.w.max(1), t.h.max(1))?;
    let skia = |c: Rgba| tiny_skia::Color::from_rgba(c.r.clamp(0.0, 1.0), c.g.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0), c.a.clamp(0.0, 1.0)).unwrap_or(tiny_skia::Color::BLACK);
    for s in &t.shapes {
        let Some(path) = crate::render::to_skia_path(&s.path) else { continue };
        if let Some(fill) = &s.fill {
            let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            match fill {
                TFill::Solid(c) => paint.set_color(skia(*c)),
                TFill::Linear { a, b, c0, c1 } => {
                    let stops = vec![tiny_skia::GradientStop::new(0.0, skia(*c0)), tiny_skia::GradientStop::new(1.0, skia(*c1))];
                    match tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(a.x as f32, a.y as f32), tiny_skia::Point::from_xy(b.x as f32, b.y as f32), stops, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()) {
                        Some(sh) => paint.shader = sh,
                        None => paint.set_color(skia(*c0)),
                    }
                }
                TFill::Gradient { radial, a, b, stops } => {
                    let mut st: Vec<tiny_skia::GradientStop> = stops.iter().map(|(t, c)| tiny_skia::GradientStop::new(*t, skia(*c))).collect();
                    if st.len() == 1 {
                        st.push(st[0]);
                    }
                    let first = stops.first().map(|s| s.1).unwrap_or(Rgba::BLACK);
                    let (pa, pb) = (tiny_skia::Point::from_xy(a.x as f32, a.y as f32), tiny_skia::Point::from_xy(b.x as f32, b.y as f32));
                    let shader = if *radial {
                        tiny_skia::RadialGradient::new(pa, 0.0, pa, (a.distance(*b) as f32).max(0.5), st, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity())
                    } else {
                        tiny_skia::LinearGradient::new(pa, pb, st, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity())
                    };
                    match shader {
                        Some(sh) => paint.shader = sh,
                        None => paint.set_color(skia(first)),
                    }
                }
            }
            pm.fill_path(&path, &paint, tiny_skia::FillRule::EvenOdd, tiny_skia::Transform::identity(), None);
        }
        if let Some((c, wpt)) = s.stroke {
            let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            paint.set_color(skia(c));
            let stroke = tiny_skia::Stroke { width: (wpt * px_per_pt).max(0.5) as f32, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
        }
    }
    Some(pm)
}

/// Traces a picture with these options right away (the self-test and scripts).
pub fn trace_now(pic: Arc<tiny_skia::Pixmap>, opts: TraceOpts) -> Option<Traced> {
    let job = Job { pic, opts, fix: None, swatches: vec![], px_per_pt: 1.0 };
    run(&job, &AtomicBool::new(false)).map(|r| r.0)
}
