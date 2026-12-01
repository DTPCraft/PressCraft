//! Pack: packaging dielines, as templatemaker.nl and Pacdora make them, in PressCraft's look. A
//! package is an object of any document (Geom::Pack): the flat net of a box drawn from its
//! measurements — its panels, the folds between them (creases, dashed), its outline (the cut),
//! glue areas and the bleed — which also folds up in 3D with the document's artwork on its
//! faces. Its dieline exports on its own to PDF (spot inks «Corte» and «Hendido»), DXF and SVG
//! for cutting tables and plotters.
//!
//! Every template builds a tree of panels: each one hinged to its parent along a fold, folding
//! a given angle away from the printed side. The cut is every panel edge that isn't a fold, the
//! creases are the folds, and the 3D model folds each panel round its hinge, stage by stage.
//! Solids, pyramids and prisms find which free edges meet when folded and give one of each pair
//! a glue tab.

use crate::chart::{Prim, TextPrim};
use crate::model::Rgba;
use crate::text::FontDb;
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveNearest, PathEl, PathSeg, Point, Rect, Shape, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MM: f64 = 72.0 / 25.4;

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba { r, g, b, a }
}

// ---------------------------------------------------------------------------------------------
// What a package is

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PackKind {
    /// Folding carton with tucks at opposite sides (reverse tuck end).
    #[default]
    TuckReverse,
    /// Folding carton with both tucks on the back (straight tuck end).
    TuckStraight,
    /// Mailer: a tray with walls, glued corners and a hinged lid with a front tuck.
    Mailer,
    /// Two-piece box: a base tray and a slightly larger lid.
    LidBase,
    /// Open tray with glued corners.
    Tray,
    /// Pillow pack: two faces with curved ends.
    Pillow,
    Envelope,
    /// Paper bag with side gussets, a folded hem and a closed bottom.
    Bag,
    /// Matchbox: a drawer and its sleeve.
    Matchbox,
    Pyramid,
    /// Polygonal box: n sides, a lid and a bottom.
    Prism,
    Cylinder,
    /// The Platonic solids (Package::solid).
    Polyhedron,
}

impl PackKind {
    pub const ALL: [PackKind; 13] = [
        PackKind::TuckReverse,
        PackKind::TuckStraight,
        PackKind::Mailer,
        PackKind::LidBase,
        PackKind::Tray,
        PackKind::Pillow,
        PackKind::Envelope,
        PackKind::Bag,
        PackKind::Matchbox,
        PackKind::Pyramid,
        PackKind::Prism,
        PackKind::Cylinder,
        PackKind::Polyhedron,
    ];
    pub fn name(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "Caja de solapas invertidas",
            PackKind::TuckStraight => "Caja de solapas rectas",
            PackKind::Mailer => "Caja de envío",
            PackKind::LidBase => "Caja con tapa",
            PackKind::Tray => "Bandeja",
            PackKind::Pillow => "Caja almohada",
            PackKind::Envelope => "Sobre",
            PackKind::Bag => "Bolsa de papel",
            PackKind::Matchbox => "Caja de cerillas",
            PackKind::Pyramid => "Pirámide",
            PackKind::Prism => "Caja poligonal",
            PackKind::Cylinder => "Cilindro",
            PackKind::Polyhedron => "Poliedro",
        }
    }
    /// The name under its tile.
    pub fn short(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "Invertidas",
            PackKind::TuckStraight => "Rectas",
            PackKind::Mailer => "Envío",
            PackKind::LidBase => "Con tapa",
            PackKind::Tray => "Bandeja",
            PackKind::Pillow => "Almohada",
            PackKind::Envelope => "Sobre",
            PackKind::Bag => "Bolsa",
            PackKind::Matchbox => "Cerillas",
            PackKind::Pyramid => "Pirámide",
            PackKind::Prism => "Poligonal",
            PackKind::Cylinder => "Cilindro",
            PackKind::Polyhedron => "Poliedro",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "pack-tuck",
            PackKind::TuckStraight => "pack-tuck-straight",
            PackKind::Mailer => "pack-mailer",
            PackKind::LidBase => "pack-lid",
            PackKind::Tray => "pack-tray",
            PackKind::Pillow => "pack-pillow",
            PackKind::Envelope => "pack-envelope",
            PackKind::Bag => "pack-bag",
            PackKind::Matchbox => "pack-matchbox",
            PackKind::Pyramid => "pack-pyramid",
            PackKind::Prism => "pack-prism",
            PackKind::Cylinder => "pack-cylinder",
            PackKind::Polyhedron => "pack-poly",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            PackKind::TuckReverse => "La caja plegable más común: tapa arriba en la trasera y fondo en el frente, cada uno con su solapa; solapas guardapolvo en los laterales.",
            PackKind::TuckStraight => "Como la de solapas invertidas, con la tapa y el fondo en el mismo panel (la trasera).",
            PackKind::Mailer => "Bandeja con paredes y esquinas pegadas, y una tapa con bisagra que cierra con una solapa delantera y orejas laterales.",
            PackKind::LidBase => "Dos piezas: una bandeja de base y una tapa algo mayor (su alto es la solapa).",
            PackKind::Tray => "Bandeja abierta con cuatro paredes y esquinas pegadas.",
            PackKind::Pillow => "Dos caras con extremos curvos que se cierran solos; el alto es su grosor.",
            PackKind::Envelope => "Sobre de cuatro solapas: laterales, inferior y la de cierre en pico.",
            PackKind::Bag => "Bolsa con fuelles laterales, dobladillo arriba y fondo cerrado con solapas.",
            PackKind::Matchbox => "Un cajón y su funda, que se monta alrededor y lo deja deslizar.",
            PackKind::Pyramid => "Pirámide de base regular (los lados que elijas) con pestañas de pegado.",
            PackKind::Prism => "Caja de n lados iguales, con tapa y fondo poligonales y pestañas.",
            PackKind::Cylinder => "Tubo con tapas redondas y dientes de pegado.",
            PackKind::Polyhedron => "Sólidos platónicos: tetraedro, cubo, octaedro, dodecaedro e icosaedro, con pestañas.",
        }
    }
    /// The names of the measurements it uses (largo, ancho, alto), None when not used.
    pub fn dims(self) -> [Option<&'static str>; 3] {
        match self {
            PackKind::Envelope => [Some("Ancho"), None, Some("Alto")],
            PackKind::Pillow => [Some("Largo"), Some("Ancho"), Some("Grosor")],
            PackKind::Pyramid => [Some("Lado de la base"), None, Some("Alto")],
            PackKind::Prism => [Some("Lado"), None, Some("Alto")],
            PackKind::Cylinder => [Some("Diámetro"), None, Some("Alto")],
            PackKind::Polyhedron => [Some("Arista"), None, None],
            _ => [Some("Largo"), Some("Ancho"), Some("Alto")],
        }
    }
    /// Its solapa setting's name (the tuck, the lid's height...), None when it has none.
    pub fn tuck_name(self) -> Option<&'static str> {
        match self {
            PackKind::TuckReverse | PackKind::TuckStraight => Some("Solapa"),
            PackKind::LidBase => Some("Alto de la tapa"),
            PackKind::Bag => Some("Dobladillo"),
            _ => None,
        }
    }
    /// Whether it has a glue flap whose width can be set.
    pub fn has_glue(self) -> bool {
        matches!(self, PackKind::TuckReverse | PackKind::TuckStraight | PackKind::Pillow | PackKind::Bag | PackKind::Matchbox | PackKind::Prism | PackKind::Cylinder)
    }
    /// Measurements that suit it (largo, ancho, alto, solapa; mm).
    pub fn preset(self) -> (f64, f64, f64, f64) {
        match self {
            PackKind::TuckReverse | PackKind::TuckStraight => (60.0, 30.0, 100.0, 15.0),
            PackKind::Mailer => (160.0, 110.0, 50.0, 15.0),
            PackKind::LidBase => (120.0, 80.0, 50.0, 25.0),
            PackKind::Tray => (140.0, 90.0, 35.0, 15.0),
            PackKind::Pillow => (110.0, 70.0, 26.0, 15.0),
            PackKind::Envelope => (162.0, 0.0, 114.0, 15.0),
            PackKind::Bag => (180.0, 80.0, 240.0, 25.0),
            PackKind::Matchbox => (52.0, 36.0, 14.0, 15.0),
            PackKind::Pyramid => (70.0, 0.0, 80.0, 15.0),
            PackKind::Prism => (40.0, 0.0, 90.0, 15.0),
            PackKind::Cylinder => (70.0, 0.0, 100.0, 15.0),
            PackKind::Polyhedron => (40.0, 0.0, 0.0, 15.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Material {
    #[default]
    White,
    Kraft,
    Flute,
    Grey,
}

impl Material {
    pub const ALL: [Material; 4] = [Material::White, Material::Kraft, Material::Flute, Material::Grey];
    pub fn name(self) -> &'static str {
        match self {
            Material::White => "Cartulina blanca",
            Material::Kraft => "Cartulina kraft",
            Material::Flute => "Cartón microcanal",
            Material::Grey => "Cartón gris",
        }
    }
    /// Its usual thickness (mm).
    pub fn thickness(self) -> f64 {
        match self {
            Material::White => 0.4,
            Material::Kraft => 0.5,
            Material::Flute => 1.5,
            Material::Grey => 1.0,
        }
    }
    /// Its colour outside (unprinted) and inside.
    pub fn colors(self) -> (Rgba, Rgba) {
        match self {
            Material::White => (Rgba::hex(0xFFFFFF), Rgba::hex(0xEDE9DF)),
            Material::Kraft => (Rgba::hex(0xC0915F), Rgba::hex(0xB58658)),
            Material::Flute => (Rgba::hex(0xF4F1EA), Rgba::hex(0xCFAE7E)),
            Material::Grey => (Rgba::hex(0xE4E2DC), Rgba::hex(0xA5A39C)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Solid {
    Tetra,
    #[default]
    Cube,
    Octa,
    Dodeca,
    Icosa,
}

impl Solid {
    pub const ALL: [Solid; 5] = [Solid::Tetra, Solid::Cube, Solid::Octa, Solid::Dodeca, Solid::Icosa];
    pub fn name(self) -> &'static str {
        match self {
            Solid::Tetra => "Tetraedro",
            Solid::Cube => "Cubo",
            Solid::Octa => "Octaedro",
            Solid::Dodeca => "Dodecaedro",
            Solid::Icosa => "Icosaedro",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Solid::Tetra => "Tetra",
            Solid::Cube => "Cubo",
            Solid::Octa => "Octa",
            Solid::Dodeca => "Dodeca",
            Solid::Icosa => "Icosa",
        }
    }
    /// Its dihedral angle (degrees): a fold turns 180° less it.
    fn dihedral(self) -> f64 {
        match self {
            Solid::Tetra => 70.528_779,
            Solid::Cube => 90.0,
            Solid::Octa => 109.471_221,
            Solid::Dodeca => 116.565_051,
            Solid::Icosa => 138.189_685,
        }
    }
}

/// A package: what it is, its measurements (points) and how its dieline is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Package {
    pub kind: PackKind,
    /// Largo, ancho and alto (or the kind's own measures: see PackKind::dims).
    pub l: f64,
    pub w: f64,
    pub h: f64,
    pub material: Material,
    /// The board's thickness (points).
    pub thickness: f64,
    /// The measurements are the inside of the box (else its outside).
    pub inside: bool,
    /// The tuck's depth (the lid's height, a bag's hem).
    pub tuck: f64,
    /// The glue flap's width.
    pub glue: f64,
    /// A pyramid's or polygonal box's sides.
    pub sides: u32,
    pub solid: Solid,
    pub bleed: f64,
    pub show_bleed: bool,
    pub show_glue: bool,
    pub labels: bool,
    pub dims_text: bool,
    pub cut: Rgba,
    pub crease: Rgba,
    pub line_w: f64,
    #[serde(skip)]
    pub built: Option<Arc<Net>>,
}

impl Default for Package {
    fn default() -> Self {
        Package::new(PackKind::TuckReverse)
    }
}

impl Package {
    pub fn new(kind: PackKind) -> Package {
        let (l, w, h, tuck) = kind.preset();
        Package {
            kind,
            l: l * MM,
            w: w * MM,
            h: h * MM,
            material: Material::White,
            thickness: Material::White.thickness() * MM,
            inside: true,
            tuck: tuck * MM,
            glue: 15.0 * MM,
            sides: 6,
            solid: Solid::Cube,
            bleed: 3.0 * MM,
            show_bleed: true,
            show_glue: true,
            labels: true,
            dims_text: true,
            cut: Rgba::hex(0xE6007E),
            crease: Rgba::hex(0x009FE3),
            line_w: 0.6,
            built: None,
        }
    }
    /// Another kind, with measurements that suit it.
    pub fn set_kind(&mut self, kind: PackKind) {
        let (l, w, h, tuck) = kind.preset();
        self.kind = kind;
        self.l = l * MM;
        self.w = w * MM;
        self.h = h * MM;
        self.tuck = tuck * MM;
        if kind == PackKind::Pyramid {
            self.sides = 4;
        }
        if kind == PackKind::Prism {
            self.sides = 6;
        }
    }
    pub fn content_key(&self) -> u64 {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        h.write(serde_json::to_string(self).unwrap_or_default().as_bytes());
        h.finish()
    }
    /// Its net, when it's up to date.
    pub fn built_now(&self) -> Option<&Arc<Net>> {
        self.built.as_ref().filter(|b| b.key == self.content_key())
    }
    pub fn rebuild(&mut self, fonts: &FontDb) -> bool {
        if self.built_now().is_some() {
            return false;
        }
        self.built = Some(Arc::new(self.build(fonts)));
        true
    }
    /// Its net as it is now (built when it changed).
    pub fn net(&self, fonts: &FontDb) -> Arc<Net> {
        match self.built_now() {
            Some(b) => b.clone(),
            None => Arc::new(self.build(fonts)),
        }
    }
    /// Its box: the net (and the bleed when shown), its own units.
    pub fn bounds(&self) -> Rect {
        self.built.as_ref().map(|b| b.bounds).filter(|b| b.width() > 0.0).unwrap_or(Rect::new(0.0, 0.0, self.l.max(10.0) * 2.0, self.h.max(10.0)))
    }
    /// The panel sizes from the measurements: the inside measures grow by the board's
    /// thickness, the outside ones shrink by it.
    fn eff(&self) -> (f64, f64, f64) {
        let t = if matches!(self.kind, PackKind::Polyhedron | PackKind::Pyramid | PackKind::Envelope) { 0.0 } else { self.thickness.max(0.0) };
        let k = if self.inside { t } else { -t };
        ((self.l + k).max(2.0), (self.w + k).max(2.0), (self.h + k).max(2.0))
    }
    /// «60 × 30 × 100 mm (interior) · Cartulina blanca 0,4 mm».
    pub fn summary(&self) -> String {
        let d = self.kind.dims();
        let vals: Vec<String> = [self.l, self.w, self.h].iter().zip(d.iter()).filter(|(_, n)| n.is_some()).map(|(v, _)| mm_text(*v)).collect();
        let what = match self.kind {
            PackKind::Polyhedron => format!("{} · arista {} mm", self.solid.name(), mm_text(self.l)),
            _ => format!("{} mm{}", vals.join(" × "), if matches!(self.kind, PackKind::Polyhedron | PackKind::Pyramid | PackKind::Envelope) { "" } else if self.inside { " (interior)" } else { " (exterior)" }),
        };
        format!("{} · {what} · {} {} mm", self.kind.name(), self.material.name(), mm_text(self.thickness))
    }
}

/// «12,5» for 12.5 mm (given in points).
pub fn mm_text(pt: f64) -> String {
    let v = (pt / MM * 10.0).round() / 10.0;
    let s = if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{v:.1}") };
    s.replace('.', ",")
}

// ---------------------------------------------------------------------------------------------
// The net

/// One panel of a net: its outline, the panel it's hinged to and the hinge (net units), how far
/// it folds (degrees, away from the printed side) and when (stage: 0 first).
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub name: String,
    pub outline: BezPath,
    /// Its corners when it's a polygon (glue tabs are found on them).
    pub poly: Option<Vec<Point>>,
    pub parent: Option<usize>,
    pub hinge: (Point, Point),
    pub angle: f64,
    pub stage: u8,
    pub glue: bool,
    /// A curved fold (a cylinder's facets): no crease drawn.
    pub soft: bool,
    /// A curved crease drawn instead of the straight hinge.
    pub crease: Option<BezPath>,
}

/// Where a separate piece goes when folded: turned round `axis` through `pivot` by `angle`
/// degrees, then moved by `shift` (all in proportion to the fold).
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub panel: usize,
    pub axis: V3,
    pub angle: f64,
    pub pivot: V3,
    pub shift: V3,
}

/// Which way is up once folded.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Up {
    /// The net's top (tubes standing like the net is drawn).
    #[default]
    NegY,
    /// Away from the printed side (trays and pyramids: their base down).
    NegZ,
    /// Towards the printed side (a matchbox: its sleeve's top up).
    PosZ,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub key: u64,
    pub panels: Vec<Panel>,
    pub roots: Vec<Root>,
    pub up: Up,
    /// The cut: the outline and any slits, as continuous lines.
    pub cuts: Vec<BezPath>,
    pub creases: Vec<BezPath>,
    /// The printed area: every panel (one path; fill it with the non-zero rule).
    pub area: BezPath,
    pub bleed: BezPath,
    pub bleed_line: Vec<BezPath>,
    /// What it's drawn with: bleed and glue tints, creases, cuts and labels.
    pub prims: Vec<Prim>,
    pub bounds: Rect,
}

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn poly(pts: &[Point]) -> BezPath {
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
}

fn rect_pts(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Point> {
    vec![pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]
}

/// A quadratic curve's control point so that it passes through `apex` midway.
fn bulge(a: Point, b: Point, apex: Point) -> Point {
    let m = a.midpoint(b);
    m + (apex - m) * 2.0
}

/// The points of a flattened path, one list per subpath.
fn flat(path: &BezPath, tol: f64) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = vec![];
    let mut cur: Vec<Point> = vec![];
    kurbo::flatten(path.elements().iter().cloned(), tol, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            cur.push(p);
        }
        PathEl::LineTo(p) => {
            // No point twice in a row (an edge must have a length).
            if cur.last().is_none_or(|q| q.distance(p) > 1e-7) {
                cur.push(p);
            }
        }
        PathEl::ClosePath => {
            if cur.len() > 1 {
                out.push(std::mem::take(&mut cur));
            }
        }
        _ => {}
    });
    if cur.len() > 1 {
        out.push(cur);
    }
    // A closed outline doesn't repeat its first point at the end.
    for sub in &mut out {
        while sub.len() > 2 && sub[0].distance(*sub.last().unwrap()) <= 1e-7 {
            sub.pop();
        }
    }
    out.retain(|s| s.len() > 1 && s.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    out
}

fn signed_area(p: &[Point]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        a += u.x * v.y - v.x * u.y;
    }
    a / 2.0
}

fn centroid(path: &BezPath) -> Point {
    let pts: Vec<Point> = flat(path, 0.5).into_iter().flatten().collect();
    if pts.is_empty() {
        return Point::ZERO;
    }
    let n = pts.len() as f64;
    Point::new(pts.iter().map(|p| p.x).sum::<f64>() / n, pts.iter().map(|p| p.y).sum::<f64>() / n)
}

/// A polygon pushed outwards by `d` (mitred corners, at most 3 × d out).
fn grow(pts: &[Point], d: f64) -> Vec<Point> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let s = if signed_area(pts) >= 0.0 { 1.0 } else { -1.0 };
    let normal = |a: Point, b: Point| {
        let d = b - a;
        let len = d.hypot();
        if len < 1e-9 {
            return Vec2::ZERO;
        }
        let v = d / len;
        // In y-down coordinates, a positive-area polygon has its outside on the left.
        Vec2::new(v.y, -v.x) * s
    };
    (0..n)
        .map(|i| {
            let (p0, p1, p2) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let (n0, n1) = (normal(p0, p1), normal(p1, p2));
            let m = n0 + n1;
            let len = m.hypot();
            if len < 1e-9 {
                return p1 + n1 * d;
            }
            let m = m / len;
            let k = (d / m.dot(n1).max(0.34)).min(d * 3.0);
            p1 + m * k
        })
        .collect()
}

#[derive(Default)]
struct Nb {
    panels: Vec<Panel>,
    roots: Vec<Root>,
}

impl Nb {
    fn push(&mut self, name: &str, outline: BezPath, parent: Option<usize>, hinge: (Point, Point), angle: f64, stage: u8) -> usize {
        let poly = poly_of(&outline);
        self.panels.push(Panel { name: name.into(), outline, poly, parent, hinge, angle, stage, glue: false, soft: false, crease: None });
        self.panels.len() - 1
    }
    fn root(&mut self, name: &str, pts: &[Point]) -> usize {
        let i = self.push(name, poly(pts), None, (Point::ZERO, Point::ZERO), 0.0, 0);
        self.roots.push(Root { panel: i, axis: V3::new(1.0, 0.0, 0.0), angle: 0.0, pivot: V3::ZERO, shift: V3::ZERO });
        i
    }
    fn child(&mut self, name: &str, pts: &[Point], parent: usize, a: Point, b: Point, angle: f64, stage: u8) -> usize {
        self.push(name, poly(pts), Some(parent), (a, b), angle, stage)
    }
    fn child_path(&mut self, name: &str, path: BezPath, parent: usize, a: Point, b: Point, angle: f64, stage: u8) -> usize {
        self.push(name, path, Some(parent), (a, b), angle, stage)
    }
    fn glue(&mut self, i: usize) -> usize {
        self.panels[i].glue = true;
        i
    }
    /// A face of `sides` sides on the parent's edge `k` (its corners from that edge on): the
    /// child's edge 0 is the shared one.
    fn attach(&mut self, name: &str, parent: usize, k: usize, sides: usize, angle: f64, stage: u8) -> usize {
        let pp = self.panels[parent].poly.clone().unwrap_or_default();
        let n = pp.len();
        let (a, b) = (pp[k % n], pp[(k + 1) % n]);
        let c = pp.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / n as f64;
        let pts = ngon_on_edge(b, a, sides, c.to_point());
        self.child(name, &pts, parent, a, b, angle, stage)
    }
}

fn poly_of(path: &BezPath) -> Option<Vec<Point>> {
    let mut pts = vec![];
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => pts.push(*p),
            PathEl::ClosePath => {}
            _ => return None,
        }
    }
    if pts.len() > 1 && pts[0].distance(*pts.last().unwrap()) < 1e-9 {
        pts.pop();
    }
    (pts.len() >= 3).then_some(pts)
}

/// A regular polygon of `n` sides with the edge a→b, on the side away from `away`, its corners
/// from a, b on.
fn ngon_on_edge(a: Point, b: Point, n: usize, away: Point) -> Vec<Point> {
    let n = n.max(3);
    let e = b - a;
    let len = e.hypot().max(1e-9);
    let mid = a.midpoint(b);
    let mut nrm = Vec2::new(-e.y, e.x) / len;
    if (away - mid).dot(nrm) > 0.0 {
        nrm = -nrm;
    }
    let apothem = len / (2.0 * (std::f64::consts::PI / n as f64).tan());
    let c = mid + nrm * apothem;
    let r = (a - c).hypot();
    let ta = (a.y - c.y).atan2(a.x - c.x);
    let tb = (b.y - c.y).atan2(b.x - c.x);
    let mut step = tb - ta;
    while step > std::f64::consts::PI {
        step -= std::f64::consts::TAU;
    }
    while step < -std::f64::consts::PI {
        step += std::f64::consts::TAU;
    }
    (0..n).map(|k| c + Vec2::new((ta + step * k as f64).cos(), (ta + step * k as f64).sin()) * r).collect()
}

/// A flap on the edge a→b reaching `d` out (away from `inside`), its ends slanting in by
/// `slant` × d and its outer corners rounded by `r` (0: sharp).
fn flap(a: Point, b: Point, inside: Point, d: f64, slant: f64, r: f64) -> BezPath {
    let e = b - a;
    let len = e.hypot().max(1e-9);
    let u = e / len;
    let mut n = Vec2::new(-u.y, u.x);
    if (inside - a.midpoint(b)).dot(n) > 0.0 {
        n = -n;
    }
    let s = (slant * d).min(len * 0.45);
    let (p1, p2) = (a + n * d + u * s, b + n * d - u * s);
    let mut path = BezPath::new();
    path.move_to(a);
    let r = r.min((p2 - p1).hypot() * 0.45).min(d * 0.8).max(0.0);
    if r > 0.01 {
        let to1 = (p1 - a).normalize();
        let to2 = (p2 - b).normalize();
        path.line_to(p1 - to1 * r);
        path.quad_to(p1, p1 + u * r);
        path.line_to(p2 - u * r);
        path.quad_to(p2, p2 - to2 * r);
    } else {
        path.line_to(p1);
        path.line_to(p2);
    }
    path.line_to(b);
    path.close_path();
    path
}

// ---------------------------------------------------------------------------------------------
// Templates

const REL: f64 = 0.5 * MM;

fn tuck_box(b: &mut Nb, l: f64, w: f64, h: f64, tuck: f64, glue: f64, straight: bool) {
    let g = glue.clamp(5.0 * MM, w.max(5.0 * MM));
    let (x1, x2, x3, x4, x5) = (g, g + l, g + l + w, g + 2.0 * l + w, g + 2.0 * l + 2.0 * w);
    let front = b.root("Frente", &rect_pts(x3, 0.0, x4, h));
    let side1 = b.child("Lateral", &rect_pts(x2, 0.0, x3, h), front, pt(x3, 0.0), pt(x3, h), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(x1, 0.0, x2, h), side1, pt(x2, 0.0), pt(x2, h), 90.0, 0);
    let taper = (g * 0.5).min(h * 0.12);
    let gl = b.child("Pegado", &[pt(x1, 0.0), pt(0.0, taper), pt(0.0, h - taper), pt(x1, h)], back, pt(x1, 0.0), pt(x1, h), 90.0, 0);
    b.glue(gl);
    let side2 = b.child("Lateral", &rect_pts(x4, 0.0, x5, h), front, pt(x4, 0.0), pt(x4, h), 90.0, 0);
    let d = tuck.clamp(5.0 * MM, (h * 0.6).max(5.0 * MM));
    // The top on the back; the bottom on the front (reverse tuck) or on the back too.
    let (tx0, tx1) = (x1, x2);
    let (bx0, bx1, bot_on) = if straight { (x1, x2, back) } else { (x3, x4, front) };
    let lid = b.child("Tapa", &rect_pts(tx0, -w, tx1, 0.0), back, pt(tx0, 0.0), pt(tx1, 0.0), 90.0, 2);
    let inside = pt((tx0 + tx1) / 2.0, 0.0);
    b.child_path("Solapa", flap(pt(tx0 + REL, -w), pt(tx1 - REL, -w), inside, d, 0.12, d * 0.55), lid, pt(tx0 + REL, -w), pt(tx1 - REL, -w), 90.0, 3);
    let bottom = b.child("Fondo", &rect_pts(bx0, h, bx1, h + w), bot_on, pt(bx0, h), pt(bx1, h), 90.0, 2);
    let inside = pt((bx0 + bx1) / 2.0, h);
    b.child_path("Solapa", flap(pt(bx0 + REL, h + w), pt(bx1 - REL, h + w), inside, d, 0.12, d * 0.55), bottom, pt(bx0 + REL, h + w), pt(bx1 - REL, h + w), 90.0, 3);
    // Dust flaps on the sides, top and bottom.
    let dd = (w * 0.62).max(4.0 * MM).min(h * 0.45);
    for (side, xs) in [(side1, x2), (side2, x4)] {
        let (a, c) = (pt(xs + REL, 0.0), pt(xs + w - REL, 0.0));
        b.child_path("", flap(a, c, pt(xs + w / 2.0, h), dd, 0.35, dd * 0.5), side, a, c, 90.0, 1);
        let (a, c) = (pt(xs + REL, h), pt(xs + w - REL, h));
        b.child_path("", flap(a, c, pt(xs + w / 2.0, 0.0), dd, 0.35, dd * 0.5), side, a, c, 90.0, 1);
    }
}

/// A tray: the base (a root) at x, y with four walls of height h, and glue ears on the front
/// and back walls that fold behind the side walls. Returns the base and the back wall.
fn tray(b: &mut Nb, name: &str, x: f64, y: f64, l: f64, w: f64, h: f64) -> (usize, usize) {
    let base = b.root(name, &rect_pts(x, y, x + l, y + w));
    let front = b.child("Frente", &rect_pts(x, y + w, x + l, y + w + h), base, pt(x, y + w), pt(x + l, y + w), 90.0, 0);
    let back = b.child("Trasera", &rect_pts(x, y - h, x + l, y), base, pt(x, y), pt(x + l, y), 90.0, 0);
    b.child("Lateral", &rect_pts(x - h, y, x, y + w), base, pt(x, y), pt(x, y + w), 90.0, 2);
    b.child("Lateral", &rect_pts(x + l, y, x + l + h, y + w), base, pt(x + l, y), pt(x + l, y + w), 90.0, 2);
    let e = (w * 0.42).min(h * 1.2).max(4.0 * MM).min(w - 2.0 * REL);
    for (wall, y0, y1) in [(front, y + w, y + w + h), (back, y - h, y)] {
        let mid = pt(x + l / 2.0, (y0 + y1) / 2.0);
        for xe in [x, x + l] {
            let (a, c) = (pt(xe, y0 + REL), pt(xe, y1 - REL));
            let ear = b.child_path("", flap(a, c, mid, e, 0.45, 0.0), wall, a, c, 90.0, 1);
            b.glue(ear);
        }
    }
    (base, back)
}

fn mailer(b: &mut Nb, l: f64, w: f64, h: f64) {
    let (_, back) = tray(b, "Base", 0.0, 0.0, l, w, h);
    let lid = b.child("Tapa", &rect_pts(0.0, -h - w, l, -h), back, pt(0.0, -h), pt(l, -h), 90.0, 3);
    let d = (h - REL * 2.0).max(4.0 * MM);
    let mid = pt(l / 2.0, -h - w / 2.0);
    let (a, c) = (pt(REL, -h - w), pt(l - REL, -h - w));
    b.child_path("Solapa", flap(a, c, mid, d, 0.1, d * 0.4), lid, a, c, 90.0, 4);
    for xe in [0.0, l] {
        let (a, c) = (pt(xe, -h - w + REL), pt(xe, -h - REL));
        b.child_path("", flap(a, c, mid, d * 0.9, 0.5, 0.0), lid, a, c, 90.0, 4);
    }
}

fn lid_base(b: &mut Nb, l: f64, w: f64, h: f64, lid_h: f64, t: f64) {
    tray(b, "Base", 0.0, 0.0, l, w, h);
    let gap = 12.0 * MM;
    let (l2, w2, h2) = (l + 2.0 * t + 1.0 * MM, w + 2.0 * t + 1.0 * MM, lid_h.clamp(5.0 * MM, h));
    let x2 = l + h + gap + h2;
    let y2 = (w - w2) / 2.0;
    let (lid, _) = tray(b, "Tapa", x2, y2, l2, w2, h2);
    // Folded, the lid turns over and sits above the base, a little open.
    let ri = b.roots.iter().position(|r| r.panel == lid).unwrap_or(1);
    let (cx, cy) = (x2 + l2 / 2.0, y2 + w2 / 2.0);
    b.roots[ri].axis = V3::new(1.0, 0.0, 0.0);
    b.roots[ri].angle = 180.0;
    b.roots[ri].pivot = V3::new(cx, cy, -h2 / 2.0);
    b.roots[ri].shift = V3::new(l / 2.0 - cx, w / 2.0 - cy, -(h + 14.0 * MM));
}

fn pillow(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64) {
    let g = glue.clamp(5.0 * MM, w * 0.4);
    let s = (h * 0.5).max(2.0 * MM);
    let face = |x0: f64| -> BezPath {
        let x1 = x0 + w;
        let xm = (x0 + x1) / 2.0;
        let mut p = BezPath::new();
        p.move_to(pt(x0, 0.0));
        p.quad_to(bulge(pt(x0, 0.0), pt(x1, 0.0), pt(xm, -s)), pt(x1, 0.0));
        p.line_to(pt(x1, l));
        p.quad_to(bulge(pt(x1, l), pt(x0, l), pt(xm, l + s)), pt(x0, l));
        p.close_path();
        p
    };
    let a = b.push("Cara", face(g), None, (Point::ZERO, Point::ZERO), 0.0, 0);
    b.roots.push(Root { panel: a, axis: V3::new(1.0, 0.0, 0.0), angle: 0.0, pivot: V3::ZERO, shift: V3::ZERO });
    let bb = b.child_path("Cara", face(g + w), a, pt(g + w, 0.0), pt(g + w, l), 150.0, 0);
    let taper = (g * 0.4).min(l * 0.1);
    let gl = b.child("Pegado", &[pt(g, 0.0), pt(0.0, taper), pt(0.0, l - taper), pt(g, l)], a, pt(g, 0.0), pt(g, l), 150.0, 0);
    b.glue(gl);
    for (f, x0) in [(a, g), (bb, g + w)] {
        let x1 = x0 + w;
        let xm = (x0 + x1) / 2.0;
        for top in [true, false] {
            let (y, dir) = if top { (0.0, -1.0) } else { (l, 1.0) };
            let (p0, p1) = (pt(x0, y), pt(x1, y));
            let crease_ctl = bulge(p0, p1, pt(xm, y + dir * s));
            let cut_ctl = bulge(p0, p1, pt(xm, y + dir * 2.0 * s));
            let mut lens = BezPath::new();
            lens.move_to(p0);
            lens.quad_to(cut_ctl, p1);
            lens.quad_to(crease_ctl, p0);
            lens.close_path();
            let mut crease = BezPath::new();
            crease.move_to(p0);
            crease.quad_to(crease_ctl, p1);
            let i = b.child_path("", lens, f, p0, p1, 70.0, 1);
            b.panels[i].crease = Some(crease);
        }
    }
}

fn envelope(b: &mut Nb, l: f64, h: f64) {
    let front = b.root("Sobre", &rect_pts(0.0, 0.0, l, h));
    let c = pt(l / 2.0, h / 2.0);
    let sd = (l * 0.22).max(8.0 * MM);
    b.child_path("", flap(pt(0.0, REL), pt(0.0, h - REL), c, sd, 0.6, sd * 0.4), front, pt(0.0, REL), pt(0.0, h - REL), 172.0, 0);
    b.child_path("", flap(pt(l, REL), pt(l, h - REL), c, sd, 0.6, sd * 0.4), front, pt(l, REL), pt(l, h - REL), 172.0, 0);
    let bd = h * 0.62;
    b.child_path("Solapa inferior", flap(pt(0.0, h), pt(l, h), c, bd, 0.35, bd * 0.3), front, pt(0.0, h), pt(l, h), 176.0, 1);
    let td = h * 0.5;
    let mut top = BezPath::new();
    top.move_to(pt(0.0, 0.0));
    top.line_to(pt(l * 0.44, -td * 0.96));
    top.quad_to(pt(l * 0.5, -td * 1.04), pt(l * 0.56, -td * 0.96));
    top.line_to(pt(l, 0.0));
    top.close_path();
    b.child_path("Cierre", top, front, pt(0.0, 0.0), pt(l, 0.0), 178.0, 2);
}

fn bag(b: &mut Nb, l: f64, w: f64, h: f64, hem: f64, glue: f64) {
    let hw = w / 2.0;
    let g = glue.clamp(5.0 * MM, w * 0.5);
    let xs = [0.0, l, l + hw, l + w, 2.0 * l + w, 2.0 * l + w + hw, 2.0 * l + 2.0 * w];
    let front = b.root("Frente", &rect_pts(xs[0], 0.0, xs[1], h));
    let ga = b.child("Fuelle", &rect_pts(xs[1], 0.0, xs[2], h), front, pt(xs[1], 0.0), pt(xs[1], h), 90.0, 0);
    let gb = b.child("", &rect_pts(xs[2], 0.0, xs[3], h), ga, pt(xs[2], 0.0), pt(xs[2], h), 0.0, 0);
    let back = b.child("Trasera", &rect_pts(xs[3], 0.0, xs[4], h), gb, pt(xs[3], 0.0), pt(xs[3], h), 90.0, 0);
    let gc = b.child("Fuelle", &rect_pts(xs[4], 0.0, xs[5], h), back, pt(xs[4], 0.0), pt(xs[4], h), 90.0, 0);
    let gd = b.child("", &rect_pts(xs[5], 0.0, xs[6], h), gc, pt(xs[5], 0.0), pt(xs[5], h), 0.0, 0);
    let gl = b.child("Pegado", &[pt(xs[6], 0.0), pt(xs[6] + g, g * 0.3), pt(xs[6] + g, h), pt(xs[6], h)], gd, pt(xs[6], 0.0), pt(xs[6], h), 90.0, 0);
    b.glue(gl);
    let hem = hem.clamp(5.0 * MM, h * 0.25);
    let panels = [front, ga, gb, back, gc, gd];
    for (k, p) in panels.iter().enumerate() {
        let (x0, x1) = (xs[k], xs[k + 1]);
        b.child("", &rect_pts(x0, -hem, x1, 0.0), *p, pt(x0, 0.0), pt(x1, 0.0), 178.0, 2);
        let main = k == 0 || k == 3;
        let d = if main { hw + 8.0 * MM } else { hw * 0.96 };
        let mid = pt((x0 + x1) / 2.0, h / 2.0);
        let (a, c) = (pt(x0 + REL, h), pt(x1 - REL, h));
        b.child_path("", flap(a, c, mid, d, if main { 0.0 } else { 0.9 }, 0.0), *p, a, c, 90.0, 1);
    }
}

fn matchbox(b: &mut Nb, l: f64, w: f64, h: f64, glue: f64, t: f64) {
    tray(b, "Cajón", 0.0, 0.0, l, w, h);
    let (sw, sh) = (w + 2.0 * t + 0.6 * MM, h + 2.0 * t + 0.6 * MM);
    let g = glue.clamp(5.0 * MM, sh * 0.9);
    let y0 = w + h + 12.0 * MM;
    let (y_side_a, y_top, y_side_b, y_bot) = (y0 + g, y0 + g + sh, y0 + g + sh + sw, y0 + g + 2.0 * sh + sw);
    let top = b.root("Funda", &rect_pts(0.0, y_top, l, y_top + sw));
    let side_a = b.child("", &rect_pts(0.0, y_side_a, l, y_top), top, pt(0.0, y_top), pt(l, y_top), 90.0, 0);
    let gl = b.child("Pegado", &[pt(0.0, y_side_a), pt(g * 0.3, y0), pt(l - g * 0.3, y0), pt(l, y_side_a)], side_a, pt(0.0, y_side_a), pt(l, y_side_a), 90.0, 0);
    b.glue(gl);
    let side_b = b.child("", &rect_pts(0.0, y_side_b, l, y_bot), top, pt(0.0, y_side_b), pt(l, y_side_b), 90.0, 0);
    b.child("Base de la funda", &rect_pts(0.0, y_bot, l, y_bot + sw), side_b, pt(0.0, y_bot), pt(l, y_bot), 90.0, 0);
    // Folded, the drawer turns over (its open side up) and sits in the sleeve, pulled out a
    // little.
    if let Some(r) = b.roots.first_mut() {
        r.axis = V3::new(1.0, 0.0, 0.0);
        r.angle = 180.0;
        r.pivot = V3::new(l / 2.0, w / 2.0, -h / 2.0);
        r.shift = V3::new(l * 0.42, y_top + (sw - w) / 2.0, -(sh - h) / 2.0);
    }
}

fn pyramid(b: &mut Nb, side: f64, h: f64, n: usize) {
    let n = n.clamp(3, 12);
    let r = side / (2.0 * (std::f64::consts::PI / n as f64).sin());
    let apothem = r * (std::f64::consts::PI / n as f64).cos();
    // The base with an edge at the bottom.
    let start = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI / n as f64;
    let base: Vec<Point> = (0..n).map(|k| {
        let a = start + std::f64::consts::TAU * k as f64 / n as f64;
        pt(r * a.cos(), r * a.sin())
    }).collect();
    let root = b.root("Base", &base);
    let slant = (h * h + apothem * apothem).sqrt();
    let tilt = h.atan2(apothem).to_degrees();
    for k in 0..n {
        let (a, c) = (base[k], base[(k + 1) % n]);
        let m = a.midpoint(c);
        let out = (m.to_vec2()).normalize();
        let apex = m + out * slant;
        b.child(&format!("Cara {}", k + 1), &[c, a, apex], root, a, c, 180.0 - tilt, 0);
    }
}

fn prism(b: &mut Nb, side: f64, h: f64, n: usize, glue: f64, soft: bool) {
    let n = n.clamp(3, 64);
    let ext = 360.0 / n as f64;
    let mut prev = b.root(if soft { "" } else { "Lado 1" }, &rect_pts(0.0, 0.0, side, h));
    b.panels[prev].name = if soft { "Cuerpo".into() } else { "Lado 1".into() };
    let first = prev;
    for k in 1..n {
        let x = k as f64 * side;
        let name = if soft { String::new() } else { format!("Lado {}", k + 1) };
        let i = b.child(&name, &rect_pts(x, 0.0, x + side, h), prev, pt(x, 0.0), pt(x, h), ext, 0);
        b.panels[i].soft = soft;
        prev = i;
    }
    let xe = n as f64 * side;
    let g = glue.clamp(4.0 * MM, (side * 1.2).max(4.0 * MM));
    let gl = b.child("Pegado", &[pt(xe, 0.0), pt(xe + g, g * 0.35), pt(xe + g, h - g * 0.35), pt(xe, h)], prev, pt(xe, 0.0), pt(xe, h), ext, 0);
    b.glue(gl);
    // A lid and a bottom on the first side.
    let lid = ngon_on_edge(pt(side, 0.0), pt(0.0, 0.0), n, pt(side / 2.0, h));
    b.child(if soft { "Tapa" } else { "Tapa" }, &lid, first, pt(0.0, 0.0), pt(side, 0.0), 90.0, 1);
    let bottom = ngon_on_edge(pt(0.0, h), pt(side, h), n, pt(side / 2.0, 0.0));
    b.child("Fondo", &bottom, first, pt(0.0, h), pt(side, h), 90.0, 1);
}

fn polyhedron(b: &mut Nb, a: f64, solid: Solid) {
    let fold = 180.0 - solid.dihedral();
    match solid {
        Solid::Tetra => {
            let hgt = a * 3f64.sqrt() / 2.0;
            let t0 = b.root("", &[pt(0.0, 0.0), pt(a, 0.0), pt(a / 2.0, -hgt)]);
            for k in 0..3 {
                b.attach("", t0, k, 3, fold, 0);
            }
        }
        Solid::Cube => {
            let s0 = b.root("", &rect_pts(0.0, 0.0, a, a));
            for k in 0..4 {
                b.attach("", s0, k, 4, fold, 0);
            }
            // The sixth face below the bottom one (edge 2 of the face on edge 2).
            let below = b.panels.len() - 2;
            b.attach("", below, 2, 4, fold, 0);
        }
        Solid::Octa => {
            let hgt = a * 3f64.sqrt() / 2.0;
            // Four faces round the top corner (each one's edge 2 runs back to it), and each one's
            // other edge (1) carries a face of the bottom half.
            let t1 = b.root("", &[pt(0.0, 0.0), pt(-a / 2.0, hgt), pt(a / 2.0, hgt)]);
            let t2 = b.attach("", t1, 2, 3, fold, 0);
            let t3 = b.attach("", t2, 2, 3, fold, 0);
            let t4 = b.attach("", t3, 2, 3, fold, 0);
            for t in [t1, t2, t3, t4] {
                b.attach("", t, 1, 3, fold, 0);
            }
        }
        Solid::Icosa => {
            let hgt = a * 3f64.sqrt() / 2.0;
            let up0 = b.root("", &[pt(0.0, 0.0), pt(a, 0.0), pt(a / 2.0, -hgt)]);
            b.attach("", up0, 0, 3, fold, 0);
            let mut down = b.attach("", up0, 1, 3, fold, 0);
            b.attach("", down, 2, 3, fold, 0);
            for _ in 1..5 {
                let up = b.attach("", down, 1, 3, fold, 0);
                b.attach("", up, 1, 3, fold, 0);
                down = b.attach("", up, 2, 3, fold, 0);
                b.attach("", down, 2, 3, fold, 0);
            }
        }
        Solid::Dodeca => {
            // Two flowers joined petal to petal; the joining edges are tried until the net
            // folds shut.
            let r = a / (2.0 * (std::f64::consts::PI / 5.0).sin());
            let start = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI / 5.0;
            let p: Vec<Point> = (0..5).map(|k| {
                let t = start + std::f64::consts::TAU * k as f64 / 5.0;
                pt(r * t.cos(), r * t.sin())
            }).collect();
            let base = Nb { panels: b.panels.clone(), roots: b.roots.clone() };
            for (ea, eb) in [(2, 2), (2, 3), (3, 2), (3, 3)] {
                let mut t = Nb { panels: base.panels.clone(), roots: base.roots.clone() };
                let p0 = t.root("", &p);
                let mut petals = vec![];
                for k in 0..5 {
                    petals.push(t.attach("", p0, k, 5, fold, 0));
                }
                let b0 = t.attach("", petals[0], ea, 5, fold, 0);
                let q0 = t.attach("", b0, eb, 5, fold, 0);
                for k in 1..5 {
                    t.attach("", q0, k, 5, fold, 0);
                }
                if closes(&t.panels, &t.roots) {
                    *b = t;
                    return;
                }
            }
            // (none closed: keep the last try)
            let p0 = b.root("", &p);
            let mut petals = vec![];
            for k in 0..5 {
                petals.push(b.attach("", p0, k, 5, fold, 0));
            }
            let b0 = b.attach("", petals[0], 2, 5, fold, 0);
            let q0 = b.attach("", b0, 2, 5, fold, 0);
            for k in 1..5 {
                b.attach("", q0, k, 5, fold, 0);
            }
        }
    }
}

/// The free (unhinged) edges of polygon panels, with where they are once folded.
fn free_edges(panels: &[Panel], roots: &[Root]) -> Vec<(usize, Point, Point, V3, V3)> {
    let xf = fold_all(panels, roots, 1.0);
    let mut out = vec![];
    for (i, p) in panels.iter().enumerate() {
        let Some(pp) = &p.poly else { continue };
        for k in 0..pp.len() {
            let (a, c) = (pp[k], pp[(k + 1) % pp.len()]);
            let hinge = |h: (Point, Point)| (h.0.distance(a) < 1e-6 && h.1.distance(c) < 1e-6) || (h.0.distance(c) < 1e-6 && h.1.distance(a) < 1e-6);
            let used = (p.parent.is_some() && hinge(p.hinge)) || panels.iter().any(|q| q.parent == Some(i) && hinge(q.hinge));
            if !used {
                out.push((i, a, c, xf[i].apply(V3::from(a)), xf[i].apply(V3::from(c))));
            }
        }
    }
    out
}

/// Whether every free edge meets another one once folded (a closed solid).
fn closes(panels: &[Panel], roots: &[Root]) -> bool {
    let free = free_edges(panels, roots);
    let tol = 0.05;
    free.iter().enumerate().all(|(x, e)| free.iter().enumerate().any(|(y, f)| x != y && ((e.3.dist(f.4) < tol && e.4.dist(f.3) < tol) || (e.3.dist(f.3) < tol && e.4.dist(f.4) < tol))))
}

/// Glue tabs: of each pair of free edges that meet once folded, the first gets a tab that folds
/// against the other's face.
fn add_tabs(b: &mut Nb, max_depth: f64) {
    let free = free_edges(&b.panels, &b.roots);
    let xf = fold_all(&b.panels, &b.roots, 1.0);
    let tol = 0.05;
    let mut used = vec![false; free.len()];
    let stage = b.panels.iter().map(|p| p.stage).max().unwrap_or(0) + 1;
    for x in 0..free.len() {
        if used[x] {
            continue;
        }
        let e = free[x];
        let Some(y) = (0..free.len()).find(|&y| y != x && !used[y] && ((e.3.dist(free[y].4) < tol && e.4.dist(free[y].3) < tol) || (e.3.dist(free[y].3) < tol && e.4.dist(free[y].4) < tol))) else { continue };
        used[x] = true;
        used[y] = true;
        let (i, j) = (e.0, free[y].0);
        let ni = xf[i].r.mul(V3::new(0.0, 0.0, 1.0));
        let nj = xf[j].r.mul(V3::new(0.0, 0.0, 1.0));
        let angle = ni.dot(nj).clamp(-1.0, 1.0).acos().to_degrees();
        let len = e.1.distance(e.2);
        let d = (len * 0.32).min(max_depth).max(1.5 * MM);
        let inside = centroid(&b.panels[i].outline);
        let tab = b.child_path("", flap(e.1, e.2, inside, d, 0.75, 0.0), i, e.1, e.2, angle, stage);
        b.glue(tab);
    }
}

// ---------------------------------------------------------------------------------------------
// 3D

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl V3 {
    pub const ZERO: V3 = V3 { x: 0.0, y: 0.0, z: 0.0 };
    pub fn new(x: f64, y: f64, z: f64) -> V3 {
        V3 { x, y, z }
    }
    fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    fn scale(self, k: f64) -> V3 {
        V3::new(self.x * k, self.y * k, self.z * k)
    }
    fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-12 {
            self
        } else {
            self.scale(1.0 / l)
        }
    }
    fn dist(self, o: V3) -> f64 {
        self.sub(o).len()
    }
}

impl From<Point> for V3 {
    fn from(p: Point) -> V3 {
        V3::new(p.x, p.y, 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3(pub [[f64; 3]; 3]);

impl M3 {
    pub const ID: M3 = M3([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    fn mul(&self, v: V3) -> V3 {
        let m = &self.0;
        V3::new(m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z, m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z, m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z)
    }
    fn then(&self, o: &M3) -> M3 {
        // self × o
        let (a, b) = (&self.0, &o.0);
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            }
        }
        M3(r)
    }
    /// A turn of `t` radians round the unit axis `u` (right hand).
    fn rot(u: V3, t: f64) -> M3 {
        let (s, c) = t.sin_cos();
        let k = 1.0 - c;
        M3([
            [c + u.x * u.x * k, u.x * u.y * k - u.z * s, u.x * u.z * k + u.y * s],
            [u.y * u.x * k + u.z * s, c + u.y * u.y * k, u.y * u.z * k - u.x * s],
            [u.z * u.x * k - u.y * s, u.z * u.y * k + u.x * s, c + u.z * u.z * k],
        ])
    }
}

/// A rigid move in 3D: turn, then shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct X3 {
    pub r: M3,
    pub t: V3,
}

impl X3 {
    pub const ID: X3 = X3 { r: M3::ID, t: V3::ZERO };
    pub fn apply(&self, p: V3) -> V3 {
        self.r.mul(p).add(self.t)
    }
    fn then(&self, o: &X3) -> X3 {
        // self ∘ o
        X3 { r: self.r.then(&o.r), t: self.r.mul(o.t).add(self.t) }
    }
    /// A turn round the line through `p` along `u`.
    fn about(p: V3, u: V3, t: f64) -> X3 {
        let r = M3::rot(u.norm(), t);
        X3 { r, t: p.sub(r.mul(p)) }
    }
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where every panel is when folded by `t` (0 flat, 1 folded), stage after stage.
fn fold_all(panels: &[Panel], roots: &[Root], t: f64) -> Vec<X3> {
    let stages = panels.iter().map(|p| p.stage).max().unwrap_or(0) as f64 + 1.0;
    let mut out = vec![X3::ID; panels.len()];
    for (i, p) in panels.iter().enumerate() {
        match p.parent {
            None => {
                if let Some(r) = roots.iter().find(|r| r.panel == i) {
                    let k = smooth(t);
                    let turn = X3::about(r.pivot, r.axis, (r.angle * k).to_radians());
                    out[i] = X3 { r: M3::ID, t: r.shift.scale(k) }.then(&turn);
                }
            }
            Some(par) => {
                let prog = smooth(t * stages - p.stage as f64);
                let (a, b) = p.hinge;
                let u = (b - a).normalize();
                let c = centroid(&p.outline) - a;
                let along = c.dot(u);
                let n = (c - u * along).normalize();
                let side = (u.x * n.y - u.y * n.x).signum();
                let phi = -(p.angle.to_radians()) * side * prog;
                let h = X3::about(V3::from(a), V3::new(u.x, u.y, 0.0), phi);
                out[i] = if par < i { out[par].then(&h) } else { h };
            }
        }
    }
    out
}

impl Up {
    fn matrix(self) -> M3 {
        match self {
            Up::NegY => M3::ID,
            // −z up and the net's bottom (a tray's front) towards the viewer.
            Up::NegZ => M3::rot(V3::new(0.0, 1.0, 0.0), std::f64::consts::PI).then(&M3::rot(V3::new(1.0, 0.0, 0.0), -std::f64::consts::FRAC_PI_2)),
            Up::PosZ => M3::rot(V3::new(1.0, 0.0, 0.0), std::f64::consts::FRAC_PI_2),
        }
    }
}

/// How the folded package is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View3d {
    pub fold: f64,
    /// Degrees round the upright axis, and from above.
    pub yaw: f64,
    pub pitch: f64,
    /// The board's printed side when nothing is printed on it, and its inside.
    pub outside: Rgba,
    pub inside: Rgba,
}

/// The package folded by `view.fold`, seen from `view.yaw`/`view.pitch`, drawn into a picture of
/// `w`×`h` pixels; `tex` is the artwork on its printed side (a picture and the map from the
/// net's units to its pixels).
pub fn render_3d(net: &Net, view: &View3d, tex: Option<(&tiny_skia::Pixmap, Affine)>, w: u32, h: u32) -> Option<tiny_skia::Pixmap> {
    use crate::render::{skia_color, to_skia_path};
    let mut pm = tiny_skia::Pixmap::new(w.max(8), h.max(8))?;
    let xfs = fold_all(&net.panels, &net.roots, view.fold);
    // Seen from above when `pitch` is positive (the top tilts towards the viewer).
    let cam = M3::rot(V3::new(1.0, 0.0, 0.0), -view.pitch.to_radians()).then(&M3::rot(V3::new(0.0, 1.0, 0.0), view.yaw.to_radians())).then(&net.up.matrix());
    // Every panel's outline in the camera's space.
    let outlines: Vec<Vec<Vec<Point>>> = net.panels.iter().map(|p| flat(&p.outline, 0.4)).collect();
    let mut cam_pts: Vec<Vec<Vec<V3>>> = vec![];
    let mut all: Vec<V3> = vec![];
    for (i, subs) in outlines.iter().enumerate() {
        let v: Vec<Vec<V3>> = subs.iter().map(|s| s.iter().map(|p| cam.mul(xfs[i].apply(V3::from(*p)))).collect()).collect();
        all.extend(v.iter().flatten().copied());
        cam_pts.push(v);
    }
    if all.is_empty() {
        return Some(pm);
    }
    // Framed by its bounding sphere: turning it doesn't change its size on screen.
    let n = all.len() as f64;
    let c = all.iter().fold(V3::ZERO, |s, p| s.add(*p)).scale(1.0 / n);
    let radius = all.iter().map(|p| p.sub(c).len()).fold(1e-6, f64::max);
    let k = (w.min(h) as f64) * 0.46 / radius;
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let screen = |p: V3| Point::new(cx + (p.x - c.x) * k, cy + (p.y - c.y) * k);
    // Far panels first.
    let mut order: Vec<(f64, usize)> = cam_pts.iter().enumerate().map(|(i, v)| {
        let pts: Vec<&V3> = v.iter().flatten().collect();
        let z = pts.iter().map(|p| p.z).sum::<f64>() / pts.len().max(1) as f64;
        (z - if net.panels[i].glue { radius * 0.002 } else { 0.0 }, i)
    }).collect();
    order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let light = V3::new(-0.42, -0.62, 0.66).norm();
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    for (_, i) in order {
        let p = &net.panels[i];
        let mut path = BezPath::new();
        for sub in &cam_pts[i] {
            for (j, q) in sub.iter().enumerate() {
                if j == 0 {
                    path.move_to(screen(*q));
                } else {
                    path.line_to(screen(*q));
                }
            }
            path.close_path();
        }
        let Some(sp) = to_skia_path(&path) else { continue };
        let r = cam.then(&xfs[i].r);
        let normal = r.mul(V3::new(0.0, 0.0, 1.0));
        let front = normal.z > 0.0;
        // The map from the net's units to the screen for this panel.
        let o = screen(cam.mul(xfs[i].apply(V3::ZERO)));
        let ex = screen(cam.mul(xfs[i].apply(V3::new(1.0, 0.0, 0.0)))) - o;
        let ey = screen(cam.mul(xfs[i].apply(V3::new(0.0, 1.0, 0.0)))) - o;
        let panel_xf = Affine::new([ex.x, ex.y, ey.x, ey.y, o.x, o.y]);
        match (front, tex) {
            (true, Some((pic, to_tex))) => {
                let t = crate::render::skia_xf(panel_xf * to_tex.inverse());
                paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bilinear, 1.0, t);
                pm.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
            _ => {
                let col = if front { view.outside } else { view.inside };
                paint.set_color(skia_color(col));
                pm.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
        }
        // Shading: the faces turned from the light get darker.
        let nn = if front { normal } else { normal.scale(-1.0) };
        let lit = 0.58 + 0.42 * nn.norm().dot(light).max(0.0);
        let shade = ((1.0 - lit) * 0.9).clamp(0.0, 0.8);
        paint.set_color(tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, shade as f32).unwrap_or(tiny_skia::Color::BLACK));
        pm.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        if !p.soft {
            paint.set_color(tiny_skia::Color::from_rgba8(0, 0, 0, 60));
            let st = tiny_skia::Stroke { width: 0.9, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            pm.stroke_path(&sp, &paint, &st, tiny_skia::Transform::identity(), None);
        }
    }
    Some(pm)
}

// ---------------------------------------------------------------------------------------------
// Building the net

impl Package {
    pub fn build(&self, fonts: &FontDb) -> Net {
        let (l, w, h) = self.eff();
        let t = self.thickness.max(0.0);
        let mut b = Nb::default();
        let mut up = Up::NegY;
        match self.kind {
            PackKind::TuckReverse => tuck_box(&mut b, l, w, h, self.tuck, self.glue, false),
            PackKind::TuckStraight => tuck_box(&mut b, l, w, h, self.tuck, self.glue, true),
            PackKind::Mailer => {
                mailer(&mut b, l, w, h);
                up = Up::NegZ;
            }
            PackKind::LidBase => {
                lid_base(&mut b, l, w, h, self.tuck, t);
                up = Up::NegZ;
            }
            PackKind::Tray => {
                tray(&mut b, "Base", 0.0, 0.0, l, w, h);
                up = Up::NegZ;
            }
            PackKind::Pillow => pillow(&mut b, l, w, h, self.glue),
            PackKind::Envelope => envelope(&mut b, self.l.max(10.0), self.h.max(10.0)),
            PackKind::Bag => bag(&mut b, l, w, h, self.tuck, self.glue),
            PackKind::Matchbox => {
                matchbox(&mut b, l, w, h, self.glue, t);
                up = Up::PosZ;
            }
            PackKind::Pyramid => {
                pyramid(&mut b, self.l.max(5.0), self.h.max(5.0), self.sides as usize);
                add_tabs(&mut b, 8.0 * MM);
                up = Up::NegZ;
            }
            PackKind::Prism => {
                prism(&mut b, l.min(400.0 * MM), h, self.sides as usize, self.glue, false);
                add_tabs(&mut b, 8.0 * MM);
            }
            PackKind::Cylinder => {
                let n = 36;
                let side = self.l.max(5.0) / 2.0 * 2.0 * (std::f64::consts::PI / n as f64).sin();
                prism(&mut b, side, h, n, self.glue, true);
                add_tabs(&mut b, 5.0 * MM);
            }
            PackKind::Polyhedron => {
                polyhedron(&mut b, self.l.max(5.0), self.solid);
                add_tabs(&mut b, 7.0 * MM);
                up = Up::NegZ;
            }
        }
        self.finish(b, up, fonts)
    }

    fn finish(&self, mut b: Nb, up: Up, fonts: &FontDb) -> Net {
        // The net from (0,0) (its bleed's corner when the bleed shows).
        let mut bb: Option<Rect> = None;
        for p in &b.panels {
            let r = p.outline.bounding_box();
            bb = Some(bb.map(|x| x.union(r)).unwrap_or(r));
        }
        let bb = bb.unwrap_or(Rect::new(0.0, 0.0, 10.0, 10.0));
        let margin = if self.show_bleed { self.bleed.max(0.0) } else { 0.0 };
        let shift = Vec2::new(margin - bb.x0, margin - bb.y0);
        let mv = Affine::translate(shift);
        for p in &mut b.panels {
            p.outline.apply_affine(mv);
            if let Some(pp) = &mut p.poly {
                for q in pp.iter_mut() {
                    *q += shift;
                }
            }
            p.hinge = (p.hinge.0 + shift, p.hinge.1 + shift);
            if let Some(c) = &mut p.crease {
                c.apply_affine(mv);
            }
        }
        for r in &mut b.roots {
            r.pivot = V3::new(r.pivot.x + shift.x, r.pivot.y + shift.y, r.pivot.z);
        }
        let panels = b.panels;
        // Folds and cuts.
        let mut creases = vec![];
        for p in &panels {
            if p.parent.is_none() || p.soft {
                continue;
            }
            match &p.crease {
                Some(c) => creases.push(c.clone()),
                None => {
                    let mut s = BezPath::new();
                    s.move_to(p.hinge.0);
                    s.line_to(p.hinge.1);
                    creases.push(s);
                }
            }
        }
        let mut pieces: Vec<BezPath> = vec![];
        for (i, p) in panels.iter().enumerate() {
            let mut hinges: Vec<(Point, Point)> = vec![];
            if p.parent.is_some() {
                hinges.push(p.hinge);
            }
            for q in panels.iter().filter(|q| q.parent == Some(i)) {
                hinges.push(q.hinge);
            }
            for seg in p.outline.segments() {
                match seg {
                    PathSeg::Line(ln) => {
                        for (a, c) in line_minus(ln.p0, ln.p1, &hinges) {
                            let mut s = BezPath::new();
                            s.move_to(a);
                            s.line_to(c);
                            pieces.push(s);
                        }
                    }
                    other => {
                        // A curved crease isn't cut.
                        let mid = other.eval(0.5);
                        let on_crease = panels.iter().filter_map(|q| q.crease.as_ref()).any(|c| c.segments().any(|cs| cs.nearest(mid, 0.01).distance_sq < 0.01));
                        if !on_crease {
                            let mut s = BezPath::new();
                            s.move_to(other.start());
                            match other {
                                PathSeg::Quad(q) => s.quad_to(q.p1, q.p2),
                                PathSeg::Cubic(cb) => s.curve_to(cb.p1, cb.p2, cb.p3),
                                PathSeg::Line(ln) => s.line_to(ln.p1),
                            }
                            pieces.push(s);
                        }
                    }
                }
            }
        }
        let cuts = chain(dedupe(pieces));
        // The printed area: every panel in one path, all turning the same way.
        let mut area = BezPath::new();
        let mut grown = BezPath::new();
        for p in &panels {
            for sub in flat(&p.outline, 0.25) {
                let pts = if signed_area(&sub) < 0.0 { sub.iter().rev().copied().collect::<Vec<_>>() } else { sub.clone() };
                for (j, q) in pts.iter().enumerate() {
                    if j == 0 {
                        area.move_to(*q);
                    } else {
                        area.line_to(*q);
                    }
                }
                area.close_path();
                if margin > 0.0 {
                    let g = grow(&pts, margin);
                    for (j, q) in g.iter().enumerate() {
                        if j == 0 {
                            grown.move_to(*q);
                        } else {
                            grown.line_to(*q);
                        }
                    }
                    grown.close_path();
                }
            }
        }
        let bleed_line = if margin > 0.0 {
            let contours: Vec<Vec<Vec<[f64; 2]>>> = panels
                .iter()
                .flat_map(|p| flat(&p.outline, 0.25))
                .filter(|s| s.len() >= 3)
                .map(|s| grow(&s, margin))
                .filter(|g| g.iter().all(|q| q.x.is_finite() && q.y.is_finite() && q.x.abs() < 1e6 && q.y.abs() < 1e6))
                .map(|g| vec![g.iter().map(|q| [q.x, q.y]).collect()])
                .collect();
            crate::booleans::run(crate::booleans::BoolOp::Add, &contours)
        } else {
            vec![]
        };
        // How it's drawn.
        let mut prims = vec![];
        if margin > 0.0 {
            prims.push(Prim::Fill { path: grown.clone(), color: rgba(0.9, 0.1, 0.45, 0.06) });
            for bl in &bleed_line {
                prims.push(Prim::Line { path: bl.clone(), color: rgba(0.9, 0.1, 0.45, 0.55), width: self.line_w * 0.6, dash: Some((1.5, 2.0)) });
            }
        }
        if self.show_glue {
            for p in panels.iter().filter(|p| p.glue) {
                prims.push(Prim::Fill { path: p.outline.clone(), color: rgba(0.0, 0.55, 0.85, 0.10) });
            }
        }
        let lw = self.line_w.max(0.1);
        for c in &creases {
            prims.push(Prim::Line { path: c.clone(), color: self.crease, width: lw, dash: Some((4.0 * lw.max(0.5) * 2.0, 2.5 * lw.max(0.5) * 2.0)) });
        }
        for c in &cuts {
            prims.push(Prim::Line { path: c.clone(), color: self.cut, width: lw, dash: None });
        }
        // Names of the faces and the measurements.
        let faces = crate::chart::Faces::new(fonts, crate::text::DEFAULT_FAMILY);
        let measure = |text: &str, size: f64, bold: bool| -> f64 {
            match faces.get(bold) {
                Some(f) => f.shape(text).iter().map(|g| g.adv).sum::<f64>() * size,
                None => text.chars().count() as f64 * size * 0.55,
            }
        };
        let grey = Rgba::hex(0x8E8E93);
        if self.labels {
            for p in &panels {
                let name = if p.glue && p.name.is_empty() { "" } else { p.name.as_str() };
                if name.is_empty() {
                    continue;
                }
                let r = p.outline.bounding_box();
                let c = centroid(&p.outline);
                let mut size = (r.width().min(r.height()) * 0.16).clamp(4.0, 11.0);
                let wd = measure(name, size, false);
                if wd > r.width() * 0.86 {
                    size *= r.width() * 0.86 / wd;
                }
                if size < 3.5 {
                    continue;
                }
                let wd = measure(name, size, false);
                prims.push(Prim::Text(TextPrim { text: name.to_string(), at: Point::new(c.x, c.y + size * 0.35), size, color: grey, bold: false, align: 0.5, angle: 0.0, width: wd }));
            }
        }
        let mut bounds = area.bounding_box();
        if margin > 0.0 {
            bounds = bounds.union(grown.bounding_box());
        }
        if self.dims_text {
            let text = self.summary();
            let size = 7.0;
            let wd = measure(&text, size, false);
            let at = Point::new(bounds.x0, bounds.y1 + size * 1.6);
            prims.push(Prim::Text(TextPrim { text, at, size, color: grey, bold: false, align: 0.0, angle: 0.0, width: wd }));
            bounds = bounds.union(Rect::new(at.x, at.y - size, at.x + wd, at.y + size * 0.3));
        }
        Net { key: self.content_key(), panels, roots: b.roots, up, cuts, creases, area, bleed: grown, bleed_line, prims, bounds }
    }
}

/// The parts of the line a→c not covered by the collinear hinges.
fn line_minus(a: Point, c: Point, hinges: &[(Point, Point)]) -> Vec<(Point, Point)> {
    let v = c - a;
    let len2 = v.hypot2();
    if len2 < 1e-12 {
        return vec![];
    }
    let len = len2.sqrt();
    let mut cover: Vec<(f64, f64)> = vec![];
    for (h0, h1) in hinges {
        let dist = |p: Point| ((p - a).cross(v) / len).abs();
        if dist(*h0) > 0.02 || dist(*h1) > 0.02 {
            continue;
        }
        let t0 = (*h0 - a).dot(v) / len2;
        let t1 = (*h1 - a).dot(v) / len2;
        let (lo, hi) = (t0.min(t1).max(0.0), t0.max(t1).min(1.0));
        if hi > lo {
            cover.push((lo, hi));
        }
    }
    cover.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![];
    let mut t = 0.0;
    for (lo, hi) in cover {
        if lo > t + 0.05 / len {
            out.push((a + v * t, a + v * lo));
        }
        t = t.max(hi);
    }
    if t < 1.0 - 0.05 / len {
        out.push((a + v * t, c));
    }
    out
}

fn ends(p: &BezPath) -> (Point, Point) {
    let mut start = Point::ZERO;
    let mut end = Point::ZERO;
    for el in p.elements() {
        match el {
            PathEl::MoveTo(q) => {
                start = *q;
                end = *q;
            }
            PathEl::LineTo(q) | PathEl::QuadTo(_, q) | PathEl::CurveTo(_, _, q) => end = *q,
            PathEl::ClosePath => end = start,
        }
    }
    (start, end)
}

/// Pieces drawn twice (two panels' shared edge) kept once.
fn dedupe(pieces: Vec<BezPath>) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = vec![];
    for p in pieces {
        let (a, b) = ends(&p);
        let mid = p.segments().next().map(|s| s.eval(0.5)).unwrap_or(a);
        let dup = out.iter().any(|q| {
            let (c, d) = ends(q);
            let qm = q.segments().next().map(|s| s.eval(0.5)).unwrap_or(c);
            ((a.distance(c) < 0.01 && b.distance(d) < 0.01) || (a.distance(d) < 0.01 && b.distance(c) < 0.01)) && mid.distance(qm) < 0.05
        });
        if !dup {
            out.push(p);
        }
    }
    out
}

/// Pieces joined end to end into continuous lines (cutting tables follow them in one go).
fn chain(mut pieces: Vec<BezPath>) -> Vec<BezPath> {
    let mut out = vec![];
    while let Some(first) = pieces.pop() {
        let mut cur = first;
        loop {
            let (s, e) = ends(&cur);
            if s.distance(e) < 0.01 && cur.elements().len() > 2 {
                break;
            }
            let found = pieces.iter().position(|p| {
                let (a, b) = ends(p);
                a.distance(e) < 0.01 || b.distance(e) < 0.01
            });
            let Some(k) = found else { break };
            let mut next = pieces.remove(k);
            if ends(&next).0.distance(e) >= 0.01 {
                next = next.reverse_subpaths();
            }
            for el in next.elements().iter().skip(1) {
                cur.push(*el);
            }
        }
        let (s, e) = ends(&cur);
        if s.distance(e) < 0.01 && cur.elements().len() > 2 {
            cur.close_path();
        }
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Drawing, rebuilding and exporting

/// Draws a package's net (its bleed, glue areas, creases, cuts and labels) through `a`.
pub fn draw(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, p: &Package, a: Affine, clip: Option<&tiny_skia::Mask>) {
    let net = p.net(ctx.fonts);
    draw_prims(ctx, target, &net.prims, a, clip);
}

/// Draws chart-like pieces (fills, lines, single-line texts) through `a`.
pub fn draw_prims(ctx: &crate::render::Ctx, target: &mut tiny_skia::Pixmap, prims: &[Prim], a: Affine, clip: Option<&tiny_skia::Mask>) {
    use crate::render::{skia_color, skia_xf, to_skia_path};
    let xf = skia_xf(a);
    let faces = crate::chart::Faces::new(ctx.fonts, crate::text::DEFAULT_FAMILY);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    // Hairlines stay visible however far it's zoomed out.
    let scale = a.determinant().abs().sqrt().max(1e-9);
    for p in prims {
        match p {
            Prim::Fill { path, color } => {
                if let Some(sp) = to_skia_path(path) {
                    paint.set_color(skia_color(*color));
                    target.fill_path(&sp, &paint, tiny_skia::FillRule::Winding, xf, clip);
                }
            }
            Prim::Line { path, color, width, dash } => {
                if let Some(sp) = to_skia_path(path) {
                    paint.set_color(skia_color(*color));
                    let w = (*width).max(0.75 / scale);
                    let mut st = tiny_skia::Stroke { width: w as f32, line_cap: tiny_skia::LineCap::Butt, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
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

/// Builds again every package of a document that changed (each frame, before it's drawn).
pub fn rebuild_doc(doc: &mut crate::model::Document, fonts: &FontDb) -> bool {
    let mut changed = false;
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |n| {
                    if let crate::model::Kind::Shape(s) = &mut n.kind {
                        if let crate::model::Geom::Pack(p) = &mut s.geom {
                            changed |= p.rebuild(fonts);
                        }
                    }
                });
            }
        }
    }
    changed
}

fn d_attr(p: &BezPath, a: Affine) -> String {
    let mut q = p.clone();
    q.apply_affine(a);
    q.to_svg()
}

/// The dieline as SVG elements (cut, crease and bleed groups) through `xf`.
pub fn svg(net: &Net, p: &Package, xf: Affine) -> String {
    let hex = |c: Rgba| {
        let [r, g, b, _] = c.to_u8();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let mut out = String::new();
    if !net.bleed_line.is_empty() {
        out.push_str("<g id=\"Sangrado\" fill=\"none\" stroke=\"#e6007e\" stroke-opacity=\"0.5\" stroke-width=\"0.4\" stroke-dasharray=\"1.5 2\">");
        for b in &net.bleed_line {
            out.push_str(&format!("<path d=\"{}\"/>", d_attr(b, xf)));
        }
        out.push_str("</g>");
    }
    out.push_str(&format!("<g id=\"Hendido\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-dasharray=\"{} {}\">", hex(p.crease), p.line_w, p.line_w.max(0.5) * 8.0, p.line_w.max(0.5) * 5.0));
    for c in &net.creases {
        out.push_str(&format!("<path d=\"{}\"/>", d_attr(c, xf)));
    }
    out.push_str("</g>");
    out.push_str(&format!("<g id=\"Corte\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\">", hex(p.cut), p.line_w));
    for c in &net.cuts {
        out.push_str(&format!("<path d=\"{}\"/>", d_attr(c, xf)));
    }
    out.push_str("</g>");
    out
}

/// The dieline alone as an SVG file (millimetres).
pub fn svg_file(net: &Net, p: &Package) -> String {
    let b = net.bounds;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.3}mm\" height=\"{:.3}mm\" viewBox=\"{:.3} {:.3} {:.3} {:.3}\">\n<title>{}</title>\n{}\n</svg>\n",
        b.width() / MM,
        b.height() / MM,
        b.x0,
        b.y0,
        b.width(),
        b.height(),
        p.kind.name(),
        svg(net, p, Affine::IDENTITY)
    )
}

/// The dieline as a DXF drawing (R12, millimetres): layers CORTE, HENDIDO and SANGRADO.
pub fn dxf(net: &Net) -> String {
    let b = net.bounds;
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    out.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n");
    for (name, color) in [("CORTE", 1), ("HENDIDO", 5), ("SANGRADO", 6)] {
        out.push_str(&format!("0\nLAYER\n2\n{name}\n70\n0\n62\n{color}\n6\nCONTINUOUS\n"));
    }
    out.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let lines = |paths: &[BezPath], layer: &str, out: &mut String| {
        for p in paths {
            for sub in flat(p, 0.1) {
                for w in sub.windows(2) {
                    let (x1, y1) = ((w[0].x - b.x0) / MM, (b.y1 - w[0].y) / MM);
                    let (x2, y2) = ((w[1].x - b.x0) / MM, (b.y1 - w[1].y) / MM);
                    out.push_str(&format!("0\nLINE\n8\n{layer}\n10\n{x1:.4}\n20\n{y1:.4}\n30\n0.0\n11\n{x2:.4}\n21\n{y2:.4}\n31\n0.0\n"));
                }
            }
        }
    };
    lines(&net.cuts, "CORTE", &mut out);
    lines(&net.creases, "HENDIDO", &mut out);
    lines(&net.bleed_line, "SANGRADO", &mut out);
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

/// The dieline as a vector PDF: the cut and the creases in spot inks «Corte» and «Hendido» (each
/// prints on its own plate), the page as large as the net.
pub fn pdf(net: &Net, p: &Package) -> Vec<u8> {
    let b = net.bounds;
    let (w, h) = (b.width(), b.height());
    let tr = |q: Point| (q.x - b.x0, h - (q.y - b.y0));
    let path_ops = |paths: &[BezPath], s: &mut String| {
        for pth in paths {
            let mut cur = Point::ZERO;
            for el in pth.elements() {
                match el {
                    PathEl::MoveTo(q) => {
                        let (x, y) = tr(*q);
                        s.push_str(&format!("{x:.3} {y:.3} m\n"));
                        cur = *q;
                    }
                    PathEl::LineTo(q) => {
                        let (x, y) = tr(*q);
                        s.push_str(&format!("{x:.3} {y:.3} l\n"));
                        cur = *q;
                    }
                    PathEl::QuadTo(c, q) => {
                        let c1 = cur + (*c - cur) * (2.0 / 3.0);
                        let c2 = *q + (*c - *q) * (2.0 / 3.0);
                        let ((x1, y1), (x2, y2), (x, y)) = (tr(c1), tr(c2), tr(*q));
                        s.push_str(&format!("{x1:.3} {y1:.3} {x2:.3} {y2:.3} {x:.3} {y:.3} c\n"));
                        cur = *q;
                    }
                    PathEl::CurveTo(c1, c2, q) => {
                        let ((x1, y1), (x2, y2), (x, y)) = (tr(*c1), tr(*c2), tr(*q));
                        s.push_str(&format!("{x1:.3} {y1:.3} {x2:.3} {y2:.3} {x:.3} {y:.3} c\n"));
                        cur = *q;
                    }
                    PathEl::ClosePath => s.push_str("h\n"),
                }
            }
            s.push_str("S\n");
        }
    };
    let lw = p.line_w.max(0.25);
    let mut content = format!("q\n{lw:.3} w 1 J 1 j\n/CS1 CS 1 SCN\n[{:.2} {:.2}] 0 d\n", lw.max(0.5) * 8.0, lw.max(0.5) * 5.0);
    path_ops(&net.creases, &mut content);
    content.push_str("[] 0 d\n/CS0 CS 1 SCN\n");
    path_ops(&net.cuts, &mut content);
    content.push_str("Q\n");
    let cmyk = |c: Rgba| {
        let (r, g, bl) = (c.r as f64, c.g as f64, c.b as f64);
        let k = 1.0 - r.max(g).max(bl);
        let d = (1.0 - k).max(1e-9);
        ((1.0 - r - k) / d, (1.0 - g - k) / d, (1.0 - bl - k) / d, k)
    };
    let sep = |name: &str, c: Rgba| {
        let (cc, m, y, k) = cmyk(c);
        format!("[/Separation /{name} /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [{cc:.3} {m:.3} {y:.3} {k:.3}] /N 1 >>]")
    };
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] /Resources << /ColorSpace << /CS0 5 0 R /CS1 6 0 R >> >> /Contents 4 0 R >>"),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        sep("Corte", p.cut),
        sep("Hendido", p.crease),
        format!("<< /Title ({}) /Producer (PressCraft) >>", p.kind.name().chars().filter(|c| c.is_ascii()).collect::<String>()),
    ];
    let mut out: Vec<u8> = b"%PDF-1.6\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// Whether a polyhedron's (or prism's, pyramid's) net folds shut, every free edge meeting
/// another (the checks).
pub fn folds_shut(net: &Net) -> bool {
    let body: Vec<Panel> = net.panels.iter().filter(|p| !p.glue).cloned().collect();
    // Tabs' parents keep their indices only when tabs come last (they do: added at the end).
    let n = body.len();
    if net.panels[..n].iter().any(|p| p.glue) {
        return false;
    }
    closes(&net.panels[..n], &net.roots)
}
