//! Boolean operations on shapes (Vector › Geometría; Illustrator's Pathfinder, InDesign's
//! Buscatrazos): add, subtract, intersect, exclude and divide. Shapes are flattened to polygons
//! in page space, combined with i_overlay, and fitted back to smooth Bézier curves.

use crate::model::{Geom, Kind, Node};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use kurbo::{Affine, BezPath};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Add,
    Subtract,
    Intersect,
    Xor,
    Divide,
}

impl BoolOp {
    pub fn name(self) -> &'static str {
        match self {
            BoolOp::Add => "Añadir",
            BoolOp::Subtract => "Sustraer",
            BoolOp::Intersect => "Formar intersección",
            BoolOp::Xor => "Excluir superposición",
            BoolOp::Divide => "Dividir",
        }
    }
}

type Contours = Vec<Vec<[f64; 2]>>;

/// The outline of a shape node in page space, flattened.
pub fn node_contours(n: &Node) -> Option<Contours> {
    let (bez, xf): (BezPath, Affine) = match &n.kind {
        Kind::Shape(s) => (s.geom.to_bez(), s.xf.a()),
        Kind::Text(t) => (kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, t.w, t.h), 0.1), t.xf.a()),
        Kind::Pixel(p) => (kurbo::Shape::to_path(&p.local_bounds(), 0.1), p.xf.a()),
        _ => return None,
    };
    let mut path = bez;
    path.apply_affine(xf);
    Some(flatten(&path))
}

pub fn flatten(path: &BezPath) -> Contours {
    let mut out: Contours = vec![];
    let mut cur: Vec<[f64; 2]> = vec![];
    kurbo::flatten(path.elements().iter().cloned(), 0.08, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            if cur.len() > 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            cur.push([p.x, p.y]);
        }
        kurbo::PathEl::LineTo(p) => cur.push([p.x, p.y]),
        kurbo::PathEl::ClosePath => {
            if cur.len() > 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        _ => {}
    });
    if cur.len() > 2 {
        out.push(cur);
    }
    out
}

fn to_bez(shapes: &[Vec<Vec<[f64; 2]>>]) -> BezPath {
    let mut b = BezPath::new();
    for shape in shapes {
        for c in shape {
            if c.len() < 3 {
                continue;
            }
            b.move_to((c[0][0], c[0][1]));
            for p in &c[1..] {
                b.line_to((p[0], p[1]));
            }
            b.close_path();
        }
    }
    // Fit smooth curves back where the polygon came from curves; corners stay corners.
    // Flattened curves bend a few degrees per vertex; real corners turn much more.
    let opts = kurbo::simplify::SimplifyOptions::default().angle_thresh(0.25);
    let simplified = kurbo::simplify::simplify_bezpath(b.elements().iter().cloned(), 0.12, &opts);
    if simplified.elements().is_empty() {
        b
    } else {
        simplified
    }
}

fn op(a: &Contours, b: &Contours, rule: OverlayRule) -> Vec<Vec<Vec<[f64; 2]>>> {
    a.overlay(b, rule, FillRule::NonZero)
}

fn shapes_to_contours(s: &[Vec<Vec<[f64; 2]>>]) -> Contours {
    s.iter().flat_map(|shape| shape.iter().cloned()).collect()
}

/// Combines shapes (bottom first, as stacked). Returns the resulting paths in page space.
pub fn run(kind: BoolOp, items: &[Contours]) -> Vec<BezPath> {
    if items.len() < 2 {
        return vec![];
    }
    match kind {
        BoolOp::Add | BoolOp::Intersect | BoolOp::Xor => {
            let rule = match kind {
                BoolOp::Add => OverlayRule::Union,
                BoolOp::Intersect => OverlayRule::Intersect,
                _ => OverlayRule::Xor,
            };
            let mut acc = items[0].clone();
            for it in &items[1..] {
                acc = shapes_to_contours(&op(&acc, it, rule));
            }
            vec![to_bez(&[acc])]
        }
        BoolOp::Subtract => {
            let mut acc = items[0].clone();
            for it in &items[1..] {
                acc = shapes_to_contours(&op(&acc, it, OverlayRule::Difference));
            }
            vec![to_bez(&[acc])]
        }
        BoolOp::Divide => {
            let mut regions: Vec<Contours> = vec![items[0].clone()];
            for it in &items[1..] {
                let mut next: Vec<Contours> = vec![];
                let mut rest = it.clone();
                for r in &regions {
                    for piece in op(r, it, OverlayRule::Intersect) {
                        next.push(piece);
                    }
                    for piece in op(r, it, OverlayRule::Difference) {
                        next.push(piece);
                    }
                    rest = shapes_to_contours(&op(&rest, r, OverlayRule::Difference));
                }
                for piece in op(&rest, &vec![], OverlayRule::Subject) {
                    next.push(piece);
                }
                regions = next.into_iter().filter(|c| !c.is_empty()).collect();
            }
            regions.iter().map(|r| to_bez(&[r.clone()])).collect()
        }
    }
}

/// Whether a node can take part in a boolean operation.
pub fn eligible(n: &Node) -> bool {
    matches!(n.kind, Kind::Shape(_)) || matches!(&n.kind, Kind::Shape(s) if matches!(s.geom, Geom::Path(_)))
}
