//! Vector export (Archivo › Exportar): EPS, PS, CDR, CMX, WMF, EMF, DXF and PLT, written from
//! PressCraft's own SVG of each page (`export::svg_page`).
//!
//! The SVG is resolved by usvg (absolute transforms, inherited styles, units with 1 pt = 1 unit)
//! and turned into a list of drawing items in page space (points, y down): paths with their fill
//! and stroke, pictures, and the groups that must be drawn as one (opacity, blend modes). Each
//! clip path a group sets travels with the items it clips. Transparency is then flattened or
//! rasterized as asked, and each writer puts the items in its own terms.
//!
//! Everything is pure Rust: usvg (through resvg), kurbo, tiny-skia, image, zip, miniz_oxide and
//! i_overlay.

use std::fmt::Write as _;
use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _, Vec2};
use resvg::usvg;

// =============================================================================================
// What the caller sees

/// The vector formats written here (Illustrator's AI is a PDF and is written elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VecFormat {
    /// Encapsulated PostScript, one page.
    Eps,
    /// PostScript, every page.
    Ps,
    /// CorelDRAW drawing, every page.
    Cdr,
    /// Corel Presentation Exchange, every page.
    Cmx,
    /// Windows Metafile with the Aldus placeable header, one page.
    Wmf,
    /// Enhanced Metafile, one page.
    Emf,
    /// AutoCAD drawing exchange (ASCII), one page.
    Dxf,
    /// HP-GL/2 for cutters and plotters, one page.
    Plt,
}

impl VecFormat {
    pub const ALL: [VecFormat; 8] = [VecFormat::Eps, VecFormat::Ps, VecFormat::Cdr, VecFormat::Cmx, VecFormat::Wmf, VecFormat::Emf, VecFormat::Dxf, VecFormat::Plt];

    /// The file name extension (without the dot).
    pub fn ext(self) -> &'static str {
        match self {
            VecFormat::Eps => "eps",
            VecFormat::Ps => "ps",
            VecFormat::Cdr => "cdr",
            VecFormat::Cmx => "cmx",
            VecFormat::Wmf => "wmf",
            VecFormat::Emf => "emf",
            VecFormat::Dxf => "dxf",
            VecFormat::Plt => "plt",
        }
    }

    /// Whether one file holds every page (the others hold one: the caller writes a file a page).
    pub fn multi_page(self) -> bool {
        matches!(self, VecFormat::Ps | VecFormat::Cdr | VecFormat::Cmx)
    }
}

/// The colours written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Rgb,
    Cmyk,
    /// Grey (EPS and PS; CDR and CMX write it as CMYK black).
    Gray,
}

/// PostScript language level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PsLevel {
    /// Level 2: gradients as stepped bands, pictures ASCII85 + RunLength.
    Level2,
    /// Level 3: smooth shadings (shfill), pictures ASCII85 + Flate.
    Level3,
}

/// The area an EPS says it covers (its bounding box).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundsMode {
    /// The whole page.
    Page,
    /// Only what is drawn on it.
    Objects,
}

/// What becomes of transparency (opacity, transparent gradients and pictures, blend modes),
/// which none of these formats has, except CorelDRAW's uniform transparency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transparency {
    /// Colours blended over white as if opaque (exact over white paper; an approximation over
    /// other objects). Transparent pictures are drawn into a picture together with what is under
    /// them.
    Flatten,
    /// Transparent objects, together with what is under them, become a picture of the area they
    /// cover at `raster_dpi`.
    Rasterize,
}

/// The CorelDRAW file version written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CdrVersion {
    /// CorelDRAW X3 (version 13): a plain RIFF file (opens in CorelDRAW X3 and later).
    X3,
    /// CorelDRAW X4 (version 14): RIFF data in a ZIP container (content/riffData.cdr).
    X4,
    /// CorelDRAW X5 (version 15): RIFF data in a ZIP container (content/riffData.cdr).
    X5,
}

/// DXF version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DxfVersion {
    /// R12 (AC1009): POLYLINE entities with flattened curves, ACI colours only.
    R12,
    /// R2000 (AC1015): LWPOLYLINE (or SPLINE), lineweights, solid HATCH fills; ACI colours.
    R2000,
    /// R2004 (AC1018): as R2000, plus true colours (group code 420).
    R2004,
}

/// DXF drawing units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DxfUnits {
    Mm,
    In,
    Pt,
}

/// How PLT pens are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PltPens {
    /// One pen per colour, in the order the colours come (up to 8; more colours share the pen of
    /// the nearest).
    ByColor,
    /// Every line with this pen (1 to 8).
    Single(u8),
}

/// A conversion from RGB (0–1) to CMYK (0–1), e.g. through the document's ICC profile.
pub type CmykFn = Arc<dyn Fn([f32; 3]) -> [f32; 4] + Send + Sync>;

/// The export options: common ones first, then each format's.
#[derive(Clone)]
pub struct VecOptions {
    /// Colour model: EPS/PS write RGB, CMYK or grey; CDR and CMX RGB or CMYK; WMF, EMF, DXF and
    /// PLT always RGB.
    pub color: ColorMode,
    /// RGB → CMYK conversion; `None` uses the simple formula (K = 1 − max(R, G, B)).
    pub to_cmyk: Option<CmykFn>,
    /// What becomes of transparency.
    pub transparency: Transparency,
    /// Resolution (dpi) of what is rasterized: transparent areas (`Transparency::Rasterize`),
    /// transparent, turned or clipped pictures in formats that cannot hold them.
    pub raster_dpi: f32,
    /// Pictures finer than this (dpi on the page) are reduced to it; 0 keeps them as they are.
    pub max_image_dpi: f32,
    /// How far (pt) a straightened curve may stray from the real one (WMF, DXF polylines, PLT,
    /// gradients drawn in bands, shapes clipped by hand).
    pub tolerance: f64,

    /// EPS/PS: PostScript level.
    pub ps_level: PsLevel,
    /// EPS: a TIFF preview (DOS EPS binary header) for programs that cannot read PostScript.
    pub eps_preview: bool,
    /// EPS: the bounding box (the whole page or only what is drawn).
    pub bounds: BoundsMode,

    /// CDR: the file version.
    pub cdr_version: CdrVersion,

    /// CMX: precision. `true`: 32-bit coordinates in 0.1 µm (CorelDRAW 6 and later); `false`:
    /// 16-bit coordinates in thousandths of an inch (CorelDRAW 5; pages up to 65 inches).
    pub cmx_32bit: bool,

    /// WMF/EMF: logical units per inch (WMF's placeable header; 1440 or 2540 are usual). WMF lowers
    /// it when the page would not fit its 16-bit coordinates.
    pub metafile_units_per_inch: u32,
    /// WMF/EMF: include pictures (as DIBs).
    pub metafile_pictures: bool,
    /// EMF: real Bézier curves in paths (`false`: polygons, as WMF).
    pub emf_beziers: bool,

    /// DXF: version.
    pub dxf_version: DxfVersion,
    /// DXF: units of the drawing.
    pub dxf_units: DxfUnits,
    /// DXF: true colours where the version has them (R2004), besides the nearest ACI colour.
    pub dxf_true_color: bool,
    /// DXF: a layer per top-level group that has a name (`false`: everything on layer 0).
    pub dxf_layers: bool,
    /// DXF R2000/R2004: curves as SPLINE entities (exact) instead of flattened LWPOLYLINEs.
    pub dxf_splines: bool,
    /// DXF R2000/R2004: fills as solid HATCH entities besides the outlines.
    pub dxf_fills: bool,

    /// PLT: plotter units per millimetre (HP-GL: 40).
    pub plt_units_per_mm: f64,
    /// PLT: pen by colour or one pen.
    pub plt_pens: PltPens,
    /// PLT: only outlines (fills are traced as their outline); `false` also fills them (HP-GL/2
    /// polygon mode).
    pub plt_outlines_only: bool,
    /// PLT: the open subpaths of a filled object's outline go back to their first point, as the
    /// fill shows them (subpaths closed in the drawing always do).
    pub plt_close_paths: bool,
}

impl Default for VecOptions {
    fn default() -> Self {
        VecOptions {
            color: ColorMode::Rgb,
            to_cmyk: None,
            transparency: Transparency::Flatten,
            raster_dpi: 300.0,
            max_image_dpi: 0.0,
            tolerance: 0.1,
            ps_level: PsLevel::Level3,
            eps_preview: false,
            bounds: BoundsMode::Page,
            cdr_version: CdrVersion::X3,
            cmx_32bit: true,
            metafile_units_per_inch: 1440,
            metafile_pictures: true,
            emf_beziers: true,
            dxf_version: DxfVersion::R2000,
            dxf_units: DxfUnits::Mm,
            dxf_true_color: true,
            dxf_layers: true,
            dxf_splines: false,
            dxf_fills: false,
            plt_units_per_mm: 40.0,
            plt_pens: PltPens::ByColor,
            plt_outlines_only: true,
            plt_close_paths: true,
        }
    }
}

impl std::fmt::Debug for VecOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VecOptions")
            .field("color", &self.color)
            .field("to_cmyk", &self.to_cmyk.is_some())
            .field("transparency", &self.transparency)
            .field("raster_dpi", &self.raster_dpi)
            .field("max_image_dpi", &self.max_image_dpi)
            .field("tolerance", &self.tolerance)
            .field("ps_level", &self.ps_level)
            .field("eps_preview", &self.eps_preview)
            .field("bounds", &self.bounds)
            .field("cdr_version", &self.cdr_version)
            .field("cmx_32bit", &self.cmx_32bit)
            .field("metafile_units_per_inch", &self.metafile_units_per_inch)
            .field("metafile_pictures", &self.metafile_pictures)
            .field("emf_beziers", &self.emf_beziers)
            .field("dxf_version", &self.dxf_version)
            .field("dxf_units", &self.dxf_units)
            .field("dxf_true_color", &self.dxf_true_color)
            .field("dxf_layers", &self.dxf_layers)
            .field("dxf_splines", &self.dxf_splines)
            .field("dxf_fills", &self.dxf_fills)
            .field("plt_units_per_mm", &self.plt_units_per_mm)
            .field("plt_pens", &self.plt_pens)
            .field("plt_outlines_only", &self.plt_outlines_only)
            .field("plt_close_paths", &self.plt_close_paths)
            .finish()
    }
}

/// One file from one or more pages (each page: PressCraft's SVG for it). Formats that hold one
/// page take only the first; the caller writes one file per page for them.
pub fn write(format: VecFormat, pages: &[String], opts: &VecOptions) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("No hay ninguna página que exportar.".into());
    }
    let take = if format.multi_page() { pages.len() } else { 1 };
    // Line formats keep the shapes of pattern-painted objects (see `Scene::from_svg_lines`).
    let lines = matches!(format, VecFormat::Dxf | VecFormat::Plt);
    let mut scenes = Vec::with_capacity(take);
    for (i, svg) in pages[..take].iter().enumerate() {
        let s = if lines { Scene::from_svg_lines(svg) } else { Scene::from_svg(svg) };
        let s = s.map_err(|e| if take > 1 { format!("Página {}: {e}", i + 1) } else { e })?;
        scenes.push(s);
    }
    match format {
        VecFormat::Eps => ps::write(&scenes[..1], opts, true),
        VecFormat::Ps => ps::write(&scenes, opts, false),
        VecFormat::Cdr => cdr::write(&scenes, opts),
        VecFormat::Cmx => cmx::write(&scenes, opts),
        VecFormat::Wmf => wmf::write(&scenes[0], opts),
        VecFormat::Emf => emf::write(&scenes[0], opts),
        VecFormat::Dxf => dxf::write(&scenes[0], opts),
        VecFormat::Plt => plt::write(&scenes[0], opts),
    }
}

// =============================================================================================
// The page as drawing items

type Rgb = [f32; 3];

/// A page: its size (pt) and what is drawn on it, in page space (pt, y down).
#[derive(Clone)]
struct Scene {
    w: f64,
    h: f64,
    title: String,
    /// The names of the top-level groups that have one; index 0 is the unnamed rest.
    layers: Vec<String>,
    items: Vec<Item>,
}

#[derive(Clone)]
enum Item {
    Path(PathItem),
    Image(ImageItem),
    /// Items drawn together and then faded or blended as one.
    Group(GroupItem),
}

/// A clip region: the inside of a path. Items carry the chain of the ones they are in.
struct ClipShape {
    path: BezPath,
    even_odd: bool,
    /// The axis-aligned rectangle it is, if it is one.
    rect: Option<Rect>,
}

type Clips = Arc<Vec<Arc<ClipShape>>>;

#[derive(Clone)]
struct PathItem {
    /// Page space; only moves, lines, cubic curves and closes.
    path: BezPath,
    fill: Option<Fill>,
    stroke: Option<Stroke>,
    clips: Clips,
    layer: usize,
}

#[derive(Clone)]
struct Fill {
    paint: Paint,
    opacity: f32,
    even_odd: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone)]
struct Stroke {
    paint: Paint,
    opacity: f32,
    /// In the path's own space (see `xf`).
    width: f64,
    cap: Cap,
    join: Join,
    miter: f64,
    dash: Vec<f64>,
    dash_offset: f64,
    /// The path's own space → page; strokes are drawn in it.
    xf: Affine,
    /// The scale `xf` has when it keeps shapes (a similarity), so widths scale by it.
    scale: Option<f64>,
}

#[derive(Clone)]
enum Paint {
    Solid(Rgb),
    Gradient(Arc<Gradient>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spread {
    Pad,
    Reflect,
    Repeat,
}

/// A linear gradient from `p0` to `p1`, or a radial one from the circle (`p0`, `r0`) (the focal
/// one) to (`p1`, `r1`), in its own space; `xf` takes it to the page.
#[derive(Clone)]
struct Gradient {
    radial: bool,
    p0: Point,
    p1: Point,
    r0: f64,
    r1: f64,
    stops: Vec<Stop>,
    spread: Spread,
    xf: Affine,
}

#[derive(Clone, Copy, Debug)]
struct Stop {
    t: f64,
    c: Rgb,
    a: f32,
}

#[derive(Clone)]
struct ImageItem {
    /// Straight (not premultiplied) RGBA.
    px: Arc<image::RgbaImage>,
    /// The JPEG it came from, when it is one (PostScript can take it as it is).
    jpeg: Option<Arc<Vec<u8>>>,
    /// Pixel space (x right, y down, one unit a pixel) → page.
    xf: Affine,
    opacity: f32,
    clips: Clips,
    layer: usize,
}

#[derive(Clone)]
struct GroupItem {
    opacity: f32,
    blend: usvg::BlendMode,
    items: Vec<Item>,
    clips: Clips,
    layer: usize,
}

impl Item {
    fn layer(&self) -> usize {
        match self {
            Item::Path(p) => p.layer,
            Item::Image(i) => i.layer,
            Item::Group(g) => g.layer,
        }
    }

    fn clips(&self) -> &Clips {
        match self {
            Item::Path(p) => &p.clips,
            Item::Image(i) => &i.clips,
            Item::Group(g) => &g.clips,
        }
    }

    /// The page area it may paint (strokes and clips counted).
    fn bounds(&self) -> Option<Rect> {
        let own = match self {
            Item::Path(p) => {
                if p.path.elements().is_empty() {
                    return None;
                }
                let b = p.path.bounding_box();
                match &p.stroke {
                    Some(s) => {
                        let grow = s.page_width_max() * if s.join == Join::Miter { s.miter.max(1.0) } else { 1.0 } * 0.5 + 0.5;
                        b.inflate(grow, grow)
                    }
                    None => b,
                }
            }
            Item::Image(i) => {
                let r = Rect::new(0.0, 0.0, i.px.width() as f64, i.px.height() as f64);
                i.xf.transform_rect_bbox(r)
            }
            Item::Group(g) => {
                let mut acc: Option<Rect> = None;
                for it in &g.items {
                    if let Some(b) = it.bounds() {
                        acc = Some(acc.map_or(b, |a| a.union(b)));
                    }
                }
                acc?
            }
        };
        let mut r = own;
        for c in self.clips().iter() {
            r = r.intersect(c.path.bounding_box());
            if r.width() <= 0.0 || r.height() <= 0.0 {
                return None;
            }
        }
        Some(r)
    }
}

impl Stroke {
    /// The width on the page (the largest, if the stroke is stretched).
    fn page_width_max(&self) -> f64 {
        match self.scale {
            Some(s) => self.width * s,
            None => {
                let c = self.xf.as_coeffs();
                let a = (c[0] * c[0] + c[1] * c[1]).sqrt();
                let b = (c[2] * c[2] + c[3] * c[3]).sqrt();
                self.width * a.max(b)
            }
        }
    }

    /// The width on the page when the stroke keeps its shape.
    fn page_width(&self) -> Option<f64> {
        self.scale.map(|s| self.width * s)
    }

    /// Dashes on the page when the stroke keeps its shape.
    fn page_dash(&self) -> Option<(Vec<f64>, f64)> {
        let s = self.scale?;
        Some((self.dash.iter().map(|d| d * s).collect(), self.dash_offset * s))
    }

    fn kurbo(&self) -> kurbo::Stroke {
        let mut k = kurbo::Stroke::new(self.width)
            .with_caps(match self.cap {
                Cap::Butt => kurbo::Cap::Butt,
                Cap::Round => kurbo::Cap::Round,
                Cap::Square => kurbo::Cap::Square,
            })
            .with_join(match self.join {
                Join::Miter => kurbo::Join::Miter,
                Join::Round => kurbo::Join::Round,
                Join::Bevel => kurbo::Join::Bevel,
            })
            .with_miter_limit(self.miter);
        if !self.dash.is_empty() {
            k = k.with_dashes(self.dash_offset, self.dash.iter().copied());
        }
        k
    }

    fn local(&self, page_path: &BezPath) -> BezPath {
        let inv = if self.xf.determinant().abs() > 1e-12 { self.xf.inverse() } else { Affine::IDENTITY };
        inv * page_path.clone()
    }

    /// The area the stroke covers, as a path to fill (non-zero) in page space.
    fn outline(&self, page_path: &BezPath, tol: f64) -> BezPath {
        let local = self.local(page_path);
        let scale = self.page_width_max().max(1e-6) / self.width.max(1e-9);
        let mut out = kurbo::stroke(local.elements().iter().copied(), &self.kurbo(), &kurbo::StrokeOpts::default(), (tol / scale).max(1e-4));
        out.apply_affine(self.xf);
        out
    }

    /// The pieces of the path the dashes keep (page space), or the whole path without dashes.
    fn dashed(&self, page_path: &BezPath) -> BezPath {
        if self.dash.is_empty() {
            return page_path.clone();
        }
        let local = self.local(page_path);
        let mut out = BezPath::from_vec(kurbo::dash(local.elements().iter().copied(), self.dash_offset, &self.dash).collect());
        out.apply_affine(self.xf);
        out
    }
}

/// The scale of an affine map that keeps shapes (rotation, uniform scale, mirror), if it is one.
fn similarity_scale(a: Affine) -> Option<f64> {
    let c = a.as_coeffs();
    let l1 = c[0] * c[0] + c[1] * c[1];
    let l2 = c[2] * c[2] + c[3] * c[3];
    let dot = c[0] * c[2] + c[1] * c[3];
    let m = l1.max(l2).max(1e-18);
    if (l1 - l2).abs() <= 1e-6 * m && dot.abs() <= 1e-6 * m {
        Some(l1.sqrt())
    } else {
        None
    }
}

fn aff(t: usvg::Transform) -> Affine {
    Affine::new([t.sx as f64, t.ky as f64, t.kx as f64, t.sy as f64, t.tx as f64, t.ty as f64])
}

impl Gradient {
    /// Colour and opacity at `t` along the gradient (spread applied).
    fn at(&self, t: f64) -> (Rgb, f32) {
        let t = match self.spread {
            Spread::Pad => t.clamp(0.0, 1.0),
            Spread::Repeat => t - t.floor(),
            Spread::Reflect => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 {
                    2.0 - m
                } else {
                    m
                }
            }
        };
        let s = &self.stops;
        if s.is_empty() {
            return ([0.0; 3], 1.0);
        }
        if t <= s[0].t {
            return (s[0].c, s[0].a);
        }
        for w in s.windows(2) {
            if t <= w[1].t {
                let span = w[1].t - w[0].t;
                let k = if span <= 1e-12 { 1.0 } else { ((t - w[0].t) / span) as f32 };
                let c = [0, 1, 2].map(|i| w[0].c[i] + (w[1].c[i] - w[0].c[i]) * k);
                return (c, w[0].a + (w[1].a - w[0].a) * k);
            }
        }
        let l = s[s.len() - 1];
        (l.c, l.a)
    }

    /// The colour in the middle of the gradient (for formats with no gradients at all).
    fn mean(&self) -> Rgb {
        let mut acc = [0.0f32; 3];
        for i in 0..16 {
            let (c, _) = self.at((i as f64 + 0.5) / 16.0);
            for k in 0..3 {
                acc[k] += c[k] / 16.0;
            }
        }
        acc
    }

    fn opaque(&self) -> bool {
        self.stops.iter().all(|s| s.a >= 0.999)
    }
}

impl Paint {
    /// A single colour that stands for the paint.
    fn main_color(&self) -> Rgb {
        match self {
            Paint::Solid(c) => *c,
            Paint::Gradient(g) => g.mean(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// From the SVG

impl Scene {
    fn from_svg(svg: &str) -> Result<Scene, String> {
        Scene::read(svg, false)
    }

    /// The page for the line formats (DXF, PLT): objects painted with a pattern (PressCraft's
    /// conical gradients, meshes and textures are pictures in a pattern) keep their shape, painted
    /// with the pattern's mean colour, instead of becoming the pattern's tiles (pictures, which
    /// those formats cannot hold, so the object would be lost).
    fn from_svg_lines(svg: &str) -> Result<Scene, String> {
        Scene::read(svg, true)
    }

    fn read(svg: &str, lines: bool) -> Result<Scene, String> {
        let mut opt = usvg::Options::default();
        // 1 pt = 1 user unit: PressCraft's pages are sized in points.
        opt.dpi = 72.0;
        let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| format!("No se pudo leer el SVG de la página: {e}"))?;
        let size = tree.size();
        let mut sc = Scene { w: size.width() as f64, h: size.height() as f64, title: svg_title(svg), layers: vec![String::new()], items: vec![] };
        let none: Clips = Arc::new(vec![]);
        let root = tree.root();
        let mut w = Walker { layers: &mut sc.layers, depth: 0, lines };
        w.group(root, aff(root.transform()), &none, 0, true, &mut sc.items);
        Ok(sc)
    }

    fn page_rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w, self.h)
    }
}

/// The area items may paint (strokes counted), within `page`.
fn items_bounds(items: &[Item], page: Rect) -> Option<Rect> {
    let mut acc: Option<Rect> = None;
    for it in items {
        if let Some(b) = it.bounds() {
            acc = Some(acc.map_or(b, |a| a.union(b)));
        }
    }
    let r = acc?.intersect(page);
    (r.width() > 0.0 && r.height() > 0.0).then_some(r)
}

/// The text of the SVG's `<title>`, if it has one.
fn svg_title(svg: &str) -> String {
    let Some(a) = svg.find("<title>") else { return String::new() };
    let rest = &svg[a + 7..];
    let Some(b) = rest.find("</title>") else { return String::new() };
    rest[..b].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

struct Walker<'a> {
    layers: &'a mut Vec<String>,
    depth: usize,
    /// Pattern paints as their mean colour (see `Scene::from_svg_lines`).
    lines: bool,
}

impl Walker<'_> {
    /// The items of a group whose space is `xf` (its space → page).
    fn group(&mut self, g: &usvg::Group, xf: Affine, clips: &Clips, layer: usize, top: bool, out: &mut Vec<Item>) {
        self.depth += 1;
        if self.depth > 256 {
            self.depth -= 1;
            return;
        }
        for node in g.children() {
            match node {
                usvg::Node::Group(cg) => {
                    let cxf = xf * aff(cg.transform());
                    let mut layer = layer;
                    // A top-level group with a name is a layer; the unnamed wrapper usvg adds for
                    // the root's transform is looked through.
                    let mut child_top = false;
                    if top {
                        if !cg.id().is_empty() {
                            layer = match self.layers.iter().position(|n| n == cg.id()) {
                                Some(i) => i,
                                None => {
                                    self.layers.push(cg.id().to_string());
                                    self.layers.len() - 1
                                }
                            };
                        } else if g.children().len() == 1 && cg.clip_path().is_none() && cg.opacity().get() >= 1.0 {
                            child_top = true;
                        }
                    }
                    let mut chain = (**clips).clone();
                    if let Some(cp) = cg.clip_path() {
                        add_clip(cp, cxf, &mut chain);
                    }
                    let chain: Clips = if chain.len() == clips.len() { clips.clone() } else { Arc::new(chain) };
                    let opacity = cg.opacity().get();
                    if opacity < 0.999 || cg.blend_mode() != usvg::BlendMode::Normal {
                        let mut inner = vec![];
                        self.group(cg, cxf, &chain, layer, false, &mut inner);
                        if !inner.is_empty() {
                            out.push(Item::Group(GroupItem { opacity, blend: cg.blend_mode(), items: inner, clips: chain, layer }));
                        }
                    } else {
                        self.group(cg, cxf, &chain, layer, child_top, out);
                    }
                }
                usvg::Node::Path(p) => {
                    if p.is_visible() {
                        self.path(p, xf, clips, layer, out);
                    }
                }
                usvg::Node::Image(im) => {
                    if im.is_visible() {
                        self.image(im, xf, clips, layer, out);
                    }
                }
                // Text is not made into paths without usvg's text feature; PressCraft's pages
                // have their text in outlines already.
                usvg::Node::Text(_) => {}
            }
        }
        self.depth -= 1;
    }

    fn path(&mut self, p: &usvg::Path, xf: Affine, clips: &Clips, layer: usize, out: &mut Vec<Item>) {
        let path = to_bez(p.data(), xf);
        if path.elements().len() < 2 {
            return;
        }
        let mut fill_items: Vec<Item> = vec![];
        if let Some(f) = p.fill() {
            let even_odd = f.rule() == usvg::FillRule::EvenOdd;
            let opacity = f.opacity().get();
            match f.paint() {
                usvg::Paint::Pattern(pat) if self.lines => {
                    fill_items.push(Item::Path(PathItem { path: path.clone(), fill: Some(Fill { paint: Paint::Solid(pattern_mean(pat)), opacity, even_odd }), stroke: None, clips: clips.clone(), layer }));
                }
                usvg::Paint::Pattern(pat) => {
                    let clip = Arc::new(ClipShape { rect: rect_of(&path), path: path.clone(), even_odd });
                    self.pattern(pat, xf, clip, path.bounding_box(), opacity, clips, layer, &mut fill_items);
                }
                other => {
                    if let Some(paint) = paint_of(other, xf) {
                        fill_items.push(Item::Path(PathItem { path: path.clone(), fill: Some(Fill { paint, opacity, even_odd }), stroke: None, clips: clips.clone(), layer }));
                    }
                }
            }
        }
        let mut stroke_items: Vec<Item> = vec![];
        if let Some(s) = p.stroke() {
            let st = Stroke {
                paint: Paint::Solid([0.0; 3]),
                opacity: s.opacity().get(),
                width: s.width().get() as f64,
                cap: match s.linecap() {
                    usvg::LineCap::Butt => Cap::Butt,
                    usvg::LineCap::Round => Cap::Round,
                    usvg::LineCap::Square => Cap::Square,
                },
                join: match s.linejoin() {
                    usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => Join::Miter,
                    usvg::LineJoin::Round => Join::Round,
                    usvg::LineJoin::Bevel => Join::Bevel,
                },
                miter: s.miterlimit().get() as f64,
                dash: s.dasharray().map(|d| d.iter().map(|v| *v as f64).collect()).unwrap_or_default(),
                dash_offset: s.dashoffset() as f64,
                xf,
                scale: similarity_scale(xf),
            };
            match s.paint() {
                usvg::Paint::Pattern(pat) if self.lines => {
                    stroke_items.push(Item::Path(PathItem { path: path.clone(), fill: None, stroke: Some(Stroke { paint: Paint::Solid(pattern_mean(pat)), ..st }), clips: clips.clone(), layer }));
                }
                usvg::Paint::Pattern(pat) => {
                    let outline = st.outline(&path, 0.05);
                    let clip = Arc::new(ClipShape { rect: None, path: outline.clone(), even_odd: false });
                    self.pattern(pat, xf, clip, outline.bounding_box(), st.opacity, clips, layer, &mut stroke_items);
                }
                other => {
                    if let Some(paint) = paint_of(other, xf) {
                        stroke_items.push(Item::Path(PathItem { path: path.clone(), fill: None, stroke: Some(Stroke { paint, ..st }), clips: clips.clone(), layer }));
                    }
                }
            }
        }
        let stroke_first = p.paint_order() == usvg::PaintOrder::StrokeAndFill;
        // Fill and stroke of one path in one item when both are plain.
        if !stroke_first && fill_items.len() == 1 && stroke_items.len() == 1 {
            if let (Item::Path(f), Item::Path(s)) = (&fill_items[0], &stroke_items[0]) {
                let mut both = f.clone();
                both.stroke = s.stroke.clone();
                out.push(Item::Path(both));
                return;
            }
        }
        if stroke_first {
            out.extend(stroke_items);
            out.extend(fill_items);
        } else {
            out.extend(fill_items);
            out.extend(stroke_items);
        }
    }

    /// A pattern paint: its tiles over the area, clipped by the shape it fills.
    #[allow(clippy::too_many_arguments)]
    fn pattern(&mut self, pat: &usvg::Pattern, xf: Affine, shape: Arc<ClipShape>, area: Rect, opacity: f32, clips: &Clips, layer: usize, out: &mut Vec<Item>) {
        let pxf = xf * aff(pat.transform());
        let r = pat.rect();
        let (rx, ry, rw, rh) = (r.x() as f64, r.y() as f64, r.width() as f64, r.height() as f64);
        if rw <= 0.0 || rh <= 0.0 || pxf.determinant().abs() < 1e-12 {
            return;
        }
        let a = pxf.inverse().transform_rect_bbox(area);
        let (i0, i1) = (((a.x0 - rx) / rw - 1e-9).floor() as i64, ((a.x1 - rx) / rw + 1e-9).ceil() as i64);
        let (j0, j1) = (((a.y0 - ry) / rh - 1e-9).floor() as i64, ((a.y1 - ry) / rh + 1e-9).ceil() as i64);
        let mut chain = (**clips).clone();
        chain.push(shape.clone());
        let chain: Clips = Arc::new(chain);
        let mut inner: Vec<Item> = vec![];
        let tiles = (i1 - i0).max(0) * (j1 - j0).max(0);
        if tiles > 400 {
            // Too fine to draw tile by tile: the pattern's mean colour.
            let mean = pattern_mean(pat);
            inner.push(Item::Path(PathItem { path: shape.path.clone(), fill: Some(Fill { paint: Paint::Solid(mean), opacity: 1.0, even_odd: shape.even_odd }), stroke: None, clips: clips.clone(), layer }));
        } else {
            for j in j0..j1 {
                for i in i0..i1 {
                    let txf = pxf * Affine::translate((rx + i as f64 * rw, ry + j as f64 * rh));
                    let tile = txf * Rect::new(0.0, 0.0, rw, rh).to_path(0.1);
                    // A tile that covers the whole shape needs no clip of its own.
                    let covers = tiles == 1 && {
                        let inv = txf.inverse();
                        let b = inv.transform_rect_bbox(area);
                        b.x0 >= -1e-6 && b.y0 >= -1e-6 && b.x1 <= rw + 1e-6 && b.y1 <= rh + 1e-6
                    };
                    let c: Clips = if covers {
                        chain.clone()
                    } else {
                        let mut c = (*chain).clone();
                        c.push(Arc::new(ClipShape { rect: rect_of(&tile), path: tile, even_odd: false }));
                        Arc::new(c)
                    };
                    self.group(pat.root(), txf, &c, layer, false, &mut inner);
                }
            }
        }
        if inner.is_empty() {
            return;
        }
        if opacity < 0.999 {
            out.push(Item::Group(GroupItem { opacity, blend: usvg::BlendMode::Normal, items: inner, clips: chain, layer }));
        } else {
            out.extend(inner);
        }
    }

    fn image(&mut self, im: &usvg::Image, xf: Affine, clips: &Clips, layer: usize, out: &mut Vec<Item>) {
        let (data, jpeg) = match im.kind() {
            usvg::ImageKind::JPEG(d) => (d.clone(), true),
            usvg::ImageKind::PNG(d) | usvg::ImageKind::GIF(d) | usvg::ImageKind::WEBP(d) => (d.clone(), false),
            usvg::ImageKind::SVG(tree) => {
                self.group(tree.root(), xf * aff(tree.root().transform()), clips, layer, false, out);
                return;
            }
        };
        let Ok(dynimg) = image::load_from_memory(&data) else { return };
        let px = dynimg.to_rgba8();
        if px.width() == 0 || px.height() == 0 {
            return;
        }
        let size = im.size();
        let xf = xf * Affine::scale_non_uniform(size.width() as f64 / px.width() as f64, size.height() as f64 / px.height() as f64);
        let jpeg = (jpeg && matches!(jpeg_components(&data), Some(1) | Some(3))).then(|| Arc::new(data.as_ref().clone()));
        out.push(Item::Image(ImageItem { px: Arc::new(px), jpeg, xf, opacity: 1.0, clips: clips.clone(), layer }));
    }
}

/// A clip path (and the clip paths it has itself) as clip shapes in page space.
fn add_clip(cp: &usvg::ClipPath, xf: Affine, chain: &mut Vec<Arc<ClipShape>>) {
    let cxf = xf * aff(cp.transform());
    let mut path = BezPath::new();
    let mut rules = vec![];
    clip_paths(cp.root(), cxf, &mut path, &mut rules, 0);
    let even_odd = rules.len() == 1 && rules[0];
    chain.push(Arc::new(ClipShape { rect: rect_of(&path), path, even_odd }));
    if let Some(inner) = cp.clip_path() {
        add_clip(inner, xf, chain);
    }
}

fn clip_paths(g: &usvg::Group, xf: Affine, out: &mut BezPath, rules: &mut Vec<bool>, depth: usize) {
    if depth > 64 {
        return;
    }
    for n in g.children() {
        match n {
            usvg::Node::Path(p) => {
                if p.is_visible() {
                    let b = to_bez(p.data(), xf);
                    out.extend(b.elements().iter().copied());
                    rules.push(p.fill().map(|f| f.rule() == usvg::FillRule::EvenOdd).unwrap_or(false));
                }
            }
            usvg::Node::Group(cg) => clip_paths(cg, xf * aff(cg.transform()), out, rules, depth + 1),
            _ => {}
        }
    }
}

/// usvg's path (f32, quadratic curves allowed) in page space with cubic curves only.
fn to_bez(p: &tiny_skia::Path, xf: Affine) -> BezPath {
    let mut b = BezPath::new();
    let mut last = Point::ZERO;
    let mut start = Point::ZERO;
    let q = |pt: tiny_skia::Point| xf * Point::new(pt.x as f64, pt.y as f64);
    for seg in p.segments() {
        match seg {
            tiny_skia::PathSegment::MoveTo(a) => {
                last = q(a);
                start = last;
                b.move_to(last);
            }
            tiny_skia::PathSegment::LineTo(a) => {
                last = q(a);
                b.line_to(last);
            }
            tiny_skia::PathSegment::QuadTo(c, a) => {
                let (c, a) = (q(c), q(a));
                b.curve_to(last + (c - last) * (2.0 / 3.0), a + (c - a) * (2.0 / 3.0), a);
                last = a;
            }
            tiny_skia::PathSegment::CubicTo(c1, c2, a) => {
                last = q(a);
                b.curve_to(q(c1), q(c2), last);
            }
            tiny_skia::PathSegment::Close => {
                b.close_path();
                last = start;
            }
        }
    }
    b
}

/// The axis-aligned rectangle a path is, if it is one (a single closed subpath of 4 lines).
fn rect_of(path: &BezPath) -> Option<Rect> {
    let mut pts: Vec<Point> = vec![];
    let mut moves = 0;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => {
                moves += 1;
                if moves > 1 {
                    return None;
                }
                pts.push(*p);
            }
            PathEl::LineTo(p) => pts.push(*p),
            PathEl::ClosePath => {}
            _ => return None,
        }
    }
    if pts.len() == 5 && pts[0].distance(pts[4]) < 1e-6 {
        pts.pop();
    }
    if pts.len() != 4 {
        return None;
    }
    let eq = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let h = |i: usize, j: usize| eq(pts[i].y, pts[j].y) && !eq(pts[i].x, pts[j].x);
    let v = |i: usize, j: usize| eq(pts[i].x, pts[j].x) && !eq(pts[i].y, pts[j].y);
    let ok = (h(0, 1) && v(1, 2) && h(2, 3) && v(3, 0)) || (v(0, 1) && h(1, 2) && v(2, 3) && h(3, 0));
    ok.then(|| Rect::from_points(pts[0], pts[2]))
}

fn paint_of(p: &usvg::Paint, xf: Affine) -> Option<Paint> {
    let stops = |b: &usvg::BaseGradient| -> Vec<Stop> {
        let mut v: Vec<Stop> = b
            .stops()
            .iter()
            .map(|s| Stop { t: s.offset().get() as f64, c: [s.color().red as f32 / 255.0, s.color().green as f32 / 255.0, s.color().blue as f32 / 255.0], a: s.opacity().get() })
            .collect();
        // Offsets never go back.
        for i in 1..v.len() {
            if v[i].t < v[i - 1].t {
                v[i].t = v[i - 1].t;
            }
        }
        v
    };
    let spread = |b: &usvg::BaseGradient| match b.spread_method() {
        usvg::SpreadMethod::Pad => Spread::Pad,
        usvg::SpreadMethod::Reflect => Spread::Reflect,
        usvg::SpreadMethod::Repeat => Spread::Repeat,
    };
    let flat = |st: &[Stop]| st.len() == 1 || st.iter().all(|s| s.c == st[0].c && s.a == st[0].a);
    match p {
        usvg::Paint::Color(c) => Some(Paint::Solid([c.red as f32 / 255.0, c.green as f32 / 255.0, c.blue as f32 / 255.0])),
        usvg::Paint::LinearGradient(lg) => {
            let st = stops(lg);
            if st.is_empty() {
                return None;
            }
            if flat(&st) {
                return Some(Paint::Solid(st[0].c));
            }
            Some(Paint::Gradient(Arc::new(Gradient {
                radial: false,
                p0: Point::new(lg.x1() as f64, lg.y1() as f64),
                p1: Point::new(lg.x2() as f64, lg.y2() as f64),
                r0: 0.0,
                r1: 0.0,
                spread: spread(lg),
                stops: st,
                xf: xf * aff(lg.transform()),
            })))
        }
        usvg::Paint::RadialGradient(rg) => {
            let st = stops(rg);
            if st.is_empty() {
                return None;
            }
            if flat(&st) {
                return Some(Paint::Solid(st[0].c));
            }
            Some(Paint::Gradient(Arc::new(Gradient {
                radial: true,
                p0: Point::new(rg.fx() as f64, rg.fy() as f64),
                p1: Point::new(rg.cx() as f64, rg.cy() as f64),
                r0: rg.fr().get() as f64,
                r1: rg.r().get() as f64,
                spread: spread(rg),
                stops: st,
                xf: xf * aff(rg.transform()),
            })))
        }
        usvg::Paint::Pattern(_) => None,
    }
}

/// The mean colour of a pattern's tile (for patterns too fine to draw tile by tile).
fn pattern_mean(pat: &usvg::Pattern) -> Rgb {
    let r = pat.rect();
    let mut layers = vec![String::new()];
    let mut items = vec![];
    let none: Clips = Arc::new(vec![]);
    let mut w = Walker { layers: &mut layers, depth: 0, lines: false };
    w.group(pat.root(), Affine::IDENTITY, &none, 0, false, &mut items);
    let refs: Vec<&Item> = items.iter().collect();
    let Some(pm) = render(&refs, Rect::new(0.0, 0.0, r.width() as f64, r.height() as f64), 32, 32, None) else { return [0.5; 3] };
    let mut acc = [0.0f64; 4];
    for p in pm.pixels() {
        let c = p.demultiply();
        let a = c.alpha() as f64 / 255.0;
        acc[0] += c.red() as f64 / 255.0 * a;
        acc[1] += c.green() as f64 / 255.0 * a;
        acc[2] += c.blue() as f64 / 255.0 * a;
        acc[3] += a;
    }
    // Over white where the tile is see-through.
    let n = pm.pixels().len() as f64;
    let cover = acc[3] / n;
    [0, 1, 2].map(|i| ((acc[i] / n) + (1.0 - cover)) as f32)
}

/// The number of colour components of a JPEG (from its frame header).
fn jpeg_components(d: &[u8]) -> Option<u8> {
    let mut i = 2;
    while i + 9 < d.len() {
        if d[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = d[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if matches!(m, 0xD8 | 0x01 | 0xD0..=0xD7) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        if matches!(m, 0xC0..=0xCF) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            return d.get(i + 9).copied();
        }
        i += 2 + len;
    }
    None
}

// =============================================================================================
// Colour

fn to_cmyk(c: Rgb, f: Option<&CmykFn>) -> [f32; 4] {
    if let Some(f) = f {
        return f(c).map(|v| v.clamp(0.0, 1.0));
    }
    let k = 1.0 - c[0].max(c[1]).max(c[2]);
    if k >= 0.9999 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let d = 1.0 - k;
    [(1.0 - c[0] - k) / d, (1.0 - c[1] - k) / d, (1.0 - c[2] - k) / d, k].map(|v| v.clamp(0.0, 1.0))
}

fn to_gray(c: Rgb) -> f32 {
    (0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]).clamp(0.0, 1.0)
}

/// A colour seen through `a` of opacity over white.
fn over_white(c: Rgb, a: f32) -> Rgb {
    let a = a.clamp(0.0, 1.0);
    c.map(|v| v * a + (1.0 - a))
}

fn rgb8(c: Rgb) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

// =============================================================================================
// Geometry

/// The subpaths of a path as polylines (page space), each with whether it is closed (a closed
/// one does not repeat its first point at the end).
fn polylines(path: &BezPath, tol: f64) -> Vec<(Vec<Point>, bool)> {
    let mut out: Vec<(Vec<Point>, bool)> = vec![];
    let mut cur: Vec<Point> = vec![];
    kurbo::flatten(path.elements().iter().copied(), tol.max(1e-4), |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                out.push((std::mem::take(&mut cur), false));
            }
            cur.clear();
            cur.push(p);
        }
        PathEl::LineTo(p) => {
            if cur.last().map_or(true, |l| l.distance(p) > 1e-9) {
                cur.push(p);
            }
        }
        PathEl::ClosePath => {
            if let Some(&first) = cur.first() {
                if cur.len() > 1 && cur.last().map_or(false, |l| l.distance(first) < 1e-9) {
                    cur.pop();
                }
                if cur.len() > 1 {
                    out.push((std::mem::take(&mut cur), true));
                }
                cur.clear();
                cur.push(first);
            }
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push((cur, false));
    }
    out
}

/// The closed polygons of a path (open subpaths are closed, as a fill does).
fn polygons(path: &BezPath, tol: f64) -> Vec<Vec<Point>> {
    polylines(path, tol).into_iter().map(|(p, _)| p).filter(|p| p.len() > 2).collect()
}

fn to_overlay(polys: &[Vec<Point>]) -> Vec<Vec<[f64; 2]>> {
    polys.iter().map(|p| p.iter().map(|q| [q.x, q.y]).collect()).collect()
}

fn from_overlay(shapes: Vec<Vec<Vec<[f64; 2]>>>) -> Vec<Vec<Point>> {
    shapes.into_iter().flatten().map(|c| c.into_iter().map(|p| Point::new(p[0], p[1])).collect::<Vec<Point>>()).filter(|c| c.len() > 2).collect()
}

/// A filled area made simple: polygons (outer ones and holes) to fill with the even-odd rule.
fn simple_area(polys: &[Vec<Point>], even_odd: bool) -> Vec<Vec<Point>> {
    use i_overlay::core::fill_rule::FillRule as FR;
    use i_overlay::core::overlay_rule::OverlayRule as OR;
    use i_overlay::float::single::SingleFloatOverlay;
    if polys.is_empty() {
        return vec![];
    }
    let subject = to_overlay(polys);
    let empty: Vec<Vec<[f64; 2]>> = vec![];
    from_overlay(subject.overlay(&empty, OR::Subject, if even_odd { FR::EvenOdd } else { FR::NonZero }))
}

/// The part of a filled area (polygons with their fill rule) inside every clip shape, as
/// polygons to fill with the even-odd rule.
fn clip_area(polys: &[Vec<Point>], even_odd: bool, clips: &[Arc<ClipShape>], tol: f64) -> Vec<Vec<Point>> {
    use i_overlay::core::fill_rule::FillRule as FR;
    use i_overlay::core::overlay_rule::OverlayRule as OR;
    use i_overlay::float::single::SingleFloatOverlay;
    if clips.is_empty() {
        return polys.to_vec();
    }
    let mut subject = to_overlay(&simple_area(polys, even_odd));
    for c in clips {
        if subject.is_empty() {
            break;
        }
        let cp = to_overlay(&simple_area(&polygons(&c.path, tol), c.even_odd));
        subject = to_overlay(&from_overlay(subject.overlay(&cp, OR::Intersect, FR::EvenOdd)));
    }
    subject.into_iter().map(|c| c.into_iter().map(|p| Point::new(p[0], p[1])).collect()).collect()
}

/// Whether a point is inside a set of polygons.
fn inside(polys: &[Vec<Point>], even_odd: bool, p: Point) -> bool {
    let mut wind = 0i32;
    for poly in polys {
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            if a.y <= p.y {
                if b.y > p.y && (b - a).cross(p - a) > 0.0 {
                    wind += 1;
                }
            } else if b.y <= p.y && (b - a).cross(p - a) < 0.0 {
                wind -= 1;
            }
        }
    }
    if even_odd {
        wind % 2 != 0
    } else {
        wind != 0
    }
}

/// The pieces of polylines inside every clip shape (closed ones come back open, their first
/// point repeated at the end).
fn clip_lines(lines: Vec<(Vec<Point>, bool)>, clips: &[Arc<ClipShape>], tol: f64) -> Vec<Vec<Point>> {
    let mut cur: Vec<Vec<Point>> = lines
        .into_iter()
        .map(|(mut l, closed)| {
            if closed && l.len() > 1 {
                l.push(l[0]);
            }
            l
        })
        .collect();
    for c in clips {
        let polys = polygons(&c.path, tol);
        let edges: Vec<(Point, Point)> = polys.iter().flat_map(|p| (0..p.len()).map(move |i| (p[i], p[(i + 1) % p.len()]))).collect();
        let mut next: Vec<Vec<Point>> = vec![];
        for line in cur {
            let mut piece: Vec<Point> = vec![];
            for w in line.windows(2) {
                let (a, b) = (w[0], w[1]);
                // Where the segment crosses the clip's edges.
                let mut ts: Vec<f64> = vec![0.0, 1.0];
                let d = b - a;
                for &(e0, e1) in &edges {
                    let e = e1 - e0;
                    let den = d.cross(e);
                    if den.abs() < 1e-12 {
                        continue;
                    }
                    let t = (e0 - a).cross(e) / den;
                    let u = (e0 - a).cross(d) / den;
                    if t > 0.0 && t < 1.0 && (0.0..=1.0).contains(&u) {
                        ts.push(t);
                    }
                }
                ts.sort_by(|x, y| x.total_cmp(y));
                for k in ts.windows(2) {
                    if k[1] - k[0] < 1e-12 {
                        continue;
                    }
                    let (p0, p1) = (a + d * k[0], a + d * k[1]);
                    let mid = a + d * ((k[0] + k[1]) / 2.0);
                    if inside(&polys, c.even_odd, mid) {
                        if piece.last().map_or(true, |l| l.distance(p0) > 1e-9) {
                            if piece.len() > 1 {
                                next.push(std::mem::take(&mut piece));
                            }
                            piece.clear();
                            piece.push(p0);
                        }
                        piece.push(p1);
                    } else if piece.len() > 1 {
                        next.push(std::mem::take(&mut piece));
                    } else {
                        piece.clear();
                    }
                }
            }
            if piece.len() > 1 {
                next.push(piece);
            }
        }
        cur = next;
    }
    cur
}

/// A polygon cut by a convex one (Sutherland–Hodgman). Filled with the rule the subject had,
/// the pieces of a set of polygons cover exactly their part inside the convex one.
fn clip_convex(subject: &[Point], convex: &[Point]) -> Vec<Point> {
    let n = convex.len();
    if n < 3 {
        return vec![];
    }
    // Whichever way the convex one turns, its inside is on the same side of every edge.
    let area: f64 = (0..n).map(|i| convex[i].to_vec2().cross(convex[(i + 1) % n].to_vec2())).sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut out: Vec<Point> = subject.to_vec();
    for i in 0..n {
        if out.is_empty() {
            break;
        }
        let (a, b) = (convex[i], convex[(i + 1) % n]);
        let side = |p: Point| (b - a).cross(p - a) * sign;
        let input = std::mem::take(&mut out);
        let m = input.len();
        for j in 0..m {
            let cur = input[j];
            let prev = input[(j + m - 1) % m];
            let (sc, sp) = (side(cur), side(prev));
            if sc >= 0.0 {
                if sp < 0.0 {
                    let t = sp / (sp - sc);
                    out.push(prev + (cur - prev) * t);
                }
                out.push(cur);
            } else if sp >= 0.0 {
                let t = sp / (sp - sc);
                out.push(prev + (cur - prev) * t);
            }
        }
    }
    out
}

/// A gradient as flat bands (convex polygons in page space) covering `area`, each with its
/// colour and opacity, to be drawn in order inside the shape. Radial gradients come as discs from
/// the outside in, the first band covering the whole area.
fn gradient_bands(g: &Gradient, area: Rect, tol: f64) -> Vec<(Vec<Point>, Rgb, f32)> {
    let mut out = vec![];
    if g.xf.determinant().abs() < 1e-12 {
        return out;
    }
    let inv = g.xf.inverse();
    let corners = [Point::new(area.x0, area.y0), Point::new(area.x1, area.y0), Point::new(area.x1, area.y1), Point::new(area.x0, area.y1)].map(|p| inv * p);
    // Page length of one unit along the gradient's axis, for the size of the steps.
    let unit = {
        let d = g.p1 - g.p0;
        let l = d.hypot();
        let d = if l > 1e-12 { d / l } else { Vec2::new(1.0, 0.0) };
        (g.xf * (g.p0 + d) - g.xf * g.p0).hypot().max(1e-9)
    };
    // Where the steps go between t0 and t1: at every stop, and as many between as the colour
    // change needs (at most one a quarter point, 256 in all).
    let breaks = |t0: f64, t1: f64, len_pt: f64| -> Vec<f64> {
        let mut marks: Vec<f64> = vec![];
        let k0 = t0.floor() as i64;
        let k1 = (t1.ceil() as i64).min(k0 + 64);
        for k in k0..=k1 {
            for s in &g.stops {
                let base = k as f64;
                marks.push(match g.spread {
                    Spread::Pad => s.t,
                    Spread::Repeat => base + s.t,
                    Spread::Reflect => {
                        if k.rem_euclid(2) == 0 {
                            base + s.t
                        } else {
                            base + 1.0 - s.t
                        }
                    }
                });
            }
            if g.spread == Spread::Pad {
                break;
            }
        }
        marks.retain(|t| *t > t0 && *t < t1);
        marks.sort_by(|a, b| a.total_cmp(b));
        marks.push(t1);
        let total = (t1 - t0).max(1e-9);
        let mut ts: Vec<f64> = vec![t0];
        for &m in &marks {
            let last = *ts.last().unwrap();
            if m <= last + 1e-12 {
                continue;
            }
            let (ca, aa) = g.at(last + (m - last) * 1e-6);
            let (cb, ab) = g.at(m - (m - last) * 1e-6);
            let diff = (0..3).map(|i| (ca[i] - cb[i]).abs()).fold((aa - ab).abs(), f32::max) as f64;
            let by_colour = (diff * 255.0 / 2.0).ceil();
            let by_length = ((m - last) * len_pt / 0.25).ceil();
            let by_share = ((m - last) / total * 256.0).ceil();
            let n = by_colour.min(by_length).min(by_share).max(1.0) as usize;
            for k in 1..=n {
                ts.push(last + (m - last) * k as f64 / n as f64);
            }
        }
        ts
    };
    if !g.radial {
        let d = g.p1 - g.p0;
        let l2 = d.hypot2();
        if l2 < 1e-18 {
            return out;
        }
        let perp = Vec2::new(-d.y, d.x) / l2.sqrt();
        let (mut tmin, mut tmax, mut smin, mut smax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for c in &corners {
            let t = (*c - g.p0).dot(d) / l2;
            let s = (*c - g.p0).dot(perp);
            tmin = tmin.min(t);
            tmax = tmax.max(t);
            smin = smin.min(s);
            smax = smax.max(s);
        }
        let ts = breaks(tmin, tmax, unit * l2.sqrt());
        for w in ts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (c, al) = g.at((a + b) / 2.0);
            // Each band reaches the far end and the next one paints over the rest: no seams show
            // between bands where renderers smooth edges.
            let quad = [g.p0 + d * a + perp * smin, g.p0 + d * tmax + perp * smin, g.p0 + d * tmax + perp * smax, g.p0 + d * a + perp * smax];
            out.push((quad.iter().map(|p| g.xf * *p).collect(), c, al));
        }
    } else {
        // Circles from the focal one (t = 0) to the outer one (t = 1).
        let c_at = |t: f64| g.p0 + (g.p1 - g.p0) * t;
        let r_at = |t: f64| g.r0 + (g.r1 - g.r0) * t;
        let mut tmax = 1.0f64;
        for c in &corners {
            let reach = |t: f64| (*c - c_at(t)).hypot() <= r_at(t);
            if reach(1.0) {
                continue;
            }
            let (mut lo, mut hi) = (1.0, 2.0);
            while !reach(hi) && hi < 1e6 {
                lo = hi;
                hi *= 2.0;
            }
            for _ in 0..50 {
                let m = (lo + hi) / 2.0;
                if reach(m) {
                    hi = m;
                } else {
                    lo = m;
                }
            }
            tmax = tmax.max(hi);
        }
        let last = if g.spread == Spread::Pad { 1.0 } else { tmax };
        let ts = breaks(0.0, last, unit * r_at(1.0).abs().max(1e-9));
        // The area outside the last circle first.
        let (c_out, a_out) = g.at(last);
        out.push((vec![Point::new(area.x0, area.y0), Point::new(area.x1, area.y0), Point::new(area.x1, area.y1), Point::new(area.x0, area.y1)], c_out, a_out));
        for w in ts.windows(2).rev() {
            let (a, b) = (w[0], w[1]);
            let (c, al) = g.at((a + b) / 2.0);
            let centre = c_at(b);
            let r = r_at(b);
            if r <= 0.0 {
                continue;
            }
            let rp = r * unit;
            let n = ((std::f64::consts::PI / (1.0 - (tol / rp).min(1.0)).acos()).ceil() as usize).clamp(16, 256);
            let poly: Vec<Point> = (0..n)
                .map(|k| {
                    let ang = k as f64 / n as f64 * std::f64::consts::TAU;
                    g.xf * (centre + Vec2::new(ang.cos(), ang.sin()) * r)
                })
                .collect();
            out.push((poly, c, al));
        }
    }
    out
}

/// A gradient-filled area as flat polygons: each band cut to the area, to fill (even-odd if the
/// area is) in order.
fn gradient_polygons(g: &Gradient, area_polys: &[Vec<Point>], tol: f64) -> Vec<(Vec<Vec<Point>>, Rgb)> {
    let mut bb: Option<Rect> = None;
    for p in area_polys {
        for q in p {
            let r = Rect::from_points(*q, *q);
            bb = Some(bb.map_or(r, |b| b.union(r)));
        }
    }
    let Some(bb) = bb else { return vec![] };
    let mut out = vec![];
    for (band, c, _) in gradient_bands(g, bb, tol) {
        let pieces: Vec<Vec<Point>> = area_polys.iter().map(|p| clip_convex(p, &band)).filter(|p| p.len() > 2).collect();
        if !pieces.is_empty() {
            out.push((pieces, c));
        }
    }
    out
}

// =============================================================================================
// Drawing items into pixels (rasterized transparency, previews)

fn ts(a: Affine) -> tiny_skia::Transform {
    let c = a.as_coeffs();
    tiny_skia::Transform::from_row(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32, c[4] as f32, c[5] as f32)
}

fn skia_path(p: &BezPath) -> Option<tiny_skia::Path> {
    let mut b = tiny_skia::PathBuilder::new();
    for el in p.elements() {
        match el {
            PathEl::MoveTo(a) => b.move_to(a.x as f32, a.y as f32),
            PathEl::LineTo(a) => b.line_to(a.x as f32, a.y as f32),
            PathEl::QuadTo(c, a) => b.quad_to(c.x as f32, c.y as f32, a.x as f32, a.y as f32),
            PathEl::CurveTo(c1, c2, a) => b.cubic_to(c1.x as f32, c1.y as f32, c2.x as f32, c2.y as f32, a.x as f32, a.y as f32),
            PathEl::ClosePath => b.close(),
        }
    }
    b.finish()
}

/// A paint for tiny-skia; `to_px` takes page space to pixels (`space` to page: where the path
/// drawn with it lives, page space unless it is a stroke drawn in its own).
fn skia_paint(p: &Paint, opacity: f32, to_px: Affine, space: Affine) -> Option<tiny_skia::Paint<'static>> {
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    match p {
        Paint::Solid(c) => {
            let [r, g, b] = rgb8(*c);
            paint.set_color_rgba8(r, g, b, (opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        Paint::Gradient(g) => {
            let stops: Vec<tiny_skia::GradientStop> = g
                .stops
                .iter()
                .map(|s| {
                    let [r, gg, b] = rgb8(s.c);
                    tiny_skia::GradientStop::new(s.t as f32, tiny_skia::Color::from_rgba8(r, gg, b, ((s.a * opacity).clamp(0.0, 1.0) * 255.0).round() as u8))
                })
                .collect();
            let mode = match g.spread {
                Spread::Pad => tiny_skia::SpreadMode::Pad,
                Spread::Reflect => tiny_skia::SpreadMode::Reflect,
                Spread::Repeat => tiny_skia::SpreadMode::Repeat,
            };
            // The shader's transform is relative to the path's space.
            let inv = if space.determinant().abs() > 1e-12 { space.inverse() } else { Affine::IDENTITY };
            let t = ts(inv * g.xf);
            let _ = to_px;
            let shader = if g.radial {
                tiny_skia::RadialGradient::new(tiny_skia::Point::from_xy(g.p0.x as f32, g.p0.y as f32), g.r0 as f32, tiny_skia::Point::from_xy(g.p1.x as f32, g.p1.y as f32), g.r1 as f32, stops, mode, t)
            } else {
                tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(g.p0.x as f32, g.p0.y as f32), tiny_skia::Point::from_xy(g.p1.x as f32, g.p1.y as f32), stops, mode, t)
            };
            paint.shader = shader?;
        }
    }
    Some(paint)
}

fn skia_blend(b: usvg::BlendMode) -> tiny_skia::BlendMode {
    use tiny_skia::BlendMode as T;
    match b {
        usvg::BlendMode::Normal => T::SourceOver,
        usvg::BlendMode::Multiply => T::Multiply,
        usvg::BlendMode::Screen => T::Screen,
        usvg::BlendMode::Overlay => T::Overlay,
        usvg::BlendMode::Darken => T::Darken,
        usvg::BlendMode::Lighten => T::Lighten,
        usvg::BlendMode::ColorDodge => T::ColorDodge,
        usvg::BlendMode::ColorBurn => T::ColorBurn,
        usvg::BlendMode::HardLight => T::HardLight,
        usvg::BlendMode::SoftLight => T::SoftLight,
        usvg::BlendMode::Difference => T::Difference,
        usvg::BlendMode::Exclusion => T::Exclusion,
        usvg::BlendMode::Hue => T::Hue,
        usvg::BlendMode::Saturation => T::Saturation,
        usvg::BlendMode::Color => T::Color,
        usvg::BlendMode::Luminosity => T::Luminosity,
        usvg::BlendMode::PlusLighter => T::Plus,
    }
}

fn skia_pixmap(px: &image::RgbaImage) -> Option<tiny_skia::Pixmap> {
    let mut pm = tiny_skia::Pixmap::new(px.width(), px.height())?;
    for (d, s) in pm.pixels_mut().iter_mut().zip(px.pixels()) {
        *d = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
    }
    Some(pm)
}

fn clip_mask(clips: &[Arc<ClipShape>], w: u32, h: u32, to_px: Affine) -> Option<tiny_skia::Mask> {
    if clips.is_empty() {
        return None;
    }
    let mut mask = tiny_skia::Mask::new(w, h)?;
    for (i, c) in clips.iter().enumerate() {
        let rule = if c.even_odd { tiny_skia::FillRule::EvenOdd } else { tiny_skia::FillRule::Winding };
        let Some(p) = skia_path(&c.path) else {
            // An empty clip hides everything.
            mask.clear();
            return Some(mask);
        };
        if i == 0 {
            mask.fill_path(&p, rule, true, ts(to_px));
        } else {
            mask.intersect_path(&p, rule, true, ts(to_px));
        }
    }
    Some(mask)
}

/// Draws items into pixels: `region` of the page (pt) onto a `w`×`h` pixmap, over `bg` (or
/// transparent).
fn render(items: &[&Item], region: Rect, w: u32, h: u32, bg: Option<[u8; 4]>) -> Option<tiny_skia::Pixmap> {
    let mut pm = tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
    if let Some([r, g, b, a]) = bg {
        pm.fill(tiny_skia::Color::from_rgba8(r, g, b, a));
    }
    let to_px = Affine::scale_non_uniform(w as f64 / region.width().max(1e-9), h as f64 / region.height().max(1e-9)) * Affine::translate((-region.x0, -region.y0));
    let view = region.inflate(1.0, 1.0);
    for it in items {
        if it.bounds().map_or(false, |b| !b.intersect(view).is_zero_area() || b.is_zero_area()) {
            draw_item(it, to_px, &mut pm);
        }
    }
    Some(pm)
}

fn draw_item(it: &Item, to_px: Affine, pm: &mut tiny_skia::Pixmap) {
    let (w, h) = (pm.width(), pm.height());
    let mask = clip_mask(it.clips(), w, h, to_px);
    match it {
        Item::Path(p) => {
            if let Some(f) = &p.fill {
                if let (Some(sp), Some(paint)) = (skia_path(&p.path), skia_paint(&f.paint, f.opacity, to_px, Affine::IDENTITY)) {
                    let rule = if f.even_odd { tiny_skia::FillRule::EvenOdd } else { tiny_skia::FillRule::Winding };
                    pm.fill_path(&sp, &paint, rule, ts(to_px), mask.as_ref());
                }
            }
            if let Some(s) = &p.stroke {
                if s.xf.determinant().abs() < 1e-12 {
                    return;
                }
                let local = s.local(&p.path);
                let (Some(lp), Some(paint)) = (skia_path(&local), skia_paint(&s.paint, s.opacity, to_px, s.xf)) else { return };
                let mut st = tiny_skia::Stroke { width: s.width as f32, miter_limit: s.miter as f32, ..Default::default() };
                st.line_cap = match s.cap {
                    Cap::Butt => tiny_skia::LineCap::Butt,
                    Cap::Round => tiny_skia::LineCap::Round,
                    Cap::Square => tiny_skia::LineCap::Square,
                };
                st.line_join = match s.join {
                    Join::Miter => tiny_skia::LineJoin::Miter,
                    Join::Round => tiny_skia::LineJoin::Round,
                    Join::Bevel => tiny_skia::LineJoin::Bevel,
                };
                if !s.dash.is_empty() {
                    st.dash = tiny_skia::StrokeDash::new(s.dash.iter().map(|v| *v as f32).collect(), s.dash_offset as f32);
                }
                pm.stroke_path(&lp, &paint, &st, ts(to_px * s.xf), mask.as_ref());
            }
        }
        Item::Image(im) => {
            let Some(src) = skia_pixmap(&im.px) else { return };
            let paint = tiny_skia::Paint {
                shader: tiny_skia::Pattern::new(src.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bicubic, im.opacity, tiny_skia::Transform::identity()),
                anti_alias: true,
                ..Default::default()
            };
            if let Some(r) = tiny_skia::Rect::from_xywh(0.0, 0.0, im.px.width() as f32, im.px.height() as f32) {
                pm.fill_rect(r, &paint, ts(to_px * im.xf), mask.as_ref());
            }
        }
        Item::Group(g) => {
            let Some(mut layer) = tiny_skia::Pixmap::new(w, h) else { return };
            for c in &g.items {
                draw_item(c, to_px, &mut layer);
            }
            let paint = tiny_skia::PixmapPaint { opacity: g.opacity, blend_mode: skia_blend(g.blend), quality: tiny_skia::FilterQuality::Nearest };
            pm.draw_pixmap(0, 0, layer.as_ref(), &paint, tiny_skia::Transform::identity(), mask.as_ref());
        }
    }
}

/// Pixels (straight RGBA) of a pixmap.
fn unpremultiply(pm: &tiny_skia::Pixmap) -> image::RgbaImage {
    let mut img = image::RgbaImage::new(pm.width(), pm.height());
    for (d, s) in img.pixels_mut().zip(pm.pixels()) {
        let c = s.demultiply();
        *d = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

// =============================================================================================
// Transparency and pictures, made ready for a format

/// What a writer can take as it is.
#[derive(Clone, Copy, Default)]
struct Caps {
    /// Object opacity (CDR's uniform transparency): kept on paths instead of flattened.
    opacity: bool,
    /// Pictures with transparency.
    image_alpha: bool,
    /// Pictures turned, slanted or mirrored.
    image_any_xf: bool,
    /// Clip paths of any shape (otherwise pictures clipped by other than rectangles are drawn,
    /// clipped, into a picture).
    clipping: bool,
}

fn is_transparent(it: &Item, caps: Caps) -> bool {
    match it {
        Item::Group(_) => true,
        Item::Path(p) => {
            let paint_alpha = |pt: &Paint| matches!(pt, Paint::Gradient(g) if !g.opaque());
            if caps.opacity {
                return false;
            }
            p.fill.as_ref().map_or(false, |f| f.opacity < 0.999 || paint_alpha(&f.paint)) || p.stroke.as_ref().map_or(false, |s| s.opacity < 0.999 || paint_alpha(&s.paint))
        }
        Item::Image(im) => !caps.image_alpha && image_needs_backdrop(im),
    }
}

fn image_needs_backdrop(im: &ImageItem) -> bool {
    im.opacity < 0.999 || im.px.pixels().any(|p| p[3] < 255)
}

/// Transparency flattened into flat colours (`mult`: the opacity of the groups around).
fn flatten(items: Vec<Item>, mult: f32, caps: Caps, out: &mut Vec<Item>) {
    for it in items {
        match it {
            Item::Group(g) => flatten(g.items, mult * g.opacity, caps, out),
            Item::Path(mut p) => {
                let fix = |paint: &mut Paint, opacity: &mut f32| {
                    let a = *opacity * mult;
                    if caps.opacity {
                        // Kept as the object's transparency; a gradient's own goes over white.
                        *opacity = a;
                        if let Paint::Gradient(g) = paint {
                            if !g.opaque() {
                                let mut ng = (**g).clone();
                                for s in &mut ng.stops {
                                    s.c = over_white(s.c, s.a);
                                    s.a = 1.0;
                                }
                                *g = Arc::new(ng);
                            }
                        }
                        return;
                    }
                    match paint {
                        Paint::Solid(c) => *c = over_white(*c, a),
                        Paint::Gradient(g) => {
                            let mut ng = (**g).clone();
                            for s in &mut ng.stops {
                                s.c = over_white(s.c, s.a * a);
                                s.a = 1.0;
                            }
                            *g = Arc::new(ng);
                        }
                    }
                    *opacity = 1.0;
                };
                if let Some(f) = &mut p.fill {
                    fix(&mut f.paint, &mut f.opacity);
                }
                if let Some(s) = &mut p.stroke {
                    fix(&mut s.paint, &mut s.opacity);
                }
                out.push(Item::Path(p));
            }
            Item::Image(mut im) => {
                im.opacity *= mult;
                out.push(Item::Image(im));
            }
        }
    }
}

/// Whether a picture's placement keeps it upright and unmirrored (only scaled and moved).
fn axis_aligned(a: Affine) -> bool {
    let c = a.as_coeffs();
    c[1].abs() < 1e-9 && c[2].abs() < 1e-9 && c[0] > 0.0 && c[3] > 0.0
}

/// The items of a page made ready for a format: transparency flattened or rasterized, pictures
/// it cannot hold drawn with what is under them, pictures reduced to `max_image_dpi`.
fn prepare(sc: &Scene, opts: &VecOptions, caps: Caps) -> Vec<Item> {
    let mut items: Vec<Item> = vec![];
    match opts.transparency {
        Transparency::Flatten => {
            // Groups that blend (not just fade) cannot be flattened: they are drawn into pictures.
            for it in sc.items.iter().cloned() {
                match it {
                    Item::Group(ref g) if g.blend != usvg::BlendMode::Normal => items.push(it),
                    other => flatten(vec![other], 1.0, caps, &mut items),
                }
            }
        }
        Transparency::Rasterize => {
            for it in sc.items.iter().cloned() {
                match it {
                    // Opacity that the format keeps stays as it is.
                    Item::Group(ref g) if caps.opacity && g.blend == usvg::BlendMode::Normal => flatten(vec![it.clone()], 1.0, caps, &mut items),
                    other => items.push(other),
                }
            }
        }
    }
    // What is still transparent (or a picture the format cannot place) is drawn together with
    // what is under it into a picture of the area it covers.
    let page = sc.page_rect();
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for it in items {
        let needs = match &it {
            Item::Image(im) => {
                // Without clipping, only upright pictures cut by rectangles can be cropped.
                let cut = active_clips(&im.clips, image_rect(im));
                (!caps.image_alpha && image_needs_backdrop(im))
                    || (!caps.image_any_xf && !axis_aligned(im.xf))
                    || (!caps.clipping && !cut.is_empty() && !(axis_aligned(im.xf) && cut.iter().all(|c| c.rect.is_some())))
            }
            other => is_transparent(other, caps),
        };
        if !needs {
            out.push(it);
            continue;
        }
        let Some(b) = it.bounds() else { continue };
        let area = b.intersect(page);
        if area.width() <= 0.0 || area.height() <= 0.0 {
            continue;
        }
        let dpi = match &it {
            // A picture keeps about its own resolution.
            Item::Image(im) => {
                let s = im.xf.determinant().abs().sqrt().max(1e-9);
                (72.0 / s).clamp(36.0, opts.raster_dpi.max(36.0) as f64 * 2.0)
            }
            _ => opts.raster_dpi.max(36.0) as f64,
        };
        let mut k = dpi / 72.0;
        // At most 40 million pixels.
        let px = area.width() * area.height() * k * k;
        if px > 4.0e7 {
            k *= (4.0e7 / px).sqrt();
        }
        // Whole pixels: the area grows to fit them.
        let (pw, ph) = ((area.width() * k).ceil().max(1.0), (area.height() * k).ceil().max(1.0));
        let area = Rect::new(area.x0, area.y0, area.x0 + pw / k, area.y0 + ph / k);
        let mut refs: Vec<&Item> = out.iter().collect();
        refs.push(&it);
        let Some(pm) = render(&refs, area, pw as u32, ph as u32, Some([255, 255, 255, 255])) else { continue };
        let mut px = unpremultiply(&pm);
        for p in px.pixels_mut() {
            p[3] = 255;
        }
        out.push(Item::Image(ImageItem { px: Arc::new(px), jpeg: None, xf: Affine::translate((area.x0, area.y0)) * Affine::scale(1.0 / k), opacity: 1.0, clips: Arc::new(vec![]), layer: it.layer() }));
    }
    if opts.max_image_dpi > 0.0 {
        for it in &mut out {
            if let Item::Image(im) = it {
                downsample(im, opts.max_image_dpi as f64);
            }
        }
    }
    out
}

/// A picture finer than `dpi` on the page, reduced to it.
fn downsample(im: &mut ImageItem, dpi: f64) {
    let c = im.xf.as_coeffs();
    let (sx, sy) = ((c[0] * c[0] + c[1] * c[1]).sqrt(), (c[2] * c[2] + c[3] * c[3]).sqrt());
    if sx <= 0.0 || sy <= 0.0 {
        return;
    }
    let (dx, dy) = (72.0 / sx, 72.0 / sy);
    if dx <= dpi * 1.05 && dy <= dpi * 1.05 {
        return;
    }
    let (w, h) = (im.px.width() as f64, im.px.height() as f64);
    let nw = ((w * (dpi / dx).min(1.0)).round() as u32).max(1);
    let nh = ((h * (dpi / dy).min(1.0)).round() as u32).max(1);
    let small = image::imageops::resize(&*im.px, nw, nh, image::imageops::FilterType::CatmullRom);
    im.xf = im.xf * Affine::scale_non_uniform(w / nw as f64, h / nh as f64);
    im.px = Arc::new(small);
    im.jpeg = None;
}

// =============================================================================================
// Small helpers for writers

/// A number with at most `dec` decimals and no trailing zeros.
fn num(v: f64, dec: usize) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let mut s = format!("{:.*}", dec, v);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// Items in drawing order with the groups that are left (blend groups some formats keep)
/// opened up.
fn leaves(items: &[Item]) -> Vec<&Item> {
    let mut v = vec![];
    for it in items {
        match it {
            Item::Group(g) => v.extend(leaves(&g.items)),
            other => v.push(other),
        }
    }
    v
}

fn put_u16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}

fn put_u32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}

fn put_i32(o: &mut Vec<u8>, v: i32) {
    o.extend_from_slice(&v.to_le_bytes());
}

fn put_f64(o: &mut Vec<u8>, v: f64) {
    o.extend_from_slice(&v.to_le_bytes());
}

/// A picture as a bottom-up 24-bit DIB (BITMAPINFOHEADER then the rows), over white.
fn dib24(px: &image::RgbaImage) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (px.width(), px.height());
    let stride = ((w * 3 + 3) & !3) as usize;
    let mut head = vec![];
    put_u32(&mut head, 40);
    put_i32(&mut head, w as i32);
    put_i32(&mut head, h as i32);
    put_u16(&mut head, 1);
    put_u16(&mut head, 24);
    put_u32(&mut head, 0);
    put_u32(&mut head, (stride * h as usize) as u32);
    put_i32(&mut head, 2835);
    put_i32(&mut head, 2835);
    put_u32(&mut head, 0);
    put_u32(&mut head, 0);
    let mut bits = vec![0u8; stride * h as usize];
    for y in 0..h {
        let row = &mut bits[(h - 1 - y) as usize * stride..];
        for x in 0..w {
            let p = px.get_pixel(x, y);
            let a = p[3] as u32;
            let c = |v: u8| ((v as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            row[x as usize * 3] = c(p[2]);
            row[x as usize * 3 + 1] = c(p[1]);
            row[x as usize * 3 + 2] = c(p[0]);
        }
    }
    (head, bits)
}

/// The page rectangle a picture covers.
fn image_rect(im: &ImageItem) -> Rect {
    im.xf.transform_rect_bbox(Rect::new(0.0, 0.0, im.px.width() as f64, im.px.height() as f64))
}

/// The clips that cut something off `bounds` (a rectangle holding all of it cuts nothing).
fn active_clips(clips: &[Arc<ClipShape>], bounds: Rect) -> Vec<Arc<ClipShape>> {
    clips
        .iter()
        .filter(|c| match c.rect {
            Some(r) => !(r.x0 <= bounds.x0 + 1e-6 && r.y0 <= bounds.y0 + 1e-6 && r.x1 >= bounds.x1 - 1e-6 && r.y1 >= bounds.y1 - 1e-6),
            None => true,
        })
        .cloned()
        .collect()
}

/// Polygons as a path of closed straight subpaths.
fn poly_path(polys: &[Vec<Point>]) -> BezPath {
    let mut b = BezPath::new();
    for p in polys {
        if p.len() < 2 {
            continue;
        }
        b.move_to(p[0]);
        for q in &p[1..] {
            b.line_to(*q);
        }
        b.close_path();
    }
    b
}

/// The page area of a path item with its stroke.
fn path_bounds(p: &PathItem) -> Rect {
    let b = p.path.bounding_box();
    match &p.stroke {
        Some(s) => {
            let grow = s.page_width_max() * if s.join == Join::Miter { s.miter.max(1.0) } else { 1.0 } * 0.5 + 0.5;
            b.inflate(grow, grow)
        }
        None => b,
    }
}

// =============================================================================================
// Flat drawing: what formats without gradients or clipping draw (WMF, EMF, CDR, CMX)

/// A drawing step in flat colours, its clipping already done, in page space.
enum Flat {
    /// An area filled with one colour.
    Fill { path: BezPath, color: Rgb, even_odd: bool },
    /// A line drawn with a pen; `dash` is kept only when the writer said it can draw it.
    Line { path: BezPath, color: Rgb, width: f64, cap: Cap, join: Join, miter: f64, dash: Option<(Vec<f64>, f64)> },
    /// An upright picture (pixels → page: scale and move only), opaque.
    Picture { px: Arc<image::RgbaImage>, xf: Affine },
    /// Steps that make one thing (a gradient's bands).
    Group(Vec<Flat>),
}

/// Prepared items as flat steps. `keep_dash(dashes, width, offset)` says whether the writer can
/// draw a dash pattern itself (otherwise the dashes become separate pieces of line).
fn flat_items(items: &[Item], tol: f64, keep_dash: &dyn Fn(&[f64], f64, f64) -> bool) -> Vec<Flat> {
    let mut out = vec![];
    for it in leaves(items) {
        match it {
            Item::Path(p) => flat_path(p, tol, keep_dash, &mut out),
            Item::Image(im) => flat_image(im, &mut out),
            Item::Group(_) => {}
        }
    }
    out
}

fn flat_path(p: &PathItem, tol: f64, keep_dash: &dyn Fn(&[f64], f64, f64) -> bool, out: &mut Vec<Flat>) {
    if p.path.elements().is_empty() {
        return;
    }
    let clips = active_clips(&p.clips, path_bounds(p));
    if let Some(f) = &p.fill {
        flat_area(&p.path, f.even_odd, &f.paint, &clips, tol, out);
    }
    if let Some(s) = &p.stroke {
        match (&s.paint, s.page_width()) {
            (Paint::Solid(c), Some(width)) if clips.is_empty() => {
                let mut path = p.path.clone();
                let mut dash = None;
                if let Some((d, off)) = s.page_dash().filter(|(d, _)| !d.is_empty()) {
                    if keep_dash(&d, width, off) {
                        dash = Some((d, off));
                    } else {
                        path = s.dashed(&p.path);
                    }
                }
                out.push(Flat::Line { path, color: *c, width, cap: s.cap, join: s.join, miter: s.miter, dash });
            }
            _ => {
                let outline = s.outline(&p.path, tol);
                flat_area(&outline, false, &s.paint, &clips, tol, out);
            }
        }
    }
}

/// An area filled with a paint, cut by clips.
fn flat_area(path: &BezPath, even_odd: bool, paint: &Paint, clips: &[Arc<ClipShape>], tol: f64, out: &mut Vec<Flat>) {
    let (shape, eo) = if clips.is_empty() {
        (path.clone(), even_odd)
    } else {
        let polys = clip_area(&polygons(path, tol), even_odd, clips, tol);
        if polys.is_empty() {
            return;
        }
        (poly_path(&polys), true)
    };
    match paint {
        Paint::Solid(c) => out.push(Flat::Fill { path: shape, color: *c, even_odd: eo }),
        Paint::Gradient(g) => {
            let polys = polygons(&shape, tol);
            let steps: Vec<Flat> = gradient_polygons(g, &polys, tol).into_iter().map(|(pieces, c)| Flat::Fill { path: poly_path(&pieces), color: c, even_odd: eo }).collect();
            if !steps.is_empty() {
                out.push(Flat::Group(steps));
            }
        }
    }
}

/// A picture cropped (to whole pixels) by the rectangles that clip it.
fn flat_image(im: &ImageItem, out: &mut Vec<Flat>) {
    let full = image_rect(im);
    let cut = active_clips(&im.clips, full);
    let mut px = im.px.clone();
    let mut xf = im.xf;
    if !cut.is_empty() && axis_aligned(xf) {
        let mut vis = full;
        for c in &cut {
            if let Some(r) = c.rect {
                vis = vis.intersect(r);
            }
        }
        if vis.width() <= 0.0 || vis.height() <= 0.0 {
            return;
        }
        let pr = xf.inverse().transform_rect_bbox(vis);
        let (w, h) = (px.width() as f64, px.height() as f64);
        let (x0, y0) = ((pr.x0 + 1e-6).floor().clamp(0.0, w), (pr.y0 + 1e-6).floor().clamp(0.0, h));
        let (x1, y1) = ((pr.x1 - 1e-6).ceil().clamp(0.0, w), (pr.y1 - 1e-6).ceil().clamp(0.0, h));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        if x0 > 0.0 || y0 > 0.0 || x1 < w || y1 < h {
            px = Arc::new(image::imageops::crop_imm(&*px, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image());
            xf = xf * Affine::translate((x0, y0));
        }
    }
    out.push(Flat::Picture { px, xf });
}

/// Whether a dash pattern is whole multiples of the line width (CorelDRAW's dashes), with no
/// offset.
fn dash_in_widths(d: &[f64], width: f64, offset: f64) -> bool {
    width > 1e-9
        && offset.abs() < 1e-6
        && d.len() % 2 == 0
        && d.len() <= 20
        && d.iter().all(|v| {
            let k = v / width;
            k.round() >= 1.0 && k.round() <= 1000.0 && (k - k.round()).abs() <= 0.05 * k.round().max(1.0)
        })
}

// =============================================================================================
// PostScript: EPS (one page) and PS (every page)

mod ps {
    use super::*;

    struct Ps<'a> {
        s: String,
        opts: &'a VecOptions,
        level3: bool,
        tol: f64,
    }

    pub(super) fn write(scenes: &[Scene], opts: &VecOptions, eps: bool) -> Result<Vec<u8>, String> {
        let caps = Caps { opacity: false, image_alpha: false, image_any_xf: true, clipping: true };
        let pages: Vec<Vec<Item>> = scenes.iter().map(|s| prepare(s, opts, caps)).collect();
        let level3 = opts.ps_level == PsLevel::Level3;
        // Each page's box in PostScript space (y up).
        let boxes: Vec<Rect> = scenes
            .iter()
            .zip(&pages)
            .map(|(sc, items)| {
                let r = if eps && opts.bounds == BoundsMode::Objects { items_bounds(items, sc.page_rect()).unwrap_or(Rect::ZERO) } else { sc.page_rect() };
                Rect::new(r.x0, sc.h - r.y1, r.x1, sc.h - r.y0)
            })
            .collect();
        let all = boxes.iter().skip(1).fold(boxes[0], |a, b| a.union(*b));
        let mut p = Ps { s: String::new(), opts, level3, tol: opts.tolerance.max(0.01) };
        let o = &mut p.s;
        o.push_str(if eps { "%!PS-Adobe-3.0 EPSF-3.0\n" } else { "%!PS-Adobe-3.0\n" });
        o.push_str("%%Creator: PressCraft\n");
        if !scenes[0].title.is_empty() {
            let _ = writeln!(o, "%%Title: {}", ps_string(&scenes[0].title));
        }
        let _ = writeln!(o, "%%BoundingBox: {} {} {} {}", all.x0.floor() as i64, all.y0.floor() as i64, all.x1.ceil() as i64, all.y1.ceil() as i64);
        let _ = writeln!(o, "%%HiResBoundingBox: {} {} {} {}", num(all.x0, 3), num(all.y0, 3), num(all.x1, 3), num(all.y1, 3));
        let _ = writeln!(o, "%%LanguageLevel: {}", if level3 { 3 } else { 2 });
        o.push_str("%%DocumentData: Clean7Bit\n");
        let _ = writeln!(o, "%%Pages: {}", scenes.len());
        if !eps {
            o.push_str("%%PageOrder: Ascend\n");
        }
        o.push_str("%%EndComments\n%%BeginProlog\n%%BeginResource: procset PressCraft-Vector 1.0 0\n");
        o.push_str(PROLOG);
        o.push_str("%%EndResource\n%%EndProlog\n%%BeginSetup\n%%EndSetup\n");
        for (i, (sc, items)) in scenes.iter().zip(&pages).enumerate() {
            let o = &mut p.s;
            let _ = writeln!(o, "%%Page: {} {}", i + 1, i + 1);
            if !eps {
                let b = boxes[i];
                let _ = writeln!(o, "%%PageBoundingBox: {} {} {} {}", b.x0.floor() as i64, b.y0.floor() as i64, b.x1.ceil() as i64, b.y1.ceil() as i64);
            }
            o.push_str("%%BeginPageSetup\n");
            if !eps {
                let _ = writeln!(o, "<< /PageSize [{} {}] >> setpagedevice", num(sc.w, 3), num(sc.h, 3));
            }
            o.push_str("/PCsave save def\nPCdict begin\n%%EndPageSetup\n");
            p.page(sc, items);
            p.s.push_str("end\nPCsave restore\nshowpage\n%%PageTrailer\n");
        }
        p.s.push_str("%%Trailer\n%%EOF\n");
        let ps = p.s.into_bytes();
        if eps && opts.eps_preview {
            let sc = &scenes[0];
            let b = boxes[0];
            let area = Rect::new(b.x0, sc.h - b.y1, b.x1, sc.h - b.y0);
            return Ok(dos_eps(ps, &pages[0], area));
        }
        Ok(ps)
    }

    /// Short names for the operators, in a dictionary of their own. `pcimg` draws a picture
    /// whose data follow it (dictionary and decoding filter name on the stack), reading the data
    /// to its end marker so nothing of it is left to be taken for program.
    pub(super) const PROLOG: &str = "/PCdict 40 dict def\nPCdict begin\n/m/moveto load def\n/l/lineto load def\n/c/curveto load def\n/h/closepath load def\n/n/newpath load def\n/f/fill load def\n/ef/eofill load def\n/s/stroke load def\n/W/clip load def\n/eW/eoclip load def\n/q/gsave load def\n/Q/grestore load def\n/w/setlinewidth load def\n/J/setlinecap load def\n/j/setlinejoin load def\n/M/setmiterlimit load def\n/d/setdash load def\n/rg/setrgbcolor load def\n/k/setcmykcolor load def\n/g/setgray load def\n/cm/concat load def\n/pcimg{currentfile/ASCII85Decode filter dup/PCsrc exch def exch filter 1 index exch/DataSource exch put image PCsrc flushfile}bind def\nend\n";

    impl Ps<'_> {
        fn page(&mut self, sc: &Scene, items: &[Item]) {
            // Page (y down) → PostScript (y up).
            let fy = Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, sc.h]);
            // The clip shapes in force (each one a gsave).
            let mut open: Vec<Arc<ClipShape>> = vec![];
            for it in leaves(items) {
                let chain = it.clips();
                let common = open.iter().zip(chain.iter()).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
                while open.len() > common {
                    open.pop();
                    self.s.push_str("Q\n");
                }
                for c in &chain[common..] {
                    self.s.push_str("q\n");
                    self.path(&(fy * c.path.clone()));
                    self.s.push_str(if c.even_odd { "eW n\n" } else { "W n\n" });
                    open.push(c.clone());
                }
                match it {
                    Item::Path(p) => self.path_item(p, fy),
                    Item::Image(im) => self.image(im, fy),
                    Item::Group(_) => {}
                }
            }
            for _ in open {
                self.s.push_str("Q\n");
            }
        }

        fn path(&mut self, p: &BezPath) {
            let o = &mut self.s;
            let mut last = Point::ZERO;
            let n = |v: f64| num(v, 3);
            for el in p.elements() {
                match *el {
                    PathEl::MoveTo(a) => {
                        let _ = writeln!(o, "{} {} m", n(a.x), n(a.y));
                        last = a;
                    }
                    PathEl::LineTo(a) => {
                        let _ = writeln!(o, "{} {} l", n(a.x), n(a.y));
                        last = a;
                    }
                    PathEl::QuadTo(q, a) => {
                        let (c1, c2) = (last + (q - last) * (2.0 / 3.0), a + (q - a) * (2.0 / 3.0));
                        let _ = writeln!(o, "{} {} {} {} {} {} c", n(c1.x), n(c1.y), n(c2.x), n(c2.y), n(a.x), n(a.y));
                        last = a;
                    }
                    PathEl::CurveTo(c1, c2, a) => {
                        let _ = writeln!(o, "{} {} {} {} {} {} c", n(c1.x), n(c1.y), n(c2.x), n(c2.y), n(a.x), n(a.y));
                        last = a;
                    }
                    PathEl::ClosePath => o.push_str("h\n"),
                }
            }
        }

        fn color(&mut self, c: Rgb) {
            let v = color_comps(c, self.opts);
            let ops: Vec<String> = v.iter().map(|x| num(*x as f64, 4)).collect();
            let op = match v.len() {
                1 => "g",
                3 => "rg",
                _ => "k",
            };
            let _ = writeln!(self.s, "{} {op}", ops.join(" "));
        }

        fn path_item(&mut self, p: &PathItem, fy: Affine) {
            if let Some(f) = &p.fill {
                match &f.paint {
                    Paint::Solid(c) => {
                        self.color(*c);
                        self.path(&(fy * p.path.clone()));
                        self.s.push_str(if f.even_odd { "ef\n" } else { "f\n" });
                    }
                    Paint::Gradient(g) => self.gradient_in(&p.path, f.even_odd, g, fy),
                }
            }
            if let Some(s) = &p.stroke {
                match &s.paint {
                    Paint::Solid(c) => {
                        self.color(*c);
                        let cap = match s.cap {
                            Cap::Butt => 0,
                            Cap::Round => 1,
                            Cap::Square => 2,
                        };
                        let join = match s.join {
                            Join::Miter => 0,
                            Join::Round => 1,
                            Join::Bevel => 2,
                        };
                        match (s.page_width(), s.page_dash()) {
                            (Some(width), Some((dash, off))) => {
                                self.path(&(fy * p.path.clone()));
                                self.stroke_params(width, cap, join, s.miter, &dash, off);
                                self.s.push_str("s\n");
                            }
                            _ => {
                                // Stretched: drawn in the path's own space.
                                let c = (fy * s.xf).as_coeffs();
                                let _ = writeln!(self.s, "q [{}] cm", c.iter().map(|v| num(*v, 6)).collect::<Vec<_>>().join(" "));
                                self.path(&s.local(&p.path));
                                self.stroke_params(s.width, cap, join, s.miter, &s.dash, s.dash_offset);
                                self.s.push_str("s Q\n");
                            }
                        }
                    }
                    Paint::Gradient(g) => {
                        let outline = s.outline(&p.path, self.tol);
                        self.gradient_in(&outline, false, g, fy);
                    }
                }
            }
        }

        fn stroke_params(&mut self, width: f64, cap: u8, join: u8, miter: f64, dash: &[f64], off: f64) {
            let d: Vec<String> = dash.iter().map(|v| num(*v, 3)).collect();
            let _ = writeln!(self.s, "{} w {cap} J {join} j {} M [{}] {} d", num(width, 3), num(miter.max(1.0), 3), d.join(" "), num(off, 3));
        }

        /// A gradient inside a shape (page space).
        fn gradient_in(&mut self, shape: &BezPath, even_odd: bool, g: &Gradient, fy: Affine) {
            let area = shape.bounding_box();
            if area.width() <= 0.0 || area.height() <= 0.0 {
                return;
            }
            self.s.push_str("q\n");
            self.path(&(fy * shape.clone()));
            self.s.push_str(if even_odd { "eW n\n" } else { "W n\n" });
            if self.level3 {
                self.shading(g, area, fy);
            } else {
                for (band, c, _) in gradient_bands(g, area, self.tol) {
                    self.color(c);
                    self.path(&(fy * poly_path(&[band])));
                    self.s.push_str("f\n");
                }
            }
            self.s.push_str("Q\n");
        }

        /// A smooth shading (level 3) over `area` (page space) inside the clip in force.
        fn shading(&mut self, g: &Gradient, area: Rect, fy: Affine) {
            if g.xf.determinant().abs() < 1e-12 {
                return;
            }
            let inv = g.xf.inverse();
            let corners = [Point::new(area.x0, area.y0), Point::new(area.x1, area.y0), Point::new(area.x1, area.y1), Point::new(area.x0, area.y1)].map(|p| inv * p);
            let c_at = |t: f64| g.p0 + (g.p1 - g.p0) * t;
            let r_at = |t: f64| g.r0 + (g.r1 - g.r0) * t;
            // The stretch of t the area needs.
            let (t0, t1) = if g.spread == Spread::Pad {
                (0.0, 1.0)
            } else if !g.radial {
                let d = g.p1 - g.p0;
                let l2 = d.hypot2().max(1e-18);
                let ts = corners.map(|c| (c - g.p0).dot(d) / l2);
                let lo = ts.iter().copied().fold(0.0, f64::min).max(-1e4).floor();
                let hi = ts.iter().copied().fold(1.0, f64::max).min(1e4).ceil();
                (lo, hi)
            } else {
                let mut tmax = 1.0f64;
                for c in &corners {
                    let mut t = 1.0;
                    while (*c - c_at(t)).hypot() > r_at(t) && t < 1e4 {
                        t *= 1.5;
                    }
                    tmax = tmax.max(t);
                }
                (0.0, tmax.ceil())
            };
            let stops = spread_stops(g, t0, t1);
            let comps: Vec<(f64, Vec<f32>)> = stops.iter().map(|(t, c)| (*t, color_comps(*c, self.opts))).collect();
            let space = match comps[0].1.len() {
                1 => "/DeviceGray",
                3 => "/DeviceRGB",
                _ => "/DeviceCMYK",
            };
            let function = ps_function(&comps, t0, t1);
            let m = (fy * g.xf).as_coeffs();
            let _ = writeln!(self.s, "[{}] cm", m.iter().map(|v| num(*v, 6)).collect::<Vec<_>>().join(" "));
            let n = |v: f64| num(v, 4);
            let coords = if g.radial {
                let (a, b) = (c_at(t0), c_at(t1));
                format!("{} {} {} {} {} {}", n(a.x), n(a.y), n(r_at(t0).max(0.0)), n(b.x), n(b.y), n(r_at(t1).max(0.0)))
            } else {
                let (a, b) = (c_at(t0), c_at(t1));
                format!("{} {} {} {}", n(a.x), n(a.y), n(b.x), n(b.y))
            };
            let _ = writeln!(
                self.s,
                "<< /ShadingType {} /ColorSpace {space}\n/Coords [{coords}]\n/Domain [{} {}] /Extend [true true]\n/Function {function} >> shfill",
                if g.radial { 3 } else { 2 },
                n(t0),
                n(t1)
            );
        }

        fn image(&mut self, im: &ImageItem, fy: Affine) {
            let (w, h) = (im.px.width(), im.px.height());
            let m = (fy * im.xf).as_coeffs();
            let _ = writeln!(self.s, "q [{}] cm", m.iter().map(|v| num(*v, 6)).collect::<Vec<_>>().join(" "));
            // A JPEG goes in as it is when its colours suit the colour mode.
            let jpeg = im.jpeg.as_ref().and_then(|j| {
                let n = jpeg_components(j)?;
                let ok = match self.opts.color {
                    ColorMode::Rgb => n == 3 || n == 1,
                    ColorMode::Gray => n == 1,
                    ColorMode::Cmyk => n == 1 && self.opts.to_cmyk.is_none(),
                };
                ok.then_some((j.clone(), n))
            });
            let (space, ncomp, filter, data) = match jpeg {
                Some((j, n)) => (if n == 1 { "/DeviceGray" } else { "/DeviceRGB" }, n as usize, "/DCTDecode", j.as_ref().clone()),
                None => {
                    let mut raw = Vec::with_capacity((w * h) as usize * 4);
                    let mut ncomp = 3;
                    for p in im.px.pixels() {
                        let c = over_white([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0], p[3] as f32 / 255.0);
                        let v = color_comps(c, self.opts);
                        ncomp = v.len();
                        raw.extend(v.iter().map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8));
                    }
                    let space = match ncomp {
                        1 => "/DeviceGray",
                        3 => "/DeviceRGB",
                        _ => "/DeviceCMYK",
                    };
                    if self.level3 {
                        (space, ncomp, "/FlateDecode", miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6))
                    } else {
                        (space, ncomp, "/RunLengthDecode", run_length(&raw))
                    }
                }
            };
            let decode = vec!["0 1"; ncomp].join(" ");
            let _ = writeln!(self.s, "{space} setcolorspace\n<< /ImageType 1 /Width {w} /Height {h} /BitsPerComponent 8 /Decode [{decode}] /ImageMatrix [1 0 0 1 0 0] >> {filter} pcimg");
            ascii85(&data, &mut self.s);
            self.s.push_str("Q\n");
        }
    }

    /// The colour components written for an RGB colour in the colour mode.
    pub(super) fn color_comps(c: Rgb, opts: &VecOptions) -> Vec<f32> {
        match opts.color {
            ColorMode::Rgb => c.iter().map(|v| v.clamp(0.0, 1.0)).collect(),
            ColorMode::Gray => vec![to_gray(c)],
            ColorMode::Cmyk => to_cmyk(c, opts.to_cmyk.as_ref()).to_vec(),
        }
    }

    /// The gradient's stops laid out over t0..t1 with its spread (repeated or mirrored copies).
    fn spread_stops(g: &Gradient, t0: f64, t1: f64) -> Vec<(f64, Rgb)> {
        let base: Vec<(f64, Rgb)> = g.stops.iter().map(|s| (s.t.clamp(0.0, 1.0), s.c)).collect();
        let mut period: Vec<(f64, Rgb)> = vec![(0.0, base[0].1)];
        period.extend(base.iter().copied());
        period.push((1.0, base[base.len() - 1].1));
        if g.spread == Spread::Pad {
            return period;
        }
        let mut out: Vec<(f64, Rgb)> = vec![];
        for k in (t0.floor() as i64)..(t1.ceil() as i64) {
            let mirror = g.spread == Spread::Reflect && k.rem_euclid(2) == 1;
            let p: Vec<(f64, Rgb)> = if mirror { period.iter().rev().map(|(t, c)| (1.0 - t, *c)).collect() } else { period.clone() };
            out.extend(p.into_iter().map(|(t, c)| (k as f64 + t, c)));
        }
        out
    }

    /// A PostScript function (type 2, or type 3 stitching type 2 pieces) through the stops over
    /// t0..t1. A stop repeated at one place makes a sharp step there.
    fn ps_function(stops: &[(f64, Vec<f32>)], t0: f64, t1: f64) -> String {
        let n = |v: f64| num(v, 5);
        let arr = |c: &[f32]| c.iter().map(|v| num(*v as f64, 4)).collect::<Vec<_>>().join(" ");
        let mut pieces: Vec<(f64, &[f32], &[f32])> = vec![];
        for w in stops.windows(2) {
            if w[1].0 - w[0].0 > 1e-9 {
                pieces.push((w[0].0, w[0].1.as_slice(), w[1].1.as_slice()));
            }
        }
        if pieces.is_empty() {
            let c = arr(&stops[0].1);
            return format!("<< /FunctionType 2 /Domain [{} {}] /C0 [{c}] /C1 [{c}] /N 1 >>", n(t0), n(t1));
        }
        if pieces.len() == 1 {
            return format!("<< /FunctionType 2 /Domain [{} {}] /C0 [{}] /C1 [{}] /N 1 >>", n(t0), n(t1), arr(pieces[0].1), arr(pieces[0].2));
        }
        let fns: Vec<String> = pieces.iter().map(|(_, a, b)| format!("<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >>", arr(a), arr(b))).collect();
        let bounds: Vec<String> = pieces[1..].iter().map(|p| n(p.0)).collect();
        // One piece a line: DSC lines stay short.
        let mut bl = String::new();
        for (i, v) in bounds.iter().enumerate() {
            bl.push_str(if i % 8 == 7 { "\n" } else if i > 0 { " " } else { "" });
            bl.push_str(v);
        }
        let mut el = String::new();
        for i in 0..pieces.len() {
            el.push_str(if i % 16 == 15 { "\n" } else if i > 0 { " " } else { "" });
            el.push_str("0 1");
        }
        format!("<< /FunctionType 3 /Domain [{} {}]\n/Functions [\n{}\n]\n/Bounds [{bl}]\n/Encode [{el}] >>", n(t0), n(t1), fns.join("\n"))
    }

    /// A PostScript string: ASCII as it is, the rest as octal escapes (Latin-1, else '?').
    pub(super) fn ps_string(s: &str) -> String {
        let mut o = String::from("(");
        for ch in s.chars() {
            match ch {
                '(' | ')' | '\\' => {
                    o.push('\\');
                    o.push(ch);
                }
                ' '..='~' => o.push(ch),
                _ => {
                    let b = if (ch as u32) < 256 { ch as u32 } else { '?' as u32 };
                    let _ = write!(o, "\\{:03o}", b);
                }
            }
        }
        o.push(')');
        o
    }

    /// ASCII85 data ending with `~>`, in lines of at most 76 characters, none starting with `%`.
    pub(super) fn ascii85(data: &[u8], o: &mut String) {
        let mut line = 0usize;
        let mut put = |o: &mut String, ch: char| {
            if line == 0 && ch == '%' {
                o.push(' ');
                line = 1;
            }
            o.push(ch);
            line += 1;
            if line >= 75 {
                o.push('\n');
                line = 0;
            }
        };
        for chunk in data.chunks(4) {
            let mut b = [0u8; 4];
            b[..chunk.len()].copy_from_slice(chunk);
            let v = u32::from_be_bytes(b);
            if chunk.len() == 4 && v == 0 {
                put(o, 'z');
                continue;
            }
            let mut digits = [0u8; 5];
            let mut x = v;
            for i in (0..5).rev() {
                digits[i] = (x % 85) as u8;
                x /= 85;
            }
            for d in &digits[..chunk.len() + 1] {
                put(o, (b'!' + d) as char);
            }
        }
        o.push_str("~>\n");
    }

    /// PostScript's RunLengthDecode encoding.
    pub(super) fn run_length(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + data.len() / 64 + 2);
        let mut i = 0;
        while i < data.len() {
            let mut r = 1;
            while i + r < data.len() && r < 128 && data[i + r] == data[i] {
                r += 1;
            }
            if r >= 2 {
                out.push((257 - r) as u8);
                out.push(data[i]);
                i += r;
                continue;
            }
            // Literal bytes up to the next pair of equal ones (at most 128).
            let start = i;
            i += 1;
            while i < data.len() && i - start < 128 && !(i + 1 < data.len() && data[i + 1] == data[i]) {
                i += 1;
            }
            out.push((i - start - 1) as u8);
            out.extend_from_slice(&data[start..i]);
        }
        out.push(128);
        out
    }

    /// A DOS EPS: the PostScript with a TIFF preview of `area` (page space).
    fn dos_eps(ps: Vec<u8>, items: &[Item], area: Rect) -> Vec<u8> {
        let k = (1200.0 / area.width().max(area.height()).max(1.0)).min(2.0);
        let (w, h) = (((area.width() * k).round() as u32).max(1), ((area.height() * k).round() as u32).max(1));
        let refs: Vec<&Item> = items.iter().collect();
        let tiff = match render(&refs, area, w, h, Some([255, 255, 255, 255])) {
            Some(pm) => tiff_rgb(&unpremultiply(&pm), 72.0 * k),
            None => vec![],
        };
        let mut o = Vec::with_capacity(30 + ps.len() + tiff.len());
        o.extend_from_slice(&[0xC5, 0xD0, 0xD3, 0xC6]);
        put_u32(&mut o, 30);
        put_u32(&mut o, ps.len() as u32);
        put_u32(&mut o, 0);
        put_u32(&mut o, 0);
        put_u32(&mut o, if tiff.is_empty() { 0 } else { 30 + ps.len() as u32 });
        put_u32(&mut o, tiff.len() as u32);
        put_u16(&mut o, 0xFFFF);
        o.extend_from_slice(&ps);
        o.extend_from_slice(&tiff);
        o
    }

    /// An uncompressed baseline RGB TIFF.
    pub(super) fn tiff_rgb(img: &image::RgbaImage, dpi: f64) -> Vec<u8> {
        let (w, h) = (img.width(), img.height());
        let data_len = w * h * 3;
        // Header, the pixels, the bits per sample, the resolutions, then the directory.
        let data_at = 8u32;
        let bps_at = data_at + data_len;
        let res_at = (bps_at + 6 + 3) & !3;
        let ifd_at = res_at + 16;
        let mut o = Vec::with_capacity((ifd_at + 160) as usize);
        o.extend_from_slice(b"II");
        put_u16(&mut o, 42);
        put_u32(&mut o, ifd_at);
        for p in img.pixels() {
            o.extend_from_slice(&[p[0], p[1], p[2]]);
        }
        for _ in 0..3 {
            put_u16(&mut o, 8);
        }
        while (o.len() as u32) < res_at {
            o.push(0);
        }
        let r = (dpi * 100.0).round().max(1.0) as u32;
        for _ in 0..2 {
            put_u32(&mut o, r);
            put_u32(&mut o, 100);
        }
        let entries: [(u16, u16, u32, u32); 12] = [
            (256, 4, 1, w),
            (257, 4, 1, h),
            (258, 3, 3, bps_at),
            (259, 3, 1, 1),
            (262, 3, 1, 2),
            (273, 4, 1, data_at),
            (277, 3, 1, 3),
            (278, 4, 1, h),
            (279, 4, 1, data_len),
            (282, 5, 1, res_at),
            (283, 5, 1, res_at + 8),
            (296, 3, 1, 2),
        ];
        put_u16(&mut o, entries.len() as u16);
        for (tag, ty, count, value) in entries {
            put_u16(&mut o, tag);
            put_u16(&mut o, ty);
            put_u32(&mut o, count);
            // A single short sits in the first two bytes of the field.
            if ty == 3 && count == 1 {
                put_u16(&mut o, value as u16);
                put_u16(&mut o, 0);
            } else {
                put_u32(&mut o, value);
            }
        }
        put_u32(&mut o, 0);
        o
    }
}

// =============================================================================================
// Windows metafiles: WMF (16-bit, with the Aldus placeable header) and EMF

/// A colour as a Windows COLORREF (0x00BBGGRR).
fn colorref(c: Rgb) -> u32 {
    let [r, g, b] = rgb8(c);
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// GDI pen style bits for caps and joins (geometric pens).
fn gdi_cap_join(cap: Cap, join: Join) -> u32 {
    let c = match cap {
        Cap::Round => 0x000,
        Cap::Square => 0x100,
        Cap::Butt => 0x200,
    };
    let j = match join {
        Join::Round => 0x0000,
        Join::Bevel => 0x1000,
        Join::Miter => 0x2000,
    };
    c | j
}

/// Logical units a point for a metafile: `units_per_inch` lowered so the page fits `limit`.
fn metafile_scale(sc: &Scene, units_per_inch: u32, limit: f64) -> (f64, f64) {
    let mut upi = units_per_inch.clamp(72, 100_000) as f64;
    let inches = sc.w.max(sc.h) / 72.0;
    if inches * upi > limit {
        upi = (limit / inches).floor().max(1.0);
    }
    (upi, upi / 72.0)
}

/// The page made ready for a metafile: without pictures when they are not wanted (transparency
/// is then flattened, since rasterizing it would make pictures, and blend modes are dropped).
fn metafile_items(sc: &Scene, opts: &VecOptions) -> Vec<Item> {
    let caps = Caps { opacity: false, image_alpha: false, image_any_xf: false, clipping: false };
    if opts.metafile_pictures {
        return prepare(sc, opts, caps);
    }
    fn strip(items: &[Item]) -> Vec<Item> {
        let mut out = vec![];
        for it in items {
            match it {
                Item::Image(_) => {}
                Item::Path(p) => out.push(Item::Path(p.clone())),
                Item::Group(g) => {
                    let inner = strip(&g.items);
                    if !inner.is_empty() {
                        out.push(Item::Group(GroupItem { opacity: g.opacity, blend: usvg::BlendMode::Normal, items: inner, clips: g.clips.clone(), layer: g.layer }));
                    }
                }
            }
        }
        out
    }
    let bare = Scene { items: strip(&sc.items), ..sc.clone() };
    prepare(&bare, &VecOptions { transparency: Transparency::Flatten, ..opts.clone() }, caps)
}

/// Items reaching out of `r` clipped by it (WMF's 16-bit coordinates cannot go far off the page).
fn clip_items_to(items: Vec<Item>, r: Rect) -> Vec<Item> {
    let shape = Arc::new(ClipShape { path: r.to_path(0.1), even_odd: false, rect: Some(r) });
    items
        .into_iter()
        .map(|mut it| {
            let inside = it.bounds().map_or(true, |b| b.x0 >= r.x0 && b.y0 >= r.y0 && b.x1 <= r.x1 && b.y1 <= r.y1);
            if !inside {
                let add = |c: &mut Clips| {
                    let mut v = (**c).clone();
                    v.push(shape.clone());
                    *c = Arc::new(v);
                };
                match &mut it {
                    Item::Path(p) => add(&mut p.clips),
                    Item::Image(i) => add(&mut i.clips),
                    Item::Group(g) => add(&mut g.clips),
                }
            }
            it
        })
        .collect()
}

/// The largest miter ratio (miter length / line width) at the corners of a path's subpaths.
fn max_miter_ratio(path: &BezPath) -> f64 {
    let dir_out = |s: &Seg| -> Vec2 {
        match *s {
            Seg::Line(a, b) => b - a,
            Seg::Curve(a, c1, c2, b) => [c1 - a, c2 - a, b - a].into_iter().find(|v| v.hypot() > 1e-9).unwrap_or(Vec2::ZERO),
        }
    };
    let dir_in = |s: &Seg| -> Vec2 {
        match *s {
            Seg::Line(a, b) => b - a,
            Seg::Curve(a, c1, c2, b) => [b - c2, b - c1, b - a].into_iter().find(|v| v.hypot() > 1e-9).unwrap_or(Vec2::ZERO),
        }
    };
    let mut worst = 1.0f64;
    for (segs, closed) in subpaths(path) {
        let n = segs.len();
        let joints = if closed { n } else { n.saturating_sub(1) };
        for i in 0..joints {
            let (a, b) = (dir_in(&segs[i]), dir_out(&segs[(i + 1) % n]));
            let (la, lb) = (a.hypot(), b.hypot());
            if la < 1e-9 || lb < 1e-9 {
                continue;
            }
            // The angle between the two pieces: π − the turn.
            let cos_turn = (a.dot(b) / (la * lb)).clamp(-1.0, 1.0);
            let half = (std::f64::consts::PI - cos_turn.acos()) / 2.0;
            let s = half.sin();
            worst = worst.max(if s < 1e-6 { 1e6 } else { 1.0 / s });
        }
    }
    worst
}

/// Lines a metafile reader might join otherwise than SVG (a miter that SVG cuts off or that a
/// reader would cut off by its own limit: GDI's is 10, and WMF cannot say another) become their
/// exact outline, filled.
fn metafile_steps(flat: Vec<Flat>, tol: f64) -> Vec<Flat> {
    flat.into_iter()
        .map(|f| match f {
            Flat::Group(v) => Flat::Group(metafile_steps(v, tol)),
            Flat::Line { path, color, width, cap, join: Join::Miter, miter, dash } if max_miter_ratio(&path) > miter.min(7.5) => {
                let st = kurbo::Stroke::new(width)
                    .with_caps(match cap {
                        Cap::Butt => kurbo::Cap::Butt,
                        Cap::Round => kurbo::Cap::Round,
                        Cap::Square => kurbo::Cap::Square,
                    })
                    .with_join(kurbo::Join::Miter)
                    .with_miter_limit(miter);
                let st = match &dash {
                    Some((d, off)) => st.with_dashes(*off, d.iter().copied()),
                    None => st,
                };
                Flat::Fill { path: kurbo::stroke(path.elements().iter().copied(), &st, &kurbo::StrokeOpts::default(), tol), color, even_odd: false }
            }
            other => other,
        })
        .collect()
}

/// Points of a polygon or polyline in logical units, repeated points after rounding dropped.
fn logical(pts: &[Point], k: f64, lo: i32, hi: i32) -> Vec<(i32, i32)> {
    let mut v: Vec<(i32, i32)> = Vec::with_capacity(pts.len());
    for p in pts {
        let q = (((p.x * k).round() as i64).clamp(lo as i64, hi as i64) as i32, ((p.y * k).round() as i64).clamp(lo as i64, hi as i64) as i32);
        if v.last() != Some(&q) {
            v.push(q);
        }
    }
    v
}

mod wmf {
    use super::*;

    struct Wmf {
        recs: Vec<u8>,
        max_rec: u32,
        slots: Vec<bool>,
    }

    impl Wmf {
        fn rec(&mut self, func: u16, params: &[u8]) {
            debug_assert!(params.len() % 2 == 0);
            let words = 3 + params.len() as u32 / 2;
            put_u32(&mut self.recs, words);
            put_u16(&mut self.recs, func);
            self.recs.extend_from_slice(params);
            self.max_rec = self.max_rec.max(words);
        }

        fn words(&mut self, func: u16, w: &[i16]) {
            let b: Vec<u8> = w.iter().flat_map(|v| v.to_le_bytes()).collect();
            self.rec(func, &b);
        }

        /// A new object in the lowest free slot of the object table.
        fn create(&mut self, func: u16, params: &[u8]) -> u16 {
            let i = match self.slots.iter().position(|u| !u) {
                Some(i) => i,
                None => {
                    self.slots.push(false);
                    self.slots.len() - 1
                }
            };
            self.slots[i] = true;
            self.rec(func, params);
            i as u16
        }

        fn select(&mut self, i: u16) {
            self.words(0x012D, &[i as i16]);
        }

        fn delete(&mut self, i: u16) {
            self.words(0x01F0, &[i as i16]);
            self.slots[i as usize] = false;
        }
    }

    fn pen(style: u16, width: i16, c: u32) -> Vec<u8> {
        let mut p = vec![];
        put_u16(&mut p, style);
        p.extend_from_slice(&width.to_le_bytes());
        put_u16(&mut p, 0);
        put_u32(&mut p, c);
        p
    }

    fn brush(style: u16, c: u32) -> Vec<u8> {
        let mut p = vec![];
        put_u16(&mut p, style);
        put_u32(&mut p, c);
        put_u16(&mut p, 0);
        p
    }

    fn points(o: &mut Vec<u8>, pts: &[(i32, i32)]) {
        for (x, y) in pts {
            o.extend_from_slice(&(*x as i16).to_le_bytes());
            o.extend_from_slice(&(*y as i16).to_le_bytes());
        }
    }

    /// At most this many points a polygon or polyline (their counts are 16-bit).
    const MAX_POINTS: usize = 32000;

    /// A polygon with too many points for a record thinned out (every n-th point kept).
    fn thin(p: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
        if p.len() <= MAX_POINTS {
            return p;
        }
        let step = p.len().div_ceil(MAX_POINTS);
        p.into_iter().step_by(step).collect()
    }

    pub(super) fn write(sc: &Scene, opts: &VecOptions) -> Result<Vec<u8>, String> {
        let (upi, k) = metafile_scale(sc, opts.metafile_units_per_inch, 32000.0);
        // What reaches far off the page is cut where 16-bit coordinates end (any two points of the
        // area kept are less than 32000 units apart).
        let reach = ((32000.0 / k - sc.w.max(sc.h)) / 2.0).max(0.0);
        let items = clip_items_to(metafile_items(sc, opts), sc.page_rect().inflate(reach, reach));
        let tol = opts.tolerance.max(0.01);
        let flat = metafile_steps(flat_items(&items, tol, &|_, _, _| false), tol);
        let (w, h) = ((sc.w * k).round() as i16, (sc.h * k).round() as i16);
        let mut m = Wmf { recs: vec![], max_rec: 0, slots: vec![] };
        m.words(0x0103, &[8]); // SETMAPMODE: anisotropic
        m.words(0x020B, &[0, 0]); // SETWINDOWORG (y, x)
        m.words(0x020C, &[h, w]); // SETWINDOWEXT (y, x)
        m.words(0x0102, &[1]); // SETBKMODE: transparent
        let null_pen = m.create(0x02FA, &pen(5, 0, 0));
        let null_brush = m.create(0x02FC, &brush(1, 0));
        let mut fill_mode = 0i16;
        let mut stack: Vec<&Flat> = flat.iter().rev().collect();
        while let Some(f) = stack.pop() {
            match f {
                Flat::Group(v) => stack.extend(v.iter().rev()),
                Flat::Fill { path, color, even_odd } => {
                    let polys: Vec<Vec<(i32, i32)>> = polygons(path, tol).iter().map(|p| thin(logical(p, k, -32767, 32767))).filter(|p| p.len() > 2).collect();
                    if polys.is_empty() {
                        continue;
                    }
                    let mode = if *even_odd { 1 } else { 2 };
                    if mode != fill_mode {
                        m.words(0x0106, &[mode]);
                        fill_mode = mode;
                    }
                    let b = m.create(0x02FC, &brush(0, colorref(*color)));
                    m.select(b);
                    m.select(null_pen);
                    let mut p = vec![];
                    if polys.len() == 1 {
                        put_u16(&mut p, polys[0].len() as u16);
                        points(&mut p, &polys[0]);
                        m.rec(0x0324, &p);
                    } else {
                        put_u16(&mut p, polys.len() as u16);
                        for q in &polys {
                            put_u16(&mut p, q.len() as u16);
                        }
                        for q in &polys {
                            points(&mut p, q);
                        }
                        m.rec(0x0538, &p);
                    }
                    m.select(null_brush);
                    m.delete(b);
                }
                Flat::Line { path, color, width, cap, join, .. } => {
                    let lines = polylines(path, tol);
                    if lines.is_empty() {
                        continue;
                    }
                    let wl = (width * k).round().clamp(1.0, 32767.0) as i16;
                    let style = gdi_cap_join(*cap, *join) as u16;
                    let pn = m.create(0x02FA, &pen(style, wl, colorref(*color)));
                    m.select(pn);
                    m.select(null_brush);
                    for (pts, closed) in &lines {
                        let mut q = logical(pts, k, -32767, 32767);
                        if *closed && q.len() > 2 && q.len() <= MAX_POINTS {
                            // A closed one as a polygon (no fill with the null brush) so its
                            // start gets a join too.
                            let mut p = vec![];
                            put_u16(&mut p, q.len() as u16);
                            points(&mut p, &q);
                            m.rec(0x0324, &p);
                            continue;
                        }
                        if *closed && q.len() > 2 {
                            q.push(q[0]);
                        }
                        // Long lines in pieces that meet.
                        let mut start = 0;
                        while start + 1 < q.len() {
                            let end = (start + MAX_POINTS).min(q.len());
                            let mut p = vec![];
                            put_u16(&mut p, (end - start) as u16);
                            points(&mut p, &q[start..end]);
                            m.rec(0x0325, &p);
                            start = end - 1;
                        }
                    }
                    m.select(null_pen);
                    m.delete(pn);
                }
                Flat::Picture { px, xf } => {
                    if !opts.metafile_pictures {
                        continue;
                    }
                    let r = xf.transform_rect_bbox(Rect::new(0.0, 0.0, px.width() as f64, px.height() as f64));
                    let c = |v: f64| (v * k).round().clamp(-32767.0, 32767.0) as i32;
                    let (x0, y0, x1, y1) = (c(r.x0), c(r.y0), c(r.x1), c(r.y1));
                    if x1 <= x0 || y1 <= y0 || x1 - x0 > 32767 || y1 - y0 > 32767 || px.width() > 32767 || px.height() > 32767 {
                        continue;
                    }
                    let (x0, y0, x1, y1) = (x0 as i16, y0 as i16, x1 as i16, y1 as i16);
                    let (head, bits) = dib24(px);
                    let mut p = vec![];
                    put_u32(&mut p, 0x00CC_0020); // SRCCOPY
                    put_u16(&mut p, 0); // DIB_RGB_COLORS
                    for v in [px.height() as i16, px.width() as i16, 0, 0, y1 - y0, x1 - x0, y0, x0] {
                        p.extend_from_slice(&v.to_le_bytes());
                    }
                    p.extend_from_slice(&head);
                    p.extend_from_slice(&bits);
                    if p.len() % 2 == 1 {
                        p.push(0);
                    }
                    m.rec(0x0F43, &p);
                }
            }
        }
        m.delete(null_brush);
        m.delete(null_pen);
        m.rec(0x0000, &[]); // EOF
        // The placeable header, then the metafile header.
        let mut o = Vec::with_capacity(40 + m.recs.len());
        put_u32(&mut o, 0x9AC6_CDD7);
        put_u16(&mut o, 0);
        for v in [0i16, 0, w, h] {
            o.extend_from_slice(&v.to_le_bytes());
        }
        put_u16(&mut o, upi as u16);
        put_u32(&mut o, 0);
        let sum = o.chunks(2).fold(0u16, |a, c| a ^ u16::from_le_bytes([c[0], c[1]]));
        put_u16(&mut o, sum);
        put_u16(&mut o, 1); // memory metafile
        put_u16(&mut o, 9); // header words
        put_u16(&mut o, 0x0300);
        put_u32(&mut o, 9 + m.recs.len() as u32 / 2);
        put_u16(&mut o, m.slots.len() as u16);
        put_u32(&mut o, m.max_rec);
        put_u16(&mut o, 0);
        o.extend_from_slice(&m.recs);
        Ok(o)
    }
}

mod emf {
    use super::*;

    struct Emf {
        recs: Vec<u8>,
        count: u32,
        handles: Vec<bool>,
    }

    const NULL_BRUSH: u32 = 0x8000_0005;
    const NULL_PEN: u32 = 0x8000_0008;

    impl Emf {
        fn rec(&mut self, ty: u32, body: &[u8]) {
            debug_assert!(body.len() % 4 == 0);
            put_u32(&mut self.recs, ty);
            put_u32(&mut self.recs, 8 + body.len() as u32);
            self.recs.extend_from_slice(body);
            self.count += 1;
        }

        fn ints(&mut self, ty: u32, v: &[i32]) {
            let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.rec(ty, &b);
        }

        /// A free handle (index 0 is the metafile's own).
        fn handle(&mut self) -> u32 {
            let i = match self.handles.iter().skip(1).position(|u| !u) {
                Some(i) => i + 1,
                None => {
                    self.handles.push(false);
                    self.handles.len() - 1
                }
            };
            self.handles[i] = true;
            i as u32
        }

        fn select(&mut self, ih: u32) {
            self.ints(37, &[ih as i32]);
        }

        fn delete(&mut self, ih: u32) {
            self.ints(40, &[ih as i32]);
            self.handles[ih as usize] = false;
        }
    }

    fn bounds(pts: &[(i32, i32)]) -> [i32; 4] {
        let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for &(x, y) in pts {
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        if pts.is_empty() {
            [0; 4]
        } else {
            b
        }
    }

    fn put_points(o: &mut Vec<u8>, pts: &[(i32, i32)]) {
        for (x, y) in pts {
            put_i32(o, *x);
            put_i32(o, *y);
        }
    }

    /// A path as path records (MOVETOEX, POLYLINETO, POLYBEZIERTO, CLOSEFIGURE) between
    /// BEGINPATH and ENDPATH; the points it went through.
    fn path_records(e: &mut Emf, path: &BezPath, k: f64) -> Vec<(i32, i32)> {
        let q = |p: Point| ((p.x * k).round() as i32, (p.y * k).round() as i32);
        let mut all = vec![];
        let mut run: Vec<(i32, i32)> = vec![];
        let mut run_curves = false;
        let flush = |e: &mut Emf, run: &mut Vec<(i32, i32)>, curves: bool| {
            if run.is_empty() {
                return;
            }
            let mut b = vec![];
            for v in bounds(run) {
                put_i32(&mut b, v);
            }
            put_u32(&mut b, run.len() as u32);
            put_points(&mut b, run);
            e.rec(if curves { 5 } else { 6 }, &b);
            run.clear();
        };
        e.rec(59, &[]); // BEGINPATH
        let mut last = Point::ZERO;
        for el in path.elements() {
            match *el {
                PathEl::MoveTo(a) => {
                    flush(e, &mut run, run_curves);
                    let p = q(a);
                    e.ints(27, &[p.0, p.1]);
                    all.push(p);
                    last = a;
                }
                PathEl::LineTo(a) => {
                    if run_curves {
                        flush(e, &mut run, true);
                    }
                    run_curves = false;
                    run.push(q(a));
                    all.push(q(a));
                    last = a;
                }
                PathEl::QuadTo(c, a) => {
                    if !run_curves {
                        flush(e, &mut run, false);
                    }
                    run_curves = true;
                    let (c1, c2) = (last + (c - last) * (2.0 / 3.0), a + (c - a) * (2.0 / 3.0));
                    run.extend([q(c1), q(c2), q(a)]);
                    all.extend([q(c1), q(c2), q(a)]);
                    last = a;
                }
                PathEl::CurveTo(c1, c2, a) => {
                    if !run_curves {
                        flush(e, &mut run, false);
                    }
                    run_curves = true;
                    run.extend([q(c1), q(c2), q(a)]);
                    all.extend([q(c1), q(c2), q(a)]);
                    last = a;
                }
                PathEl::ClosePath => {
                    flush(e, &mut run, run_curves);
                    e.rec(61, &[]); // CLOSEFIGURE
                }
            }
        }
        flush(e, &mut run, run_curves);
        e.rec(60, &[]); // ENDPATH
        all
    }

    pub(super) fn write(sc: &Scene, opts: &VecOptions) -> Result<Vec<u8>, String> {
        let items = metafile_items(sc, opts);
        let tol = opts.tolerance.max(0.01);
        let flat = metafile_steps(flat_items(&items, tol, &|_, _, _| false), tol);
        let (upi, k) = metafile_scale(sc, opts.metafile_units_per_inch, 1.0e9);
        let (w, h) = ((sc.w * k).round() as i32, (sc.h * k).round() as i32);
        let beziers = opts.emf_beziers;
        let mut e = Emf { recs: vec![], count: 0, handles: vec![true] };
        e.ints(17, &[8]); // SETMAPMODE: anisotropic
        e.ints(10, &[0, 0]); // SETWINDOWORGEX
        e.ints(9, &[w, h]); // SETWINDOWEXTEX
        e.ints(12, &[0, 0]); // SETVIEWPORTORGEX
        e.ints(11, &[w, h]); // SETVIEWPORTEXTEX (the reference device has upi pixels an inch)
        e.ints(18, &[1]); // SETBKMODE: transparent
        let mut fill_mode = 0;
        let mut miter = 0;
        let mut stack: Vec<&Flat> = flat.iter().rev().collect();
        while let Some(f) = stack.pop() {
            match f {
                Flat::Group(v) => stack.extend(v.iter().rev()),
                Flat::Fill { path, color, even_odd } => {
                    let mode = if *even_odd { 1 } else { 2 };
                    if mode != fill_mode {
                        e.ints(19, &[mode]);
                        fill_mode = mode;
                    }
                    let polys: Vec<Vec<(i32, i32)>> = if beziers { vec![] } else { polygons(path, tol).iter().map(|p| logical(p, k, i32::MIN / 2, i32::MAX / 2)).filter(|p| p.len() > 2).collect() };
                    if !beziers && polys.is_empty() {
                        continue;
                    }
                    let ih = e.handle();
                    e.ints(39, &[ih as i32, 0, colorref(*color) as i32, 0]); // CREATEBRUSHINDIRECT
                    e.select(ih);
                    e.select(NULL_PEN);
                    if beziers {
                        let pts = path_records(&mut e, path, k);
                        e.ints(62, &bounds(&pts)); // FILLPATH
                    } else {
                        let all: Vec<(i32, i32)> = polys.iter().flatten().copied().collect();
                        let mut b = vec![];
                        for v in bounds(&all) {
                            put_i32(&mut b, v);
                        }
                        put_u32(&mut b, polys.len() as u32);
                        put_u32(&mut b, all.len() as u32);
                        for p in &polys {
                            put_u32(&mut b, p.len() as u32);
                        }
                        put_points(&mut b, &all);
                        e.rec(8, &b); // POLYPOLYGON
                    }
                    e.select(NULL_BRUSH);
                    e.delete(ih);
                }
                Flat::Line { path, color, width, cap, join, miter: ml, .. } => {
                    let ih = e.handle();
                    let wl = ((width * k).round() as i32).max(1);
                    // EXTCREATEPEN: geometric solid pen with its caps and joins.
                    e.ints(95, &[ih as i32, 0, 0, 0, 0, (0x0001_0000 | gdi_cap_join(*cap, *join)) as i32, wl, 0, colorref(*color) as i32, 0, 0]);
                    if *join == Join::Miter {
                        let m = (ml.round() as i32).max(1);
                        if m != miter {
                            e.ints(58, &[m]); // SETMITERLIMIT
                            miter = m;
                        }
                    }
                    e.select(ih);
                    e.select(NULL_BRUSH);
                    if beziers {
                        let pts = path_records(&mut e, path, k);
                        let mut b = bounds(&pts);
                        b = [b[0] - wl, b[1] - wl, b[2] + wl, b[3] + wl];
                        e.ints(64, &b); // STROKEPATH
                    } else {
                        for (pts, closed) in polylines(path, tol) {
                            let q = logical(&pts, k, i32::MIN / 2, i32::MAX / 2);
                            if q.len() < 2 {
                                continue;
                            }
                            let mut b = vec![];
                            for v in bounds(&q) {
                                put_i32(&mut b, v);
                            }
                            put_u32(&mut b, q.len() as u32);
                            put_points(&mut b, &q);
                            e.rec(if closed && q.len() > 2 { 3 } else { 4 }, &b); // POLYGON / POLYLINE
                        }
                    }
                    e.select(NULL_PEN);
                    e.delete(ih);
                }
                Flat::Picture { px, xf } => {
                    if !opts.metafile_pictures {
                        continue;
                    }
                    let r = xf.transform_rect_bbox(Rect::new(0.0, 0.0, px.width() as f64, px.height() as f64));
                    let (x0, y0, x1, y1) = ((r.x0 * k).round() as i32, (r.y0 * k).round() as i32, (r.x1 * k).round() as i32, (r.y1 * k).round() as i32);
                    if x1 <= x0 || y1 <= y0 {
                        continue;
                    }
                    let (head, bits) = dib24(px);
                    let mut b = vec![];
                    for v in [x0, y0, x1, y1, x0, y0, 0, 0, px.width() as i32, px.height() as i32, 80, head.len() as i32, 80 + head.len() as i32, bits.len() as i32, 0, 0x00CC_0020, x1 - x0, y1 - y0] {
                        put_i32(&mut b, v);
                    }
                    b.extend_from_slice(&head);
                    b.extend_from_slice(&bits);
                    e.rec(81, &b); // STRETCHDIBITS
                }
            }
        }
        e.ints(14, &[0, 16, 20]); // EOF
        // The header, with its description.
        let desc: Vec<u16> = format!("PressCraft\0{}\0\0", sc.title).encode_utf16().collect();
        let mut desc_bytes: Vec<u8> = desc.iter().flat_map(|c| c.to_le_bytes()).collect();
        while desc_bytes.len() % 4 != 0 {
            desc_bytes.push(0);
        }
        let head_size = 108 + desc_bytes.len() as u32;
        let total = head_size + e.recs.len() as u32;
        let mm = |v: f64| v / 72.0 * 25.4;
        // The reference device: 10-inch squares, `upi` pixels an inch, as many as the page needs.
        let tens = (sc.w.max(sc.h) / 720.0).ceil().max(1.0);
        let dev_px = (tens * 10.0 * upi).round() as i32;
        let dev_mm = (tens * 254.0).round() as i32;
        let mut o = Vec::with_capacity(total as usize);
        put_u32(&mut o, 1);
        put_u32(&mut o, head_size);
        for v in [0, 0, w.max(1) - 1, h.max(1) - 1] {
            put_i32(&mut o, v); // bounds (device units, inclusive)
        }
        for v in [0, 0, (mm(sc.w) * 100.0).round() as i32 - 1, (mm(sc.h) * 100.0).round() as i32 - 1] {
            put_i32(&mut o, v); // frame (0.01 mm, inclusive)
        }
        put_u32(&mut o, 0x464D_4520);
        put_u32(&mut o, 0x0001_0000);
        put_u32(&mut o, total);
        put_u32(&mut o, e.count + 1);
        put_u16(&mut o, e.handles.len() as u16);
        put_u16(&mut o, 0);
        put_u32(&mut o, desc.len() as u32);
        put_u32(&mut o, 108);
        put_u32(&mut o, 0);
        put_i32(&mut o, dev_px);
        put_i32(&mut o, dev_px);
        put_i32(&mut o, dev_mm);
        put_i32(&mut o, dev_mm);
        put_u32(&mut o, 0);
        put_u32(&mut o, 0);
        put_u32(&mut o, 0);
        put_i32(&mut o, dev_mm * 1000);
        put_i32(&mut o, dev_mm * 1000);
        o.extend_from_slice(&desc_bytes);
        o.extend_from_slice(&e.recs);
        Ok(o)
    }
}

// @@WRITERS@@
mod cdr;
mod cmx;
// =============================================================================================
// Line formats (DXF, PLT): outlines and centre lines

/// A path's lines for formats that draw lines only: the stroke's centre line (dashes cut into
/// pieces) in the stroke's colour, or, for a fill without a stroke, the outline in the fill's
/// colour. Clips cut the lines. `None` when nothing is left.
struct LineItem<'a> {
    item: &'a PathItem,
    /// The lines to draw (page space), with the colour and the stroke width (0: an outline).
    path: BezPath,
    color: Rgb,
    width: f64,
    /// The active clips (the lines must be cut by hand).
    clips: Vec<Arc<ClipShape>>,
}

/// Every page item with its transparency put over white (line formats keep no pictures).
fn line_items(sc: &Scene) -> Vec<Item> {
    let mut v = vec![];
    flatten(sc.items.clone(), 1.0, Caps::default(), &mut v);
    v
}

fn line_item(p: &PathItem) -> Option<LineItem<'_>> {
    if p.path.elements().is_empty() {
        return None;
    }
    let clips = active_clips(&p.clips, path_bounds(p));
    if let Some(s) = &p.stroke {
        return Some(LineItem { item: p, path: s.dashed(&p.path), color: s.paint.main_color(), width: s.page_width_max(), clips });
    }
    let f = p.fill.as_ref()?;
    Some(LineItem { item: p, path: p.path.clone(), color: f.paint.main_color(), width: 0.0, clips })
}

mod dxf {
    use super::*;

    /// The AutoCAD colour index palette (1–255).
    pub(super) fn aci_rgb(i: u8) -> [u8; 3] {
        const BASE: [[u8; 3]; 10] = [[0, 0, 0], [255, 0, 0], [255, 255, 0], [0, 255, 0], [0, 255, 255], [0, 0, 255], [255, 0, 255], [255, 255, 255], [128, 128, 128], [192, 192, 192]];
        const GREYS: [u8; 6] = [51, 80, 105, 130, 190, 255];
        match i {
            0..=9 => BASE[i as usize],
            250..=255 => [GREYS[(i - 250) as usize]; 3],
            _ => {
                let n = (i - 10) as usize;
                let (hue, v) = (n / 10, n % 10);
                // The hue at full value: 24 steps of 15°.
                let h = hue as f64 * 15.0 / 60.0;
                let f = |k: f64| -> f64 {
                    let x = (h + k) % 6.0;
                    1.0 - (x.min(4.0 - x).clamp(0.0, 1.0))
                };
                let full = [f(5.0), f(3.0), f(1.0)].map(|c| c * 255.0);
                let level = [1.0, 0.65, 0.5, 0.3, 0.15][v / 2];
                let tint = v % 2 == 1;
                full.map(|c| {
                    let c = if tint { c + (255.0 - c) / 2.0 } else { c };
                    (c * level).floor() as u8
                })
            }
        }
    }

    /// The nearest AutoCAD colour index (black and near-black: 7, drawn black on paper).
    pub(super) fn nearest_aci(c: Rgb) -> u8 {
        let [r, g, b] = rgb8(c);
        if r.max(g).max(b) < 40 {
            return 7;
        }
        let mut best = (u32::MAX, 7u8);
        for i in 1..=255u8 {
            if i == 7 {
                continue;
            }
            let [pr, pg, pb] = aci_rgb(i);
            let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2) as u32;
            let dist = 2 * d(r, pr) + 4 * d(g, pg) + 3 * d(b, pb);
            if dist < best.0 {
                best = (dist, i);
            }
        }
        best.1
    }

    /// AutoCAD's lineweights (hundredths of a millimetre).
    const WEIGHTS: [i32; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

    fn lineweight(width_pt: f64) -> i32 {
        let w = width_pt / 72.0 * 2540.0;
        *WEIGHTS.iter().min_by(|a, b| ((**a as f64) - w).abs().total_cmp(&((**b as f64) - w).abs())).unwrap()
    }

    struct Dxf {
        o: Vec<u8>,
        next: u32,
        r12: bool,
        true_color: bool,
    }

    /// Handles of the fixed objects (the rest are numbered from FIRST).
    const H_VPORT_T: u32 = 0x8;
    const H_LTYPE_T: u32 = 0x5;
    const H_LAYER_T: u32 = 0x2;
    const H_STYLE_T: u32 = 0x3;
    const H_VIEW_T: u32 = 0x6;
    const H_UCS_T: u32 = 0x7;
    const H_APPID_T: u32 = 0x9;
    const H_DIMSTYLE_T: u32 = 0xA;
    const H_BR_T: u32 = 0x1;
    const H_ROOT: u32 = 0xC;
    const H_GROUPS: u32 = 0xD;
    const H_PSN: u32 = 0xE;
    const H_PLACEHOLDER: u32 = 0xF;
    const H_LAYOUTS: u32 = 0x1A;
    const H_BR_PAPER: u32 = 0x1B;
    const H_BLOCK_PAPER: u32 = 0x1C;
    const H_ENDBLK_PAPER: u32 = 0x1D;
    const H_LAYOUT1: u32 = 0x1E;
    const H_BR_MODEL: u32 = 0x1F;
    const H_BLOCK_MODEL: u32 = 0x20;
    const H_ENDBLK_MODEL: u32 = 0x21;
    const H_LAYOUT_MODEL: u32 = 0x22;
    const H_VPORT_ACTIVE: u32 = 0x29;
    const H_LT_BYBLOCK: u32 = 0x14;
    const H_LT_BYLAYER: u32 = 0x15;
    const H_LT_CONT: u32 = 0x16;
    const H_STYLE_STD: u32 = 0x11;
    const H_APPID_ACAD: u32 = 0x12;
    const H_DIMSTYLE_STD: u32 = 0x27;
    const FIRST: u32 = 0x30;

    impl Dxf {
        fn pair(&mut self, code: i32, value: &str) {
            let _ = writeln!(Bytes(&mut self.o), "{code:>3}");
            self.o.extend_from_slice(&ansi(value));
            self.o.push(b'\n');
        }

        fn real(&mut self, code: i32, v: f64) {
            let s = num(v, 6);
            let s = if s.contains('.') { s } else { format!("{s}.0") };
            self.pair(code, &s);
        }

        fn int(&mut self, code: i32, v: i64) {
            self.pair(code, &v.to_string());
        }

        fn hex(&mut self, code: i32, h: u32) {
            self.pair(code, &format!("{h:X}"));
        }

        fn handle(&mut self) -> u32 {
            self.next += 1;
            self.next - 1
        }

        /// The start of an entity in model space.
        fn entity(&mut self, kind: &str, layer: &str, aci: u8, rgb: u32, weight: Option<i32>) {
            self.pair(0, kind);
            if !self.r12 {
                let h = self.handle();
                self.hex(5, h);
                self.hex(330, H_BR_MODEL);
                self.pair(100, "AcDbEntity");
            }
            self.pair(8, layer);
            self.int(62, aci as i64);
            if !self.r12 {
                if self.true_color {
                    self.int(420, rgb as i64);
                }
                if let Some(w) = weight {
                    self.int(370, w as i64);
                }
            }
        }

        fn table(&mut self, name: &str, h: u32, count: usize) {
            self.pair(0, "TABLE");
            self.pair(2, name);
            if !self.r12 {
                self.hex(5, h);
                self.hex(330, 0);
                self.pair(100, "AcDbSymbolTable");
            }
            self.int(70, count as i64);
        }

        fn record(&mut self, kind: &str, h: u32, table: u32, sub: &str) {
            self.pair(0, kind);
            if !self.r12 {
                self.hex(if kind == "DIMSTYLE" { 105 } else { 5 }, h);
                self.hex(330, table);
                self.pair(100, "AcDbSymbolTableRecord");
                self.pair(100, sub);
            }
        }
    }

    /// `write!` into a byte vector.
    struct Bytes<'a>(&'a mut Vec<u8>);

    impl std::fmt::Write for Bytes<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.extend_from_slice(s.as_bytes());
            Ok(())
        }
    }

    /// Text in the drawing's code page (ANSI 1252); other characters as \U+XXXX.
    fn ansi(s: &str) -> Vec<u8> {
        let mut o = vec![];
        for ch in s.chars() {
            let c = ch as u32;
            if c < 0x80 || (0xA0..=0xFF).contains(&c) {
                o.push(c as u8);
            } else {
                o.extend_from_slice(format!("\\U+{c:04X}").as_bytes());
            }
        }
        o
    }

    /// A layer name the version takes: R12 only letters, digits, `$`, `-` and `_` (upper case,
    /// accents dropped); later ones anything but `<>/\":;?*|=,` and back quotes.
    fn layer_name(s: &str, r12: bool) -> String {
        let plain = |c: char| -> char {
            match c {
                'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
                'é' | 'è' | 'ë' | 'ê' => 'e',
                'í' | 'ì' | 'ï' | 'î' => 'i',
                'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
                'ú' | 'ù' | 'ü' | 'û' => 'u',
                'ñ' => 'n',
                'ç' => 'c',
                'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'A',
                'É' | 'È' | 'Ë' | 'Ê' => 'E',
                'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
                'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'O',
                'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
                'Ñ' => 'N',
                'Ç' => 'C',
                other => other,
            }
        };
        let out: String = if r12 {
            s.chars().map(plain).map(|c| if c.is_ascii_alphanumeric() || "$-_".contains(c) { c.to_ascii_uppercase() } else { '_' }).take(31).collect()
        } else {
            s.chars().map(|c| if "<>/\\\":;?*|=,`".contains(c) || c.is_control() { '_' } else { c }).take(255).collect()
        };
        let out = out.trim().to_string();
        if out.is_empty() {
            "_".into()
        } else {
            out
        }
    }

    pub(super) fn write(sc: &Scene, opts: &VecOptions) -> Result<Vec<u8>, String> {
        let r12 = opts.dxf_version == DxfVersion::R12;
        let k = match opts.dxf_units {
            DxfUnits::Mm => 25.4 / 72.0,
            DxfUnits::In => 1.0 / 72.0,
            DxfUnits::Pt => 1.0,
        };
        let tol = opts.tolerance.max(0.01);
        let h = sc.h;
        let pt = move |p: Point| (p.x * k, (h - p.y) * k);
        // Layers: "0" for the unnamed rest, then the named top-level groups.
        let mut names: Vec<String> = vec!["0".into()];
        if opts.dxf_layers {
            for n in &sc.layers[1..] {
                let mut name = layer_name(n, r12);
                let base = name.clone();
                let mut i = 2;
                while names.iter().any(|m| m.eq_ignore_ascii_case(&name)) {
                    name = format!("{base}_{i}");
                    i += 1;
                }
                names.push(name);
            }
        }
        let layer_of = |l: usize| -> &str { if opts.dxf_layers { &names[l.min(names.len() - 1)] } else { "0" } };
        let items = line_items(sc);
        let mut d = Dxf { o: vec![], next: FIRST, r12, true_color: opts.dxf_true_color && opts.dxf_version == DxfVersion::R2004 };
        let layer_handles: Vec<u32> = (0..names.len()).map(|_| d.handle()).collect();
        // The entities first (their handles are known when the header is written).
        let mut ents = std::mem::take(&mut d.o);
        let mut ext = Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for it in leaves(&items) {
            let Item::Path(p) = it else { continue };
            let Some(li) = line_item(p) else { continue };
            let layer = layer_of(p.layer).to_string();
            let aci = nearest_aci(li.color);
            let [r, g, b] = rgb8(li.color);
            let rgb = (r as u32) << 16 | (g as u32) << 8 | b as u32;
            let weight = Some(if li.width > 0.0 { lineweight(li.width) } else { 0 });
            std::mem::swap(&mut d.o, &mut ents);
            // Solid fills (R2000 and later) under the lines.
            if !r12 && opts.dxf_fills {
                if let Some(f) = &li.item.fill {
                    let polys = polygons(&li.item.path, tol);
                    let area = if li.clips.is_empty() { simple_area(&polys, f.even_odd) } else { clip_area(&polys, f.even_odd, &li.clips, tol) };
                    if !area.is_empty() {
                        let c = f.paint.main_color();
                        let [fr, fg, fb] = rgb8(c);
                        d.entity("HATCH", &layer, nearest_aci(c), (fr as u32) << 16 | (fg as u32) << 8 | fb as u32, None);
                        d.pair(100, "AcDbHatch");
                        for (code, v) in [(10, 0.0), (20, 0.0), (30, 0.0), (210, 0.0), (220, 0.0), (230, 1.0)] {
                            d.real(code, v);
                        }
                        d.pair(2, "SOLID");
                        d.int(70, 1);
                        d.int(71, 0);
                        d.int(91, area.len() as i64);
                        for poly in &area {
                            d.int(92, 2);
                            d.int(72, 0);
                            d.int(73, 1);
                            d.int(93, poly.len() as i64);
                            for q in poly {
                                let (x, y) = pt(*q);
                                d.real(10, x);
                                d.real(20, y);
                            }
                            d.int(97, 0);
                        }
                        d.int(75, 0);
                        d.int(76, 1);
                        d.int(98, 0);
                    }
                }
            }
            // The lines: exact curves as splines when asked and nothing cuts them.
            let emit_poly = |d: &mut Dxf, ext: &mut Rect, pts: &[Point], closed: bool| {
                if pts.len() < 2 {
                    return;
                }
                for q in pts {
                    let (x, y) = pt(*q);
                    *ext = ext.union(Rect::new(x, y, x, y));
                }
                if r12 {
                    d.entity("POLYLINE", &layer, aci, rgb, None);
                    d.int(66, 1);
                    d.real(10, 0.0);
                    d.real(20, 0.0);
                    d.real(30, 0.0);
                    d.int(70, if closed { 1 } else { 0 });
                    for q in pts {
                        let (x, y) = pt(*q);
                        d.pair(0, "VERTEX");
                        d.pair(8, &layer);
                        d.real(10, x);
                        d.real(20, y);
                        d.real(30, 0.0);
                    }
                    d.pair(0, "SEQEND");
                    d.pair(8, &layer);
                } else {
                    d.entity("LWPOLYLINE", &layer, aci, rgb, weight);
                    d.pair(100, "AcDbPolyline");
                    d.int(90, pts.len() as i64);
                    d.int(70, if closed { 1 } else { 0 });
                    d.real(43, 0.0);
                    for q in pts {
                        let (x, y) = pt(*q);
                        d.real(10, x);
                        d.real(20, y);
                    }
                }
            };
            // A fill's outline is closed, as the fill shows it, even where its path is open.
            let outline = li.width == 0.0;
            if !li.clips.is_empty() {
                let subs: Vec<(Vec<Point>, bool)> = polylines(&li.path, tol).into_iter().map(|(l, c)| (l.clone(), c || (outline && l.len() > 2))).collect();
                for l in clip_lines(subs, &li.clips, tol) {
                    emit_poly(&mut d, &mut ext, &l, false);
                }
            } else if !r12 && opts.dxf_splines {
                for (mut sub, mut closed) in subpaths(&li.path) {
                    if outline && !closed && (sub.len() > 1 || matches!(sub[0], Seg::Curve(..))) {
                        let (s, e) = (sub_start(&sub), sub[sub.len() - 1].end());
                        if s.distance(e) > 1e-9 {
                            sub.push(Seg::Line(e, s));
                        }
                        closed = true;
                    }
                    let curved = sub.iter().any(|s| matches!(s, Seg::Curve(..)));
                    if !curved {
                        let mut pts: Vec<Point> = vec![sub_start(&sub)];
                        pts.extend(sub.iter().map(|s| s.end()));
                        if closed && pts.len() > 2 && pts[0].distance(*pts.last().unwrap()) < 1e-9 {
                            pts.pop();
                        }
                        emit_poly(&mut d, &mut ext, &pts, closed);
                        continue;
                    }
                    // One cubic B-spline through every piece: knots of multiplicity 3.
                    let mut ctrl: Vec<Point> = vec![sub_start(&sub)];
                    for s in &sub {
                        match *s {
                            Seg::Line(a, b) => ctrl.extend([a + (b - a) / 3.0, a + (b - a) * (2.0 / 3.0), b]),
                            Seg::Curve(_, c1, c2, b) => ctrl.extend([c1, c2, b]),
                        }
                    }
                    for q in &ctrl {
                        let (x, y) = pt(*q);
                        ext = ext.union(Rect::new(x, y, x, y));
                    }
                    let n = sub.len();
                    let mut knots = vec![0.0; 4];
                    for i in 1..n {
                        knots.extend([i as f64; 3]);
                    }
                    knots.extend([n as f64; 4]);
                    d.entity("SPLINE", &layer, aci, rgb, weight);
                    d.pair(100, "AcDbSpline");
                    d.real(210, 0.0);
                    d.real(220, 0.0);
                    d.real(230, 1.0);
                    d.int(70, 8);
                    d.int(71, 3);
                    d.int(72, knots.len() as i64);
                    d.int(73, ctrl.len() as i64);
                    d.int(74, 0);
                    d.real(42, 1e-10);
                    d.real(43, 1e-10);
                    for kn in &knots {
                        d.real(40, *kn);
                    }
                    for q in &ctrl {
                        let (x, y) = pt(*q);
                        d.real(10, x);
                        d.real(20, y);
                        d.real(30, 0.0);
                    }
                }
            } else {
                for (pts, closed) in polylines(&li.path, tol) {
                    let closed = closed || (outline && pts.len() > 2);
                    emit_poly(&mut d, &mut ext, &pts, closed);
                }
            }
            std::mem::swap(&mut d.o, &mut ents);
        }
        if ext.x0 > ext.x1 {
            ext = Rect::new(0.0, 0.0, sc.w * k, sc.h * k);
        }
        let (pw, ph) = (sc.w * k, sc.h * k);
        // HEADER
        d.pair(0, "SECTION");
        d.pair(2, "HEADER");
        d.pair(9, "$ACADVER");
        d.pair(1, match opts.dxf_version {
            DxfVersion::R12 => "AC1009",
            DxfVersion::R2000 => "AC1015",
            DxfVersion::R2004 => "AC1018",
        });
        if !r12 {
            // Every handle is given by now: the next one free.
            d.pair(9, "$HANDSEED");
            d.hex(5, d.next);
            d.pair(9, "$DWGCODEPAGE");
            d.pair(3, "ANSI_1252");
        }
        d.pair(9, "$INSBASE");
        d.real(10, 0.0);
        d.real(20, 0.0);
        d.real(30, 0.0);
        d.pair(9, "$EXTMIN");
        d.real(10, ext.x0);
        d.real(20, ext.y0);
        d.real(30, 0.0);
        d.pair(9, "$EXTMAX");
        d.real(10, ext.x1);
        d.real(20, ext.y1);
        d.real(30, 0.0);
        d.pair(9, "$LIMMIN");
        d.real(10, 0.0);
        d.real(20, 0.0);
        d.pair(9, "$LIMMAX");
        d.real(10, pw);
        d.real(20, ph);
        if !r12 {
            d.pair(9, "$INSUNITS");
            d.int(70, match opts.dxf_units {
                DxfUnits::Mm => 4,
                DxfUnits::In => 1,
                DxfUnits::Pt => 0,
            });
            d.pair(9, "$MEASUREMENT");
            d.int(70, if opts.dxf_units == DxfUnits::Mm { 1 } else { 0 });
            d.pair(9, "$LWDISPLAY");
            d.int(290, 1);
        }
        d.pair(0, "ENDSEC");
        if !r12 {
            d.pair(0, "SECTION");
            d.pair(2, "CLASSES");
            d.pair(0, "ENDSEC");
        }
        // TABLES
        d.pair(0, "SECTION");
        d.pair(2, "TABLES");
        d.table("VPORT", H_VPORT_T, 1);
        d.record("VPORT", H_VPORT_ACTIVE, H_VPORT_T, "AcDbViewportTableRecord");
        d.pair(2, "*ACTIVE");
        d.int(70, 0);
        // The view the drawing opens with: the page.
        for (code, v) in [(10, 0.0), (20, 0.0), (11, 1.0), (21, 1.0), (12, pw / 2.0), (22, ph / 2.0), (13, 0.0), (23, 0.0), (14, 10.0), (24, 10.0), (15, 10.0), (25, 10.0), (16, 0.0), (26, 0.0), (36, 1.0), (17, 0.0), (27, 0.0), (37, 0.0)] {
            d.real(code, v);
        }
        d.real(40, ph.max(1e-6));
        d.real(41, pw / ph.max(1e-6));
        d.real(42, 50.0);
        d.real(43, 0.0);
        d.real(44, 0.0);
        d.real(50, 0.0);
        d.real(51, 0.0);
        for (code, v) in [(71, 0), (72, 1000), (73, 1), (74, 3), (75, 0), (76, 0), (77, 0), (78, 0)] {
            d.int(code, v);
        }
        d.pair(0, "ENDTAB");
        d.table("LTYPE", H_LTYPE_T, if r12 { 1 } else { 3 });
        let ltypes: &[(&str, u32)] = if r12 { &[("CONTINUOUS", H_LT_CONT)] } else { &[("ByBlock", H_LT_BYBLOCK), ("ByLayer", H_LT_BYLAYER), ("Continuous", H_LT_CONT)] };
        for (name, hh) in ltypes {
            d.record("LTYPE", *hh, H_LTYPE_T, "AcDbLinetypeTableRecord");
            d.pair(2, name);
            d.int(70, 0);
            d.pair(3, if *name == "Continuous" || *name == "CONTINUOUS" { "Solid line" } else { "" });
            d.int(72, 65);
            d.int(73, 0);
            d.real(40, 0.0);
        }
        d.pair(0, "ENDTAB");
        d.table("LAYER", H_LAYER_T, names.len());
        for (i, name) in names.iter().enumerate() {
            d.record("LAYER", layer_handles[i], H_LAYER_T, "AcDbLayerTableRecord");
            d.pair(2, name);
            d.int(70, 0);
            d.int(62, 7);
            d.pair(6, if r12 { "CONTINUOUS" } else { "Continuous" });
            if !r12 {
                d.int(370, -3);
                d.hex(390, H_PLACEHOLDER);
            }
        }
        d.pair(0, "ENDTAB");
        d.table("STYLE", H_STYLE_T, 1);
        d.record("STYLE", H_STYLE_STD, H_STYLE_T, "AcDbTextStyleTableRecord");
        d.pair(2, if r12 { "STANDARD" } else { "Standard" });
        d.int(70, 0);
        d.real(40, 0.0);
        d.real(41, 1.0);
        d.real(50, 0.0);
        d.int(71, 0);
        d.real(42, 2.5);
        d.pair(3, "txt");
        d.pair(4, "");
        d.pair(0, "ENDTAB");
        d.table("VIEW", H_VIEW_T, 0);
        d.pair(0, "ENDTAB");
        d.table("UCS", H_UCS_T, 0);
        d.pair(0, "ENDTAB");
        d.table("APPID", H_APPID_T, 1);
        d.record("APPID", H_APPID_ACAD, H_APPID_T, "AcDbRegAppTableRecord");
        d.pair(2, "ACAD");
        d.int(70, 0);
        d.pair(0, "ENDTAB");
        d.table("DIMSTYLE", H_DIMSTYLE_T, 1);
        if !r12 {
            d.pair(100, "AcDbDimStyleTable");
        }
        d.record("DIMSTYLE", H_DIMSTYLE_STD, H_DIMSTYLE_T, "AcDbDimStyleTableRecord");
        d.pair(2, if r12 { "STANDARD" } else { "Standard" });
        d.int(70, 0);
        d.pair(0, "ENDTAB");
        if !r12 {
            d.table("BLOCK_RECORD", H_BR_T, 2);
            d.record("BLOCK_RECORD", H_BR_MODEL, H_BR_T, "AcDbBlockTableRecord");
            d.pair(2, "*Model_Space");
            d.hex(340, H_LAYOUT_MODEL);
            d.record("BLOCK_RECORD", H_BR_PAPER, H_BR_T, "AcDbBlockTableRecord");
            d.pair(2, "*Paper_Space");
            d.hex(340, H_LAYOUT1);
            d.pair(0, "ENDTAB");
        }
        d.pair(0, "ENDSEC");
        // BLOCKS
        d.pair(0, "SECTION");
        d.pair(2, "BLOCKS");
        if !r12 {
            for (name, br, b, e, paper) in [("*Model_Space", H_BR_MODEL, H_BLOCK_MODEL, H_ENDBLK_MODEL, false), ("*Paper_Space", H_BR_PAPER, H_BLOCK_PAPER, H_ENDBLK_PAPER, true)] {
                d.pair(0, "BLOCK");
                d.hex(5, b);
                d.hex(330, br);
                d.pair(100, "AcDbEntity");
                if paper {
                    d.int(67, 1);
                }
                d.pair(8, "0");
                d.pair(100, "AcDbBlockBegin");
                d.pair(2, name);
                d.int(70, 0);
                d.real(10, 0.0);
                d.real(20, 0.0);
                d.real(30, 0.0);
                d.pair(3, name);
                d.pair(1, "");
                d.pair(0, "ENDBLK");
                d.hex(5, e);
                d.hex(330, br);
                d.pair(100, "AcDbEntity");
                if paper {
                    d.int(67, 1);
                }
                d.pair(8, "0");
                d.pair(100, "AcDbBlockEnd");
            }
        }
        d.pair(0, "ENDSEC");
        // ENTITIES
        d.pair(0, "SECTION");
        d.pair(2, "ENTITIES");
        d.o.extend_from_slice(&ents);
        d.pair(0, "ENDSEC");
        // OBJECTS: the root dictionary, groups, plot style names, layouts.
        if !r12 {
            d.pair(0, "SECTION");
            d.pair(2, "OBJECTS");
            d.pair(0, "DICTIONARY");
            d.hex(5, H_ROOT);
            d.hex(330, 0);
            d.pair(100, "AcDbDictionary");
            d.int(281, 1);
            for (name, hh) in [("ACAD_GROUP", H_GROUPS), ("ACAD_LAYOUT", H_LAYOUTS), ("ACAD_PLOTSTYLENAME", H_PSN)] {
                d.pair(3, name);
                d.hex(350, hh);
            }
            d.pair(0, "DICTIONARY");
            d.hex(5, H_GROUPS);
            d.hex(330, H_ROOT);
            d.pair(100, "AcDbDictionary");
            d.int(281, 1);
            d.pair(0, "ACDBDICTIONARYWDFLT");
            d.hex(5, H_PSN);
            d.hex(330, H_ROOT);
            d.pair(100, "AcDbDictionary");
            d.int(281, 1);
            d.pair(3, "Normal");
            d.hex(350, H_PLACEHOLDER);
            d.pair(100, "AcDbDictionaryWithDefault");
            d.hex(340, H_PLACEHOLDER);
            d.pair(0, "ACDBPLACEHOLDER");
            d.hex(5, H_PLACEHOLDER);
            d.hex(330, H_PSN);
            d.pair(0, "DICTIONARY");
            d.hex(5, H_LAYOUTS);
            d.hex(330, H_ROOT);
            d.pair(100, "AcDbDictionary");
            d.int(281, 1);
            d.pair(3, "Layout1");
            d.hex(350, H_LAYOUT1);
            d.pair(3, "Model");
            d.hex(350, H_LAYOUT_MODEL);
            for (name, hh, br, tab) in [("Layout1", H_LAYOUT1, H_BR_PAPER, 1), ("Model", H_LAYOUT_MODEL, H_BR_MODEL, 0)] {
                d.pair(0, "LAYOUT");
                d.hex(5, hh);
                d.hex(330, H_LAYOUTS);
                d.pair(100, "AcDbPlotSettings");
                d.pair(1, "");
                d.pair(2, "none_device");
                d.pair(4, "");
                d.pair(6, "");
                for code in [40, 41, 42, 43, 44, 45, 46, 47, 48, 49] {
                    d.real(code, 0.0);
                }
                d.real(140, 0.0);
                d.real(141, 0.0);
                d.real(142, 1.0);
                d.real(143, 1.0);
                d.int(70, if tab == 0 { 1712 } else { 688 });
                d.int(72, 0);
                d.int(73, 0);
                d.int(74, 5);
                d.pair(7, "");
                d.int(75, 16);
                d.real(147, 1.0);
                d.real(148, 0.0);
                d.real(149, 0.0);
                d.pair(100, "AcDbLayout");
                d.pair(1, name);
                d.int(70, 1);
                d.int(71, tab);
                for (code, v) in [(10, 0.0), (20, 0.0), (11, pw), (21, ph), (12, 0.0), (22, 0.0), (32, 0.0), (14, ext.x0), (24, ext.y0), (34, 0.0), (15, ext.x1), (25, ext.y1), (35, 0.0), (146, 0.0), (13, 0.0), (23, 0.0), (33, 0.0), (16, 1.0), (26, 0.0), (36, 0.0), (17, 0.0), (27, 1.0), (37, 0.0)] {
                    d.real(code, v);
                }
                d.int(76, 0);
                d.hex(330, br);
            }
            d.pair(0, "ENDSEC");
        }
        d.pair(0, "EOF");
        Ok(d.o)
    }
}

/// A subpath piece: a line, or a cubic curve (start, controls, end).
#[derive(Clone, Copy)]
enum Seg {
    Line(Point, Point),
    Curve(Point, Point, Point, Point),
}

impl Seg {
    fn end(&self) -> Point {
        match *self {
            Seg::Line(_, b) | Seg::Curve(_, _, _, b) => b,
        }
    }
}

fn sub_start(sub: &[Seg]) -> Point {
    match sub[0] {
        Seg::Line(a, _) | Seg::Curve(a, ..) => a,
    }
}

/// A path's subpaths as pieces (quadratic curves raised to cubic; a closed one ends with the
/// line back to its start when it is not there already), each with whether it is closed.
fn subpaths(path: &BezPath) -> Vec<(Vec<Seg>, bool)> {
    let mut out: Vec<(Vec<Seg>, bool)> = vec![];
    let mut cur: Vec<Seg> = vec![];
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(a) => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), false));
                }
                start = a;
                last = a;
            }
            PathEl::LineTo(a) => {
                if a.distance(last) > 1e-9 {
                    cur.push(Seg::Line(last, a));
                }
                last = a;
            }
            PathEl::QuadTo(c, a) => {
                cur.push(Seg::Curve(last, last + (c - last) * (2.0 / 3.0), a + (c - a) * (2.0 / 3.0), a));
                last = a;
            }
            PathEl::CurveTo(c1, c2, a) => {
                cur.push(Seg::Curve(last, c1, c2, a));
                last = a;
            }
            PathEl::ClosePath => {
                if last.distance(start) > 1e-9 {
                    cur.push(Seg::Line(last, start));
                }
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), true));
                }
                last = start;
            }
        }
    }
    if !cur.is_empty() {
        out.push((cur, false));
    }
    out
}

mod plt {
    use super::*;

    pub(super) fn write(sc: &Scene, opts: &VecOptions) -> Result<Vec<u8>, String> {
        let k = opts.plt_units_per_mm.max(1.0) * 25.4 / 72.0;
        let tol = opts.tolerance.max(0.01);
        let h = sc.h;
        let q = |p: Point| ((p.x * k).round() as i64, ((h - p.y) * k).round() as i64);
        let items = line_items(sc);
        // (pen colour, polylines, fill polygons with their rule)
        let mut jobs: Vec<(Rgb, Vec<Vec<Point>>, Option<(Vec<Vec<Point>>, bool)>)> = vec![];
        for it in leaves(&items) {
            let Item::Path(p) = it else { continue };
            let Some(li) = line_item(p) else { continue };
            let fill = if !opts.plt_outlines_only {
                p.fill.as_ref().map(|f| {
                    let polys = polygons(&p.path, tol);
                    if li.clips.is_empty() {
                        (polys, f.even_odd)
                    } else {
                        (clip_area(&polys, f.even_odd, &li.clips, tol), true)
                    }
                })
            } else {
                None
            };
            // Closed subpaths end where they start; so do the open ones of a filled object's
            // outline, as its fill shows them, when asked.
            let close_open = opts.plt_close_paths && li.width == 0.0;
            let subs: Vec<(Vec<Point>, bool)> = polylines(&li.path, tol).into_iter().map(|(l, closed)| (l.clone(), closed || (close_open && l.len() > 2))).collect();
            let lines: Vec<Vec<Point>> = if li.clips.is_empty() {
                subs.into_iter()
                    .map(|(mut l, closed)| {
                        if closed {
                            l.push(l[0]);
                        }
                        l
                    })
                    .collect()
            } else {
                clip_lines(subs, &li.clips, tol)
            };
            if let Some((polys, eo)) = fill {
                if !polys.is_empty() {
                    jobs.push((p.fill.as_ref().map(|f| f.paint.main_color()).unwrap_or(li.color), vec![], Some((polys, eo))));
                }
            }
            jobs.push((li.color, lines, None));
        }
        // Pens: by colour, in the order they come (at most 8; more share the nearest), or one.
        let mut pens: Vec<Rgb> = vec![];
        let pen_of = |c: Rgb, pens: &mut Vec<Rgb>| -> usize {
            match opts.plt_pens {
                PltPens::Single(n) => n.clamp(1, 8) as usize,
                PltPens::ByColor => {
                    let d = |a: Rgb, b: Rgb| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
                    if let Some(i) = pens.iter().position(|p| d(*p, c) < 1e-6) {
                        return i + 1;
                    }
                    if pens.len() < 8 {
                        pens.push(c);
                        return pens.len();
                    }
                    let (i, _) = pens.iter().enumerate().min_by(|a, b| d(*a.1, c).total_cmp(&d(*b.1, c))).unwrap();
                    i + 1
                }
            }
        };
        let numbered: Vec<(usize, &(Rgb, Vec<Vec<Point>>, Option<(Vec<Vec<Point>>, bool)>))> = jobs.iter().map(|j| (pen_of(j.0, &mut pens), j)).collect();
        // Pen by pen, each in drawing order.
        let mut order: Vec<usize> = (0..numbered.len()).collect();
        order.sort_by_key(|i| numbered[*i].0);
        // Initialize, then absolute plotter units (IN sets them already; said for devices that
        // keep a mode of their own).
        let mut o = String::from("IN;PA;");
        let mut pen = 0;
        let pts = |o: &mut String, v: &[(i64, i64)]| {
            for (i, chunk) in v.chunks(64).enumerate() {
                if i > 0 {
                    o.push_str(";PD");
                }
                let s: Vec<String> = chunk.iter().map(|(x, y)| format!("{x},{y}")).collect();
                o.push_str(&s.join(","));
            }
        };
        for i in order {
            let (p, (_, lines, fill)) = numbered[i];
            if p != pen {
                let _ = write!(o, "SP{p};");
                pen = p;
            }
            if let Some((polys, eo)) = fill {
                let mut first = true;
                for poly in polys {
                    let v: Vec<(i64, i64)> = poly.iter().map(|p| q(*p)).collect();
                    if v.len() < 3 {
                        continue;
                    }
                    let _ = write!(o, "PU{},{};", v[0].0, v[0].1);
                    if first {
                        o.push_str("PM0;");
                        first = false;
                    }
                    o.push_str("PD");
                    pts(&mut o, &v[1..]);
                    o.push_str(";PM1;");
                }
                if !first {
                    let _ = write!(o, "PM2;FP{};", if *eo { 0 } else { 1 });
                }
            }
            for l in lines {
                let mut v: Vec<(i64, i64)> = l.iter().map(|p| q(*p)).collect();
                v.dedup();
                if v.len() < 2 {
                    continue;
                }
                let _ = write!(o, "PU{},{};PD", v[0].0, v[0].1);
                pts(&mut o, &v[1..]);
                o.push(';');
            }
        }
        o.push_str("PU;SP0;\n");
        Ok(o.into_bytes())
    }
}

