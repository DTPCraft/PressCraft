//! Snapping, with every kind of target Inkscape offers, chosen in the magnet's list (Pixelmator's
//! look): the boxes of objects (edges, corners, edge midpoints, centres), their paths (anywhere on
//! them, where they cross, corner and smooth nodes, midpoints of straight stretches, the centre of
//! each shape), other points (the centre of turn, text baselines and anchors), the Lienzo
//! (borders, margins, guides, the grid's crossings and lines), alignment with other points (also
//! the nodes of the same path), equal distances between objects, lines that meet a path square or
//! touch it, and the edges of masks and clipping paths.

use crate::app::DocTab;
use crate::model::*;
use kurbo::{ParamCurve, Point, Rect, Vec2};

/// What snaps (saved with the settings).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SnapOpts {
    /// Boxes: their edges, corners, the middle of each edge and their centres.
    pub bounds: bool,
    pub corners: bool,
    pub mids: bool,
    pub centers: bool,
    /// Paths: anywhere on them, where two cross, corner nodes, smooth nodes, the middle of
    /// straight stretches and each shape's own centre.
    pub paths: bool,
    pub crossings: bool,
    pub nodes: bool,
    pub smooth: bool,
    pub line_mids: bool,
    pub obj_mids: bool,
    /// Other points: the selection's centre of turn; text baselines and where text starts.
    pub rot_centers: bool,
    pub baselines: bool,
    /// The Lienzo: its edges and middle, margins (columns, gutters, bleed), guides, the grid's
    /// crossings and its lines (the grid while it shows).
    pub page: bool,
    pub margins: bool,
    pub guides: bool,
    pub grid: bool,
    pub grid_lines: bool,
    /// Lined up across or down with other points; with the other nodes of the same path.
    pub align: bool,
    pub align_self: bool,
    /// The same distance to its neighbours as there is between other objects.
    pub distrib: bool,
    /// A line drawn from a point meets a path square, or touches a curve.
    pub perp: bool,
    pub tangent: bool,
    /// The edges of masks and the paths of clipping masks.
    pub masks: bool,
    pub clips: bool,
    /// Whole points (the pixels of a Pixel document): what doesn't snap to anything lands on
    /// them.
    pub pixels: bool,
    /// Show where it snapped.
    pub show: bool,
    /// How near it has to come to snap, in screen points.
    pub radius: f32,
    /// The magnet's list shows every kind (Avanzado) or the four groups (Sencillo).
    pub advanced: bool,
}

impl Default for SnapOpts {
    fn default() -> Self {
        SnapOpts {
            bounds: true,
            corners: true,
            mids: false,
            centers: true,
            paths: true,
            crossings: true,
            nodes: true,
            smooth: true,
            line_mids: false,
            obj_mids: false,
            rot_centers: false,
            baselines: false,
            page: true,
            margins: true,
            guides: true,
            grid: true,
            grid_lines: true,
            align: true,
            align_self: false,
            distrib: false,
            perp: false,
            tangent: false,
            masks: false,
            clips: false,
            pixels: false,
            show: true,
            radius: 6.0,
            advanced: false,
        }
    }
}

/// One of the options: its name, what it does, and the group it is in.
pub struct SnapItem {
    pub name: &'static str,
    pub help: &'static str,
    pub group: usize,
}

const fn item(name: &'static str, help: &'static str, group: usize) -> SnapItem {
    SnapItem { name, help, group }
}

impl SnapOpts {
    /// Nothing snaps (a start for choosing a few).
    pub fn none() -> SnapOpts {
        let mut o = SnapOpts::default();
        for i in 0..Self::ITEMS.len() - 2 {
            o.set(i, false);
        }
        o
    }

    /// The groups of the advanced list.
    pub const GROUPS: [&'static str; 9] = ["Cajas", "Nodos y trazados", "Otros puntos", "Lienzo", "Alineación y distribución", "Líneas", "Máscaras y recortes", "Precisión", ""];
    /// Every option, in the advanced list's order (by index).
    pub const ITEMS: [SnapItem; 26] = [
        item("Bordes", "Los lados de la caja de cada objeto", 0),
        item("Esquinas", "Las esquinas de la caja de cada objeto", 0),
        item("Puntos medios de los bordes", "El centro de cada lado de la caja de los objetos", 0),
        item("Centros", "El centro de la caja de cada objeto", 0),
        item("Trazados", "Cualquier punto de los trazados de los objetos", 1),
        item("Intersecciones", "Donde se cruzan dos trazados", 1),
        item("Nodos de esquina", "Los nodos donde el trazado hace esquina", 1),
        item("Nodos suaves", "Los nodos donde el trazado sigue curvo, sin esquina", 1),
        item("Puntos medios de las líneas", "El centro de cada tramo recto de los trazados", 1),
        item("Centros de las formas", "El centro de la forma de cada objeto (su centroide)", 1),
        item("Centros de giro", "El punto central de la selección, sobre el que gira", 2),
        item("Líneas base y anclas del texto", "La línea base de cada renglón y el punto donde empieza el texto", 2),
        item("Bordes del Lienzo", "Los bordes del Lienzo y sus líneas centrales", 3),
        item("Márgenes", "Los márgenes, cada columna y su medianil, y el sangrado", 3),
        item("Guías", "Las guías del Lienzo y las de su Lienzo Maestro", 3),
        item("Cuadrícula", "Los cruces de la cuadrícula, mientras se ve", 3),
        item("Líneas de la cuadrícula", "Las líneas de la cuadrícula, mientras se ve", 3),
        item("Alineación", "En línea, en horizontal o en vertical, con los puntos de otros objetos", 4),
        item("Nodos del mismo trazado", "En línea con los demás nodos del trazado que se edita", 4),
        item("Distancias iguales", "A la misma distancia de sus vecinos que hay entre otros objetos", 4),
        item("Perpendiculares", "La línea que se dibuja llega a un trazado en ángulo recto", 5),
        item("Tangentes", "La línea que se dibuja llega a una curva rozándola, como una tangente", 5),
        item("Máscaras", "Los bordes de las máscaras de los objetos", 6),
        item("Recortes", "Los trazados de las máscaras de recorte", 6),
        item("Puntos enteros (píxeles)", "Lo que no se ajusta a nada cae en puntos enteros, o en los píxeles de un documento de píxeles", 7),
        item("Mostrar el ajuste", "Señala el punto o la línea donde se ajusta y qué es", 7),
    ];
    /// The simple list: four groups of options, each turned on or off at once.
    pub const SIMPLE: [(&'static str, &'static str, &'static [usize]); 4] = [
        ("Cajas de los objetos", "Los bordes, esquinas, puntos medios y centros de la caja de cada objeto", &[0, 1, 2, 3]),
        ("Nodos y trazados", "Los trazados, sus cruces, sus nodos, sus puntos medios y otros puntos de los objetos", &[4, 5, 6, 7, 8, 9, 10, 11, 22, 23]),
        ("Lienzo, márgenes, guías y cuadrícula", "Los bordes y el centro del Lienzo, sus márgenes y columnas, las guías y la cuadrícula", &[12, 13, 14, 15, 16]),
        ("Alineación y distribución", "En línea con otros objetos, a distancias iguales, y líneas perpendiculares o tangentes", &[17, 18, 19, 20, 21]),
    ];
    fn slot(&mut self, i: usize) -> &mut bool {
        match i {
            0 => &mut self.bounds,
            1 => &mut self.corners,
            2 => &mut self.mids,
            3 => &mut self.centers,
            4 => &mut self.paths,
            5 => &mut self.crossings,
            6 => &mut self.nodes,
            7 => &mut self.smooth,
            8 => &mut self.line_mids,
            9 => &mut self.obj_mids,
            10 => &mut self.rot_centers,
            11 => &mut self.baselines,
            12 => &mut self.page,
            13 => &mut self.margins,
            14 => &mut self.guides,
            15 => &mut self.grid,
            16 => &mut self.grid_lines,
            17 => &mut self.align,
            18 => &mut self.align_self,
            19 => &mut self.distrib,
            20 => &mut self.perp,
            21 => &mut self.tangent,
            22 => &mut self.masks,
            23 => &mut self.clips,
            24 => &mut self.pixels,
            _ => &mut self.show,
        }
    }
    pub fn get(&self, i: usize) -> bool {
        let mut c = *self;
        *c.slot(i)
    }
    pub fn set(&mut self, i: usize, v: bool) {
        *self.slot(i) = v;
    }
    pub fn flip(&mut self, i: usize) {
        let v = self.slot(i);
        *v = !*v;
    }
    /// A group of the simple list is on when any of its options is.
    pub fn group_on(&self, g: usize) -> bool {
        Self::SIMPLE[g].2.iter().any(|i| self.get(*i))
    }
    pub fn set_group(&mut self, g: usize, on: bool) {
        for i in Self::SIMPLE[g].2 {
            self.set(*i, on);
        }
        // Turned on as a group, the rarely wanted ones stay as they were chosen in the advanced
        // list: only the usual ones come on.
        if on && g == 0 {
            self.mids = false;
        }
        if on && g == 1 {
            self.line_mids = false;
            self.obj_mids = false;
            self.rot_centers = false;
            self.baselines = false;
            self.masks = false;
            self.clips = false;
        }
        if on && g == 3 {
            self.align_self = false;
            self.perp = false;
            self.tangent = false;
        }
    }
}

/// What a snap landed on (shown beside the point).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Edge,
    Corner,
    EdgeMid,
    Center,
    Path,
    Crossing,
    Cusp,
    Smooth,
    LineMid,
    ShapeMid,
    Pivot,
    Baseline,
    TextAnchor,
    Page,
    Margin,
    Guide,
    GridPoint,
    GridLine,
    Align,
    SamePath,
    Distance,
    Perpendicular,
    Tangent,
    Mask,
    Clip,
}

impl SnapKind {
    pub fn name(self) -> &'static str {
        match self {
            SnapKind::Edge => "Borde",
            SnapKind::Corner => "Esquina",
            SnapKind::EdgeMid => "Punto medio del borde",
            SnapKind::Center => "Centro",
            SnapKind::Path => "Trazado",
            SnapKind::Crossing => "Intersección",
            SnapKind::Cusp => "Nodo de esquina",
            SnapKind::Smooth => "Nodo suave",
            SnapKind::LineMid => "Punto medio de la línea",
            SnapKind::ShapeMid => "Centro de la forma",
            SnapKind::Pivot => "Centro de giro",
            SnapKind::Baseline => "Línea base",
            SnapKind::TextAnchor => "Inicio del texto",
            SnapKind::Page => "Borde del Lienzo",
            SnapKind::Margin => "Margen",
            SnapKind::Guide => "Guía",
            SnapKind::GridPoint => "Cuadrícula",
            SnapKind::GridLine => "Línea de la cuadrícula",
            SnapKind::Align => "Alineación",
            SnapKind::SamePath => "Nodo del mismo trazado",
            SnapKind::Distance => "Distancia igual",
            SnapKind::Perpendicular => "Perpendicular",
            SnapKind::Tangent => "Tangente",
            SnapKind::Mask => "Máscara",
            SnapKind::Clip => "Recorte",
        }
    }
}

/// Where a point snapped: the point, the lines it landed on (across: x), the point target it
/// landed on, and what that was.
#[derive(Clone, Debug, Default)]
pub struct SnapHit {
    pub at: Point,
    pub lines: Vec<(bool, f64)>,
    pub node: Option<Point>,
    pub kind: Option<SnapKind>,
}

/// What can be snapped to on a page.
pub struct SnapTargets {
    /// Lines across (x) and down (y), each with what it is.
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    xk: Vec<SnapKind>,
    yk: Vec<SnapKind>,
    /// Points, each with what it is.
    pub pts: Vec<Point>,
    pk: Vec<SnapKind>,
    /// The outlines of the objects, flattened (object index, a, b): anywhere on a path, where
    /// two cross, perpendicular and tangent lines.
    segs: Vec<(usize, Point, Point, SnapKind)>,
    /// The other objects' boxes (equal distances).
    boxes: Vec<Rect>,
    /// The grid's step and origin (the page's rulers' zero), and whether its crossings and its
    /// lines snap.
    pub grid: Option<(f64, Point)>,
    grid_pts: bool,
    grid_lines: bool,
    /// What positions are rounded to (whole points or pixels), when asked.
    pub unit: Option<f64>,
    on: SnapOpts,
    /// Inclined guides: a point each passes through and its direction.
    slants: Vec<(Point, Vec2)>,
}

/// The nodes of an outline with whether each is smooth (its two tangents in line), and the
/// middle of each straight stretch.
fn outline_points(b: &kurbo::BezPath, nodes: &mut Vec<(Point, bool)>, line_mids: &mut Vec<Point>) {
    let mut segs: Vec<kurbo::PathSeg> = vec![];
    let mut sub_starts: Vec<usize> = vec![];
    let mut closed: Vec<bool> = vec![];
    for el in b.elements() {
        if matches!(el, kurbo::PathEl::MoveTo(_)) {
            sub_starts.push(segs.len());
            closed.push(false);
        }
        if matches!(el, kurbo::PathEl::ClosePath) {
            if let Some(c) = closed.last_mut() {
                *c = true;
            }
        }
    }
    for s in b.segments() {
        segs.push(s);
    }
    let tangent_in = |s: &kurbo::PathSeg| -> Vec2 {
        match s {
            kurbo::PathSeg::Line(l) => l.p1 - l.p0,
            kurbo::PathSeg::Quad(q) => if q.p2.distance(q.p1) > 1e-9 { q.p2 - q.p1 } else { q.p2 - q.p0 },
            kurbo::PathSeg::Cubic(c) => if c.p3.distance(c.p2) > 1e-9 { c.p3 - c.p2 } else if c.p3.distance(c.p1) > 1e-9 { c.p3 - c.p1 } else { c.p3 - c.p0 },
        }
    };
    let tangent_out = |s: &kurbo::PathSeg| -> Vec2 {
        match s {
            kurbo::PathSeg::Line(l) => l.p1 - l.p0,
            kurbo::PathSeg::Quad(q) => if q.p1.distance(q.p0) > 1e-9 { q.p1 - q.p0 } else { q.p2 - q.p0 },
            kurbo::PathSeg::Cubic(c) => if c.p1.distance(c.p0) > 1e-9 { c.p1 - c.p0 } else if c.p2.distance(c.p0) > 1e-9 { c.p2 - c.p0 } else { c.p3 - c.p0 },
        }
    };
    let smooth = |a: Vec2, b: Vec2| -> bool {
        let (la, lb) = (a.hypot(), b.hypot());
        la > 1e-9 && lb > 1e-9 && a.dot(b) / (la * lb) > 0.9986
    };
    // Subpaths by their segment ranges.
    let mut bounds: Vec<(usize, usize, bool)> = vec![];
    for (k, &s0) in sub_starts.iter().enumerate() {
        let s1 = sub_starts.get(k + 1).copied().unwrap_or(segs.len());
        bounds.push((s0, s1, closed.get(k).copied().unwrap_or(false)));
    }
    for (s0, s1, closed) in bounds {
        if s1 <= s0 {
            continue;
        }
        let n = s1 - s0;
        for i in 0..n {
            let s = &segs[s0 + i];
            let start = s.eval(0.0);
            // The node at the start of this segment: smooth when the one before leads into it in
            // line (an open path's first node is a corner).
            let prev = if i > 0 { Some(&segs[s0 + i - 1]) } else if closed { Some(&segs[s1 - 1]) } else { None };
            let sm = prev.is_some_and(|p| smooth(tangent_in(p), tangent_out(s)));
            nodes.push((start, sm));
            if let kurbo::PathSeg::Line(l) = s {
                line_mids.push(l.p0.midpoint(l.p1));
            }
        }
        if !closed {
            nodes.push((segs[s1 - 1].eval(1.0), false));
        }
    }
}

/// The centre of a shape's area (its centroid), from its outline flattened.
fn centroid(b: &kurbo::BezPath) -> Option<Point> {
    let mut pts: Vec<Point> = vec![];
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    let mut flush = |pts: &mut Vec<Point>| {
        if pts.len() >= 3 {
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                let c = p.x * q.y - q.x * p.y;
                a += c;
                cx += (p.x + q.x) * c;
                cy += (p.y + q.y) * c;
            }
        }
        pts.clear();
    };
    kurbo::flatten(b.iter(), 0.5, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            flush(&mut pts);
            pts.push(p);
        }
        kurbo::PathEl::LineTo(p) => pts.push(p),
        _ => {}
    });
    flush(&mut pts);
    (a.abs() > 1e-9).then(|| Point::new(cx / (3.0 * a), cy / (3.0 * a)))
}

fn outline_of(n: &Node) -> Option<kurbo::BezPath> {
    match &n.kind {
        Kind::Shape(s) => Some(s.xf.a() * s.geom.to_bez()),
        _ => None,
    }
}

/// What snaps on page `page` with the options `o` (the objects in `skip` left out); the grid
/// only while it shows.
pub fn snap_targets(tab: &DocTab, page: usize, skip: &[u64], o: &SnapOpts, grid_shown: bool) -> SnapTargets {
    let mut t = SnapTargets { xs: vec![], ys: vec![], xk: vec![], yk: vec![], pts: vec![], pk: vec![], segs: vec![], boxes: vec![], grid: None, grid_pts: false, grid_lines: false, unit: None, on: *o, slants: vec![] };
    let Some(p) = tab.pages().get(page) else { return t };
    let lx = |t: &mut SnapTargets, v: f64, k: SnapKind| {
        t.xs.push(v);
        t.xk.push(k);
    };
    let ly = |t: &mut SnapTargets, v: f64, k: SnapKind| {
        t.ys.push(v);
        t.yk.push(k);
    };
    if o.page {
        for v in [0.0, p.w / 2.0, p.w] {
            lx(&mut t, v, SnapKind::Page);
        }
        for v in [0.0, p.h / 2.0, p.h] {
            ly(&mut t, v, SnapKind::Page);
        }
    }
    if o.margins {
        let [tm, l, b, r] = p.margins;
        let (l, r) = if !tab.masters_view && tab.doc.is_left_page(page) { (r, l) } else { (l, r) };
        lx(&mut t, l, SnapKind::Margin);
        lx(&mut t, p.w - r, SnapKind::Margin);
        ly(&mut t, tm, SnapKind::Margin);
        ly(&mut t, p.h - b, SnapKind::Margin);
        if p.columns > 1 {
            let n = p.columns as f64;
            let cw = (p.w - l - r - p.gutter * (n - 1.0)) / n;
            for c in 1..p.columns {
                let x0 = l + c as f64 * (cw + p.gutter) - p.gutter;
                lx(&mut t, x0, SnapKind::Margin);
                lx(&mut t, x0 + p.gutter, SnapKind::Margin);
            }
        }
        let bleed = tab.doc.bleed;
        if bleed > 0.0 {
            lx(&mut t, -bleed, SnapKind::Margin);
            lx(&mut t, p.w + bleed, SnapKind::Margin);
            ly(&mut t, -bleed, SnapKind::Margin);
            ly(&mut t, p.h + bleed, SnapKind::Margin);
        }
    }
    if o.guides {
        let master = if tab.masters_view { None } else { p.master.and_then(|m| tab.doc.masters.get(m)) };
        for g in p.guides.iter().chain(master.map(|m| m.guides.iter()).into_iter().flatten()) {
            if g.inclined() {
                t.slants.push((g.center(), g.dir()));
            } else if g.vertical {
                lx(&mut t, g.pos, SnapKind::Guide);
            } else {
                ly(&mut t, g.pos, SnapKind::Guide);
            }
        }
    }
    // The objects: their boxes, outlines, nodes and centres.
    let mut obj_pts: Vec<(Point, SnapKind)> = vec![];
    let mut obj_index = 0usize;
    for layer in &p.layers {
        let items: Vec<&Node> = if layer.is_group() { layer.children.iter().collect() } else { vec![layer] };
        for c in items {
            if skip.contains(&c.id) || !c.visible {
                continue;
            }
            if let Some(b) = c.page_bounds() {
                t.boxes.push(b);
                if o.bounds {
                    lx(&mut t, b.x0, SnapKind::Edge);
                    lx(&mut t, b.x1, SnapKind::Edge);
                    ly(&mut t, b.y0, SnapKind::Edge);
                    ly(&mut t, b.y1, SnapKind::Edge);
                }
                if o.corners {
                    for q in [Point::new(b.x0, b.y0), Point::new(b.x1, b.y0), Point::new(b.x1, b.y1), Point::new(b.x0, b.y1)] {
                        obj_pts.push((q, SnapKind::Corner));
                    }
                }
                if o.mids {
                    for q in [Point::new(b.center().x, b.y0), Point::new(b.x1, b.center().y), Point::new(b.center().x, b.y1), Point::new(b.x0, b.center().y)] {
                        obj_pts.push((q, SnapKind::EdgeMid));
                    }
                }
                if o.centers {
                    obj_pts.push((b.center(), SnapKind::Center));
                }
            }
            // Masks: the edges of the picture that masks the object.
            if o.masks {
                if let Some(m) = &c.mask {
                    let r = Rect::new(0.0, 0.0, m.raster.w() as f64, m.raster.h() as f64);
                    let a = m.xf.a();
                    let q = [a * Point::new(r.x0, r.y0), a * Point::new(r.x1, r.y0), a * Point::new(r.x1, r.y1), a * Point::new(r.x0, r.y1)];
                    for i in 0..4 {
                        obj_pts.push((q[i], SnapKind::Mask));
                        t.segs.push((obj_index, q[i], q[(i + 1) % 4], SnapKind::Mask));
                    }
                }
            }
            let mut stack: Vec<&Node> = vec![c];
            while let Some(n) = stack.pop() {
                stack.extend(n.children.iter().filter(|k| k.visible));
                let Some(out) = outline_of(n) else { continue };
                let clip = matches!(&n.kind, Kind::Shape(s) if s.frame && !n.children.is_empty());
                if clip && !o.clips {
                    continue;
                }
                let (pk_cusp, pk_smooth, pk_path) = if clip { (SnapKind::Clip, SnapKind::Clip, SnapKind::Clip) } else { (SnapKind::Cusp, SnapKind::Smooth, SnapKind::Path) };
                if o.nodes || o.smooth || o.line_mids || o.align {
                    let (mut ns, mut mids) = (vec![], vec![]);
                    outline_points(&out, &mut ns, &mut mids);
                    for (q, sm) in ns {
                        obj_pts.push((q, if sm { pk_smooth } else { pk_cusp }));
                    }
                    if o.line_mids {
                        obj_pts.extend(mids.into_iter().map(|q| (q, SnapKind::LineMid)));
                    }
                }
                if o.obj_mids {
                    if let Some(q) = centroid(&out) {
                        obj_pts.push((q, SnapKind::ShapeMid));
                    }
                }
                if (o.paths || o.crossings || o.perp || o.tangent || clip) && t.segs.len() < 40000 {
                    let mut last: Option<Point> = None;
                    kurbo::flatten(out.iter(), 0.25, |el| match el {
                        kurbo::PathEl::MoveTo(q) => last = Some(q),
                        kurbo::PathEl::LineTo(q) => {
                            if let Some(a) = last {
                                if a.distance(q) > 1e-9 {
                                    t.segs.push((obj_index, a, q, pk_path));
                                }
                            }
                            last = Some(q);
                        }
                        _ => {}
                    });
                }
                if obj_pts.len() > 20000 {
                    break;
                }
            }
            // Text: each line's baseline and where the text starts.
            if o.baselines {
                if let Kind::Text(td) = &c.kind {
                    if let Some(fl) = tab.layouts.get(&td.story).and_then(|l| l.frame(c.id)) {
                        let a = td.xf.a();
                        let upright = a.as_coeffs()[1].abs() < 1e-9 && a.as_coeffs()[2].abs() < 1e-9;
                        for (k, l) in fl.lines.iter().enumerate() {
                            let x0 = l.carets.first().copied().unwrap_or(0.0);
                            let anchor = a * Point::new(x0, l.baseline);
                            if k == 0 {
                                obj_pts.push((anchor, SnapKind::TextAnchor));
                            }
                            if upright {
                                ly(&mut t, anchor.y, SnapKind::Baseline);
                            }
                        }
                    }
                }
            }
            obj_index += 1;
        }
    }
    // The centre of turn of the selection.
    if o.rot_centers {
        if let Some(q) = tab.pivot_point().filter(|_| tab.sel_page() == Some(page)) {
            obj_pts.push((q, SnapKind::Pivot));
        }
    }
    // Alignment: the points of the objects, lined up across and down.
    if o.align {
        for (q, _) in obj_pts.iter().take(3000) {
            lx(&mut t, q.x, SnapKind::Align);
            ly(&mut t, q.y, SnapKind::Align);
        }
    }
    // Alignment with the other nodes of the paths being edited (left out of the targets).
    if o.align_self {
        for id in skip {
            if let Some(n) = tab.doc.get(*id) {
                if let Some(out) = outline_of(n) {
                    let (mut ns, mut mids) = (vec![], vec![]);
                    outline_points(&out, &mut ns, &mut mids);
                    for (q, _) in ns.into_iter().take(2000) {
                        lx(&mut t, q.x, SnapKind::SamePath);
                        ly(&mut t, q.y, SnapKind::SamePath);
                    }
                }
            }
        }
    }
    for (q, k) in obj_pts {
        // Kinds turned off only fed the alignment.
        let wanted = match k {
            SnapKind::Cusp => o.nodes,
            SnapKind::Smooth => o.smooth,
            _ => true,
        };
        if wanted {
            t.pts.push(q);
            t.pk.push(k);
        }
    }
    t.grid = ((o.grid || o.grid_lines) && grid_shown).then(|| (tab.doc.look.grid_size.max(0.25), p.zero()));
    t.grid_pts = o.grid;
    t.grid_lines = o.grid_lines;
    t.unit = o.pixels.then(|| if tab.doc.kind == DocKind::Pixel { 72.0 / tab.doc.dpi.max(1.0) } else { 1.0 });
    t
}

/// The point of segment a–b nearest to `p`.
fn nearest_on(a: Point, b: Point, p: Point) -> Point {
    let d = b - a;
    let l2 = d.hypot2();
    if l2 < 1e-18 {
        return a;
    }
    let u = ((p - a).dot(d) / l2).clamp(0.0, 1.0);
    a + d * u
}

/// Where segments a–b and c–d cross, if they do.
fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s);
    if den.abs() < 1e-12 {
        return None;
    }
    let u = (c - a).cross(s) / den;
    let v = (c - a).cross(r) / den;
    ((-1e-9..=1.0 + 1e-9).contains(&u) && (-1e-9..=1.0 + 1e-9).contains(&v)).then(|| a + r * u)
}

impl SnapTargets {
    /// The nearest line to `v` within `tol` on one axis (across: x), the grid's among them.
    fn axis(&self, across: bool, v: f64, tol: f64) -> Option<(f64, SnapKind)> {
        let (cands, kinds) = if across { (&self.xs, &self.xk) } else { (&self.ys, &self.yk) };
        let mut best: Option<(f64, SnapKind)> = None;
        for (i, c) in cands.iter().enumerate() {
            let d = (c - v).abs();
            if d <= tol && best.map(|b| d < (b.0 - v).abs()).unwrap_or(true) {
                best = Some((*c, kinds.get(i).copied().unwrap_or(SnapKind::Align)));
            }
        }
        if let (Some((step, z)), true) = (self.grid, self.grid_lines) {
            let o = if across { z.x } else { z.y };
            let g = o + ((v - o) / step).round() * step;
            if (g - v).abs() <= tol && best.map(|b| (g - v).abs() < (b.0 - v).abs()).unwrap_or(true) {
                best = Some((g, SnapKind::GridLine));
            }
        }
        best
    }
    fn round(&self, v: f64) -> f64 {
        self.unit.map(|u| (v / u).round() * u).unwrap_or(v)
    }
    /// The nearest point target to `p` within `tol`.
    fn near_point(&self, p: Point, tol: f64) -> Option<(Point, SnapKind, f64)> {
        let mut best: Option<(Point, SnapKind, f64)> = None;
        for (i, q) in self.pts.iter().enumerate() {
            let d = q.distance(p);
            if d <= tol && best.map(|b| d < b.2).unwrap_or(true) {
                best = Some((*q, self.pk.get(i).copied().unwrap_or(SnapKind::Cusp), d));
            }
        }
        // The grid's crossings.
        if let (Some((step, z)), true) = (self.grid, self.grid_pts) {
            let g = Point::new(z.x + ((p.x - z.x) / step).round() * step, z.y + ((p.y - z.y) / step).round() * step);
            let d = g.distance(p);
            if d <= tol && best.map(|b| d < b.2).unwrap_or(true) {
                best = Some((g, SnapKind::GridPoint, d));
            }
        }
        best
    }
    /// The segments of outlines that come within `reach` of `p`.
    fn segs_near(&self, p: Point, reach: f64) -> Vec<&(usize, Point, Point, SnapKind)> {
        self.segs.iter().filter(|(_, a, b, _)| nearest_on(*a, *b, p).distance(p) <= reach).collect()
    }
    /// A point snapped: onto a point target (nodes, corners, centres, crossings, the grid's
    /// crossings) when one is near, else onto a line drawn from `from` meeting a path square or
    /// touching it, else onto a path, else each axis on its own (lines, alignment, the grid's
    /// lines), then onto whole units when asked.
    pub fn snap(&self, p: Point, tol: f64, from: Option<Point>) -> SnapHit {
        if let Some((q, k, _)) = self.near_point(p, tol) {
            return SnapHit { at: q, lines: vec![], node: Some(q), kind: Some(k) };
        }
        let near = if self.on.paths || self.on.crossings || self.on.perp || self.on.tangent || self.on.clips || self.on.masks { self.segs_near(p, tol * 2.0) } else { vec![] };
        // Where two outlines cross.
        if self.on.crossings && near.len() >= 2 {
            let mut best: Option<(Point, f64)> = None;
            for i in 0..near.len().min(400) {
                for j in i + 1..near.len().min(400) {
                    let (a, b) = (near[i], near[j]);
                    // Neighbouring pieces of one outline meet at their ends: not a crossing.
                    if a.0 == b.0 && (a.2.distance(b.1) < 1e-9 || b.2.distance(a.1) < 1e-9 || a.1.distance(b.1) < 1e-9 || a.2.distance(b.2) < 1e-9) {
                        continue;
                    }
                    if let Some(x) = crossing(a.1, a.2, b.1, b.2) {
                        let d = x.distance(p);
                        if d <= tol && best.map(|b| d < b.1).unwrap_or(true) {
                            best = Some((x, d));
                        }
                    }
                }
            }
            if let Some((x, _)) = best {
                return SnapHit { at: x, lines: vec![], node: Some(x), kind: Some(SnapKind::Crossing) };
            }
        }
        // A line from `from` that meets a path square, or touches a curve.
        if let Some(f) = from {
            let mut best: Option<(Point, f64, SnapKind)> = None;
            if self.on.perp {
                for (_, a, b, _) in &near {
                    let d = *b - *a;
                    let l2 = d.hypot2();
                    if l2 < 1e-12 {
                        continue;
                    }
                    let u = (f - *a).dot(d) / l2;
                    if !(0.0..=1.0).contains(&u) {
                        continue;
                    }
                    let foot = *a + d * u;
                    let dist = foot.distance(p);
                    if dist <= tol && foot.distance(f) > 1e-6 && best.map(|b| dist < b.1).unwrap_or(true) {
                        best = Some((foot, dist, SnapKind::Perpendicular));
                    }
                }
            }
            if self.on.tangent {
                for w in near.windows(2) {
                    let ((oa, a0, a1, _), (ob, b0, b1, _)) = (w[0], w[1]);
                    if oa != ob || a1.distance(*b0) > 1e-9 {
                        continue;
                    }
                    let v = *a1 - f;
                    let (c0, c1) = ((*a1 - *a0).cross(v), (*b1 - *b0).cross(v));
                    if c0 * c1 <= 0.0 && (c0 != 0.0 || c1 != 0.0) {
                        let dist = a1.distance(p);
                        if dist <= tol && best.map(|b| dist < b.1).unwrap_or(true) {
                            best = Some((*a1, dist, SnapKind::Tangent));
                        }
                    }
                }
            }
            if let Some((q, _, k)) = best {
                return SnapHit { at: q, lines: vec![], node: Some(q), kind: Some(k) };
            }
        }
        // Anywhere on a path (or a clipping path, or a mask's edge).
        if !near.is_empty() {
            let mut best: Option<(Point, f64, SnapKind)> = None;
            for (_, a, b, k) in &near {
                let wanted = match k {
                    SnapKind::Clip => self.on.clips,
                    SnapKind::Mask => self.on.masks,
                    _ => self.on.paths,
                };
                if !wanted {
                    continue;
                }
                let q = nearest_on(*a, *b, p);
                let d = q.distance(p);
                if d <= tol && best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some((q, d, *k));
                }
            }
            if let Some((q, _, k)) = best {
                // A path and a line across meet exactly where both are.
                return SnapHit { at: q, lines: vec![], node: Some(q), kind: Some(k) };
            }
        }
        // An inclined guide: its point nearest (where a line across or down meets it, when one
        // is near too).
        if let Some(h) = self.slant(p, tol) {
            return h;
        }
        let mut out = p;
        let mut lines = vec![];
        let mut kind = None;
        match self.axis(true, p.x, tol) {
            Some((x, k)) => {
                out.x = x;
                lines.push((true, x));
                kind = Some(k);
            }
            None => out.x = self.round(p.x),
        }
        match self.axis(false, p.y, tol) {
            Some((y, k)) => {
                out.y = y;
                lines.push((false, y));
                kind = kind.or(Some(k));
            }
            None => out.y = self.round(p.y),
        }
        SnapHit { at: out, lines, node: None, kind }
    }
    /// `p` onto the nearest inclined guide within `tol`: where a line across or down near it meets
    /// the guide, else the guide's point nearest to `p`.
    fn slant(&self, p: Point, tol: f64) -> Option<SnapHit> {
        let near = |c: Point, d: Vec2| c + d * (p - c).dot(d);
        let (c, d) = self.slants.iter().copied().filter(|(c, d)| near(*c, *d).distance(p) <= tol).min_by(|a, b| near(a.0, a.1).distance(p).total_cmp(&near(b.0, b.1).distance(p)))?;
        let q = near(c, d);
        for across in [true, false] {
            let dv = if across { d.x } else { d.y };
            if let (Some((v, _)), true) = (self.axis(across, if across { q.x } else { q.y }, tol), dv.abs() > 1e-9) {
                let r = c + d * ((v - if across { c.x } else { c.y }) / dv);
                if r.distance(p) <= tol * 1.5 {
                    return Some(SnapHit { at: r, lines: vec![(across, v)], node: Some(r), kind: Some(SnapKind::Guide) });
                }
            }
        }
        Some(SnapHit { at: q, lines: vec![], node: Some(q), kind: Some(SnapKind::Guide) })
    }
    /// A point snapped (see `snap`): the point, the lines it landed on and the point target.
    pub fn point(&self, p: Point, tol: f64) -> (Point, Vec<(bool, f64)>, Option<Point>) {
        let h = self.snap(p, tol, None);
        (h.at, h.lines, h.node)
    }
    /// A box (`moving`, moved by `delta`) snapped: its corners, the middles of its edges (when
    /// they snap) and its centre onto point targets, else its edges and middle onto lines, or at
    /// the same distance from its neighbours as there is between others (then onto whole units
    /// when asked).
    pub fn moved(&self, moving: Rect, delta: Vec2, tol: f64) -> (Vec2, Vec<(bool, f64)>, Option<Point>) {
        let h = self.moved_ex(moving, delta, tol);
        (h.0, h.1, h.2)
    }
    pub fn moved_ex(&self, moving: Rect, delta: Vec2, tol: f64) -> (Vec2, Vec<(bool, f64)>, Option<Point>, Option<SnapKind>) {
        let m = moving + delta;
        let mut refs = vec![Point::new(m.x0, m.y0), Point::new(m.x1, m.y0), Point::new(m.x1, m.y1), Point::new(m.x0, m.y1), m.center()];
        if self.on.mids {
            refs.extend([Point::new(m.center().x, m.y0), Point::new(m.x1, m.center().y), Point::new(m.center().x, m.y1), Point::new(m.x0, m.center().y)]);
        }
        let mut near: Option<(f64, Vec2, Point, SnapKind)> = None;
        for &r in &refs {
            if let Some((q, k, d)) = self.near_point(r, tol) {
                if near.map(|b| d < b.0).unwrap_or(true) {
                    near = Some((d, q - r, q, k));
                }
            }
        }
        if let Some((_, d, q, k)) = near {
            return (delta + d, vec![], Some(q), Some(k));
        }
        // A corner, an edge's middle or the centre onto an inclined guide.
        let mut slant: Option<(f64, Vec2)> = None;
        for &r in &refs {
            for (c, d) in &self.slants {
                let q = *c + *d * (r - *c).dot(*d);
                let dist = q.distance(r);
                if dist <= tol && slant.is_none_or(|b| dist < b.0) {
                    slant = Some((dist, q - r));
                }
            }
        }
        if let Some((_, d)) = slant {
            return (delta + d, vec![], None, Some(SnapKind::Guide));
        }
        let best = |across: bool, edges: [f64; 3]| -> Option<(f64, f64, SnapKind)> {
            let mut b: Option<(f64, f64, SnapKind)> = None;
            for e in edges {
                if let Some((c, k)) = self.axis(across, e, tol) {
                    let d = c - e;
                    if b.map(|x| d.abs() < x.0.abs()).unwrap_or(true) {
                        b = Some((d, c, k));
                    }
                }
            }
            b
        };
        let mut out = delta;
        let mut lines = vec![];
        let mut kind = None;
        let (dx, dy) = if self.on.distrib { (self.equal_gap(m, true, tol), self.equal_gap(m, false, tol)) } else { (None, None) };
        match (best(true, [m.x0, m.center().x, m.x1]), dx) {
            (Some((d, c, k)), g) if g.is_none_or(|g| d.abs() <= g.abs()) => {
                out.x += d;
                lines.push((true, c));
                kind = Some(k);
            }
            (_, Some(g)) => {
                out.x += g;
                kind = Some(SnapKind::Distance);
            }
            _ => out.x += self.round(m.x0) - m.x0,
        }
        match (best(false, [m.y0, m.center().y, m.y1]), dy) {
            (Some((d, c, k)), g) if g.is_none_or(|g| d.abs() <= g.abs()) => {
                out.y += d;
                lines.push((false, c));
                kind = kind.or(Some(k));
            }
            (_, Some(g)) => {
                out.y += g;
                kind = Some(SnapKind::Distance);
            }
            _ => out.y += self.round(m.y0) - m.y0,
        }
        (out, lines, None, kind)
    }
    /// How far box `m` should move along one axis (across: x) to stand as far from a neighbour
    /// as other objects in its row (or column) stand from each other, or midway between two.
    fn equal_gap(&self, m: Rect, across: bool, tol: f64) -> Option<f64> {
        let (lo, hi, a0, a1) = if across { (m.x0, m.x1, m.y0, m.y1) } else { (m.y0, m.y1, m.x0, m.x1) };
        // The objects in the same row (or column).
        let mut row: Vec<(f64, f64)> = self
            .boxes
            .iter()
            .filter(|b| {
                let (b0, b1) = if across { (b.y0, b.y1) } else { (b.x0, b.x1) };
                b1 > a0 && b0 < a1
            })
            .map(|b| if across { (b.x0, b.x1) } else { (b.y0, b.y1) })
            .collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut gaps: Vec<f64> = vec![];
        for w in row.windows(2) {
            let g = w[1].0 - w[0].1;
            if g > 0.5 && !gaps.iter().any(|x| (x - g).abs() < 0.01) {
                gaps.push(g);
            }
        }
        let size = hi - lo;
        let mut best: Option<f64> = None;
        let mut consider = |to: f64| {
            let d = to - lo;
            if d.abs() <= tol && best.map(|b| d.abs() < b.abs()).unwrap_or(true) {
                best = Some(d);
            }
        };
        for (b0, b1) in &row {
            for g in &gaps {
                if *b1 <= lo + tol {
                    consider(b1 + g);
                }
                if *b0 >= hi - tol {
                    consider(b0 - g - size);
                }
            }
        }
        // Midway between a neighbour on each side.
        for (_, l1) in row.iter().filter(|b| b.1 <= lo + tol) {
            for (r0, _) in row.iter().filter(|b| b.0 >= hi - tol) {
                if r0 - l1 > size {
                    consider((l1 + r0 - size) / 2.0);
                }
            }
        }
        best
    }
}
