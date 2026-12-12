//! More of the document model: fills beyond solid colours and two-point gradients (mesh, pattern
//! and texture fills), live vector effects (fading transparency, extrusion, envelope,
//! perspective), tables, and the extra shapes of the Shape and Flowchart tools.
//! `model.rs` re-exports everything here.

use crate::model::{Align, Gradient, Paint, Raster, Rgba, ShapeKind, VAlign, VPath};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Fills

/// A mesh fill: a grid of colours blended smoothly across the object's box. Its nodes can be
/// dragged to bend the flow of the colours (the edges stay on the box's edges).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Nodes across and down (at least 2 × 2).
    pub cols: usize,
    pub rows: usize,
    /// The nodes' colours, row by row.
    pub colors: Vec<Rgba>,
    /// Where each node sits in the object's box (0..1), row by row, once one has been moved or
    /// a grid line added; empty: an even grid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pts: Vec<[f64; 2]>,
    /// Each node's four handles (towards the left, right, up and down neighbours, as offsets in
    /// the box from the node), row by row, once one has been dragged: the grid lines between the
    /// nodes are curves through them. Empty: straight lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handles: Vec<[[f64; 2]; 4]>,
}

/// A point on a cubic curve.
fn cubic(p0: [f64; 2], c1: [f64; 2], c2: [f64; 2], p3: [f64; 2], u: f64) -> [f64; 2] {
    let v = 1.0 - u;
    let f = |k: usize| v * v * v * p0[k] + 3.0 * v * v * u * c1[k] + 3.0 * v * u * u * c2[k] + u * u * u * p3[k];
    [f(0), f(1)]
}

/// The most grid lines a mesh has each way.
pub const MESH_MAX: usize = 16;

impl Mesh {
    pub fn new(cols: usize, rows: usize, a: Rgba, b: Rgba) -> Mesh {
        let (cols, rows) = (cols.clamp(2, MESH_MAX), rows.clamp(2, MESH_MAX));
        let mut colors = vec![];
        for r in 0..rows {
            for c in 0..cols {
                let t = (c as f32 / (cols - 1) as f32 + r as f32 / (rows - 1) as f32) / 2.0;
                colors.push(a.lerp(b, t));
            }
        }
        Mesh { cols, rows, colors, pts: vec![], handles: vec![] }
    }
    pub fn node(&self, c: usize, r: usize) -> Rgba {
        self.colors.get(r * self.cols + c).copied().unwrap_or(Rgba::WHITE)
    }
    fn even(&self, c: usize, r: usize) -> [f64; 2] {
        [c as f64 / (self.cols - 1) as f64, r as f64 / (self.rows - 1) as f64]
    }
    /// Where node (c, r) sits in the box (0..1).
    pub fn pos(&self, c: usize, r: usize) -> [f64; 2] {
        if self.pts.len() == self.cols * self.rows {
            self.pts[r * self.cols + c]
        } else {
            self.even(c, r)
        }
    }
    /// Whether the grid lines are curves (a handle was dragged).
    pub fn curved(&self) -> bool {
        self.handles.len() == self.cols * self.rows
    }
    /// The straight handle of node (c, r) towards a neighbour (0 left, 1 right, 2 up, 3 down): a
    /// third of the way there; none at an edge.
    fn straight_handle(&self, c: usize, r: usize, dir: usize) -> [f64; 2] {
        let p = self.pos(c, r);
        let q = match dir {
            0 if c > 0 => self.pos(c - 1, r),
            1 if c + 1 < self.cols => self.pos(c + 1, r),
            2 if r > 0 => self.pos(c, r - 1),
            3 if r + 1 < self.rows => self.pos(c, r + 1),
            _ => return [0.0, 0.0],
        };
        [(q[0] - p[0]) / 3.0, (q[1] - p[1]) / 3.0]
    }
    /// Node (c, r)'s handle towards a neighbour (0 left, 1 right, 2 up, 3 down), as an offset.
    pub fn handle(&self, c: usize, r: usize, dir: usize) -> [f64; 2] {
        if self.curved() {
            self.handles[r * self.cols + c][dir.min(3)]
        } else {
            self.straight_handle(c, r, dir)
        }
    }
    /// Whether node (c, r) has a handle that way (a neighbour there).
    pub fn has_handle(&self, c: usize, r: usize, dir: usize) -> bool {
        match dir {
            0 => c > 0,
            1 => c + 1 < self.cols,
            2 => r > 0,
            _ => r + 1 < self.rows,
        }
    }
    /// Sets a node's handle (an offset in the box).
    pub fn set_handle(&mut self, c: usize, r: usize, dir: usize, v: [f64; 2]) {
        if !self.curved() {
            self.handles = (0..self.cols * self.rows).map(|i| std::array::from_fn(|d| self.straight_handle(i % self.cols, i / self.cols, d))).collect();
        }
        if let Some(h) = self.handles.get_mut(r * self.cols + c) {
            h[dir.min(3)] = v;
        }
    }
    /// The point at (s, t) of cell (c0, r0) (both may run a little outside 0..1): its four
    /// sides are the curves through the nodes' handles, blended as a Coons patch.
    pub fn patch(&self, c0: usize, r0: usize, s: f64, t: f64) -> [f64; 2] {
        let (p00, p10, p01, p11) = (self.pos(c0, r0), self.pos(c0 + 1, r0), self.pos(c0, r0 + 1), self.pos(c0 + 1, r0 + 1));
        if !self.curved() {
            let mix = |k: usize| (1.0 - s) * (1.0 - t) * p00[k] + s * (1.0 - t) * p10[k] + (1.0 - s) * t * p01[k] + s * t * p11[k];
            return [mix(0), mix(1)];
        }
        let add = |a: [f64; 2], b: [f64; 2]| [a[0] + b[0], a[1] + b[1]];
        let top = cubic(p00, add(p00, self.handle(c0, r0, 1)), add(p10, self.handle(c0 + 1, r0, 0)), p10, s);
        let bottom = cubic(p01, add(p01, self.handle(c0, r0 + 1, 1)), add(p11, self.handle(c0 + 1, r0 + 1, 0)), p11, s);
        let left = cubic(p00, add(p00, self.handle(c0, r0, 3)), add(p01, self.handle(c0, r0 + 1, 2)), p01, t);
        let right = cubic(p10, add(p10, self.handle(c0 + 1, r0, 3)), add(p11, self.handle(c0 + 1, r0 + 1, 2)), p11, t);
        let f = |k: usize| (1.0 - t) * top[k] + t * bottom[k] + (1.0 - s) * left[k] + s * right[k] - ((1.0 - s) * (1.0 - t) * p00[k] + s * (1.0 - t) * p10[k] + (1.0 - s) * t * p01[k] + s * t * p11[k]);
        [f(0), f(1)]
    }
    /// The point at grid coordinates (column and row with fractions), taken in the cell to the
    /// right of and below them (`right`, `down`) or to the left of and above them.
    fn grid_point(&self, cg: f64, rg: f64, right: bool, down: bool) -> [f64; 2] {
        let cell = |g: f64, n: usize, fwd: bool| -> usize {
            let i = if fwd { g.floor() } else { g.ceil() - 1.0 };
            (i.max(0.0) as usize).min(n - 2)
        };
        let (c0, r0) = (cell(cg, self.cols, right), cell(rg, self.rows, down));
        self.patch(c0, r0, cg - c0 as f64, rg - r0 as f64)
    }
    /// The mesh again with its grid lines at these grid coordinates (from this one's columns and
    /// rows): places and colours as they were there, and, on a curved mesh, each node's handles
    /// from the curves' directions (so the curves keep their shape).
    fn regrid(&self, cgs: &[f64], rgs: &[f64]) -> Mesh {
        let (mut pts, mut colors, mut handles) = (vec![], vec![], vec![]);
        let d = 1e-4;
        for (j, rg) in rgs.iter().enumerate() {
            for (i, cg) in cgs.iter().enumerate() {
                let (p, col) = self.at_grid(*cg, *rg);
                pts.push(p);
                colors.push(col);
                if self.curved() {
                    let mut h = [[0.0; 2]; 4];
                    let tangent = |q: [f64; 2], span: f64| [(q[0] - p[0]) / d * span / 3.0, (q[1] - p[1]) / d * span / 3.0];
                    if i > 0 {
                        h[0] = tangent(self.grid_point(cg - d, *rg, false, true), cg - cgs[i - 1]);
                    }
                    if i + 1 < cgs.len() {
                        h[1] = tangent(self.grid_point(cg + d, *rg, true, true), cgs[i + 1] - cg);
                    }
                    if j > 0 {
                        h[2] = tangent(self.grid_point(*cg, rg - d, true, false), rg - rgs[j - 1]);
                    }
                    if j + 1 < rgs.len() {
                        h[3] = tangent(self.grid_point(*cg, rg + d, true, true), rgs[j + 1] - rg);
                    }
                    handles.push(h);
                }
            }
        }
        let mut m = Mesh { cols: cgs.len(), rows: rgs.len(), colors, pts, handles };
        if !m.warped() && !m.curved() {
            m.pts.clear();
        }
        m
    }
    /// Whether a node has left the even grid (or a grid line is curved).
    pub fn warped(&self) -> bool {
        self.curved()
            || self.pts.len() == self.cols * self.rows
            && self.pts.iter().enumerate().any(|(i, p)| {
                let e = self.even(i % self.cols, i / self.cols);
                (p[0] - e[0]).abs() > 1e-9 || (p[1] - e[1]).abs() > 1e-9
            })
    }
    /// The colour at (s, t) inside cell (c0, r0), both 0..1.
    fn cell_color(&self, c0: usize, r0: usize, s: f64, t: f64) -> Rgba {
        // Smoothstep makes the joins between cells soft, as a mesh fill's curves are.
        let ss = |t: f64| (t * t * (3.0 - 2.0 * t)) as f32;
        let top = self.node(c0, r0).lerp(self.node(c0 + 1, r0), ss(s));
        let bot = self.node(c0, r0 + 1).lerp(self.node(c0 + 1, r0 + 1), ss(s));
        top.lerp(bot, ss(t))
    }
    /// The cell holding (u, v) and where in it (0..1 each way).
    pub fn locate(&self, u: f64, v: f64) -> Option<(usize, usize, f64, f64)> {
        if !self.warped() {
            let x = u.clamp(0.0, 1.0) * (self.cols - 1) as f64;
            let y = v.clamp(0.0, 1.0) * (self.rows - 1) as f64;
            let (c0, r0) = ((x.floor() as usize).min(self.cols - 2), (y.floor() as usize).min(self.rows - 2));
            return Some((c0, r0, x - c0 as f64, y - r0 as f64));
        }
        for r0 in 0..self.rows - 1 {
            for c0 in 0..self.cols - 1 {
                let q = [self.pos(c0, r0), self.pos(c0 + 1, r0), self.pos(c0 + 1, r0 + 1), self.pos(c0, r0 + 1)];
                if let Some((s, t)) = inv_bilinear([u, v], q) {
                    let e = 1e-6;
                    if (-e..=1.0 + e).contains(&s) && (-e..=1.0 + e).contains(&t) {
                        return Some((c0, r0, s.clamp(0.0, 1.0), t.clamp(0.0, 1.0)));
                    }
                }
            }
        }
        None
    }
    /// The colour at (u, v) in the box (0..1), blended from the four nearest nodes.
    pub fn color_at(&self, u: f64, v: f64) -> Rgba {
        let (c0, r0, s, t) = self.locate(u, v).unwrap_or_else(|| {
            let x = u.clamp(0.0, 1.0) * (self.cols - 1) as f64;
            let y = v.clamp(0.0, 1.0) * (self.rows - 1) as f64;
            let (c0, r0) = ((x.floor() as usize).min(self.cols - 2), (y.floor() as usize).min(self.rows - 2));
            (c0, r0, x - c0 as f64, y - r0 as f64)
        });
        self.cell_color(c0, r0, s, t)
    }
    /// Changes the grid (back to an even one), keeping the colours where they were.
    pub fn resized(&self, cols: usize, rows: usize) -> Mesh {
        let (cols, rows) = (cols.clamp(2, MESH_MAX), rows.clamp(2, MESH_MAX));
        let mut colors = vec![];
        for r in 0..rows {
            for c in 0..cols {
                colors.push(self.color_at(c as f64 / (cols - 1) as f64, r as f64 / (rows - 1) as f64));
            }
        }
        Mesh { cols, rows, colors, pts: vec![], handles: vec![] }
    }
    /// Moves node (c, r) to `p` (0..1 in the box): the corners stay, a node on an edge slides
    /// along it, and no node passes its neighbours (so the grid never folds over).
    pub fn set_pos(&mut self, c: usize, r: usize, p: [f64; 2]) {
        if self.pts.len() != self.cols * self.rows {
            self.pts = (0..self.cols * self.rows).map(|i| self.even(i % self.cols, i / self.cols)).collect();
        }
        let gap = 0.01;
        let x = if c == 0 {
            0.0
        } else if c + 1 == self.cols {
            1.0
        } else {
            let (lo, hi) = (self.pos(c - 1, r)[0] + gap, self.pos(c + 1, r)[0] - gap);
            p[0].clamp(lo, hi.max(lo))
        };
        let y = if r == 0 {
            0.0
        } else if r + 1 == self.rows {
            1.0
        } else {
            let (lo, hi) = (self.pos(c, r - 1)[1] + gap, self.pos(c, r + 1)[1] - gap);
            p[1].clamp(lo, hi.max(lo))
        };
        self.pts[r * self.cols + c] = [x, y];
    }
    /// The place and colour at grid coordinates (column and row with fractions).
    fn at_grid(&self, cg: f64, rg: f64) -> ([f64; 2], Rgba) {
        let c0 = (cg.floor().max(0.0) as usize).min(self.cols - 2);
        let r0 = (rg.floor().max(0.0) as usize).min(self.rows - 2);
        let (s, t) = ((cg - c0 as f64).clamp(0.0, 1.0), (rg - r0 as f64).clamp(0.0, 1.0));
        (self.patch(c0, r0, s, t), self.cell_color(c0, r0, s, t))
    }
    /// Adds a column and a row through (u, v) (a double click in the mesh), each only where
    /// there's room for it; returns the node where they cross (or the nearest one).
    pub fn insert_at(&mut self, u: f64, v: f64) -> Option<(usize, usize)> {
        let (c0, r0, s, t) = self.locate(u, v)?;
        let add_c = self.cols < MESH_MAX && s > 0.05 && s < 0.95;
        let add_r = self.rows < MESH_MAX && t > 0.05 && t < 0.95;
        if !add_c && !add_r {
            return None;
        }
        let mut cgs: Vec<f64> = (0..self.cols).map(|c| c as f64).collect();
        let mut rgs: Vec<f64> = (0..self.rows).map(|r| r as f64).collect();
        if add_c {
            cgs.insert(c0 + 1, c0 as f64 + s);
        }
        if add_r {
            rgs.insert(r0 + 1, r0 as f64 + t);
        }
        let nc = if add_c { c0 + 1 } else { c0 + (s >= 0.5) as usize };
        let nr = if add_r { r0 + 1 } else { r0 + (t >= 0.5) as usize };
        let mut m = self.regrid(&cgs, &rgs);
        if m.pts.is_empty() {
            m.pts = (0..m.cols * m.rows).map(|i| m.even(i % m.cols, i / m.cols)).collect();
        }
        *self = m;
        Some((nc, nr))
    }
    /// Takes away the column and the row through node (c, r); the grid lines on the mesh's
    /// edges stay. Returns whether anything went.
    pub fn remove_lines(&mut self, c: usize, r: usize) -> bool {
        let rm_c = c > 0 && c + 1 < self.cols && self.cols > 2;
        let rm_r = r > 0 && r + 1 < self.rows && self.rows > 2;
        if !rm_c && !rm_r {
            return false;
        }
        let cgs: Vec<f64> = (0..self.cols).filter(|cc| !(rm_c && *cc == c)).map(|cc| cc as f64).collect();
        let rgs: Vec<f64> = (0..self.rows).filter(|rr| !(rm_r && *rr == r)).map(|rr| rr as f64).collect();
        let mut m = self.regrid(&cgs, &rgs);
        if !m.warped() {
            m.pts.clear();
        }
        *self = m;
        true
    }
    /// The fill as `w` × `h` colours over the box, the cells drawn as small shaded triangles (a
    /// warped mesh; an even one is quicker with `color_at`).
    pub fn raster(&self, w: usize, h: usize) -> Vec<Rgba> {
        let mut out: Vec<Rgba> = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                out.push(self.color_at_even((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64));
            }
        }
        const S: usize = 8;
        let (wf, hf) = (w as f64, h as f64);
        for r0 in 0..self.rows - 1 {
            for c0 in 0..self.cols - 1 {
                let at = |s: f64, t: f64| -> ([f64; 2], Rgba) {
                    let q = self.patch(c0, r0, s, t);
                    ([q[0] * wf, q[1] * hf], self.cell_color(c0, r0, s, t))
                };
                for j in 0..S {
                    for i in 0..S {
                        let (s0, s1) = (i as f64 / S as f64, (i + 1) as f64 / S as f64);
                        let (t0, t1) = (j as f64 / S as f64, (j + 1) as f64 / S as f64);
                        let (a, b, c, d) = (at(s0, t0), at(s1, t0), at(s1, t1), at(s0, t1));
                        shade_triangle(&mut out, w, h, a, b, c);
                        shade_triangle(&mut out, w, h, a, c, d);
                    }
                }
            }
        }
        out
    }
    /// The colour at (u, v) as if the grid were even (under a warped mesh's cells).
    fn color_at_even(&self, u: f64, v: f64) -> Rgba {
        let x = u.clamp(0.0, 1.0) * (self.cols - 1) as f64;
        let y = v.clamp(0.0, 1.0) * (self.rows - 1) as f64;
        let (c0, r0) = ((x.floor() as usize).min(self.cols - 2), (y.floor() as usize).min(self.rows - 2));
        self.cell_color(c0, r0, x - c0 as f64, y - r0 as f64)
    }
}

/// Where `p` falls in the four-sided cell `q` (corners top-left, top-right, bottom-right,
/// bottom-left) as (s, t), solving the bilinear map backwards.
fn inv_bilinear(p: [f64; 2], q: [[f64; 2]; 4]) -> Option<(f64, f64)> {
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let (a, b, c, d) = (q[0], q[1], q[2], q[3]);
    let e = sub(b, a);
    let f = sub(d, a);
    let g = [a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]];
    let h = sub(p, a);
    let k2 = cross(g, f);
    let k1 = cross(e, f) + cross(h, g);
    let k0 = cross(h, e);
    let u_for = |v: f64| {
        let (dx, dy) = (e[0] + g[0] * v, e[1] + g[1] * v);
        if dx.abs() >= dy.abs() {
            (h[0] - f[0] * v) / dx
        } else {
            (h[1] - f[1] * v) / dy
        }
    };
    if k2.abs() < 1e-12 {
        if k1.abs() < 1e-12 {
            return None;
        }
        let v = -k0 / k1;
        return Some((u_for(v), v));
    }
    let w = k1 * k1 - 4.0 * k0 * k2;
    if w < 0.0 {
        return None;
    }
    let w = w.sqrt();
    let ik2 = 0.5 / k2;
    let v = (-k1 - w) * ik2;
    let u = u_for(v);
    if (-1e-6..=1.0 + 1e-6).contains(&u) && (-1e-6..=1.0 + 1e-6).contains(&v) {
        return Some((u, v));
    }
    let v = (-k1 + w) * ik2;
    Some((u_for(v), v))
}

/// Paints one triangle into `out` (`w` × `h`), its corners' colours blended across it.
fn shade_triangle(out: &mut [Rgba], w: usize, h: usize, a: ([f64; 2], Rgba), b: ([f64; 2], Rgba), c: ([f64; 2], Rgba)) {
    let area = (b.0[0] - a.0[0]) * (c.0[1] - a.0[1]) - (b.0[1] - a.0[1]) * (c.0[0] - a.0[0]);
    if area.abs() < 1e-12 {
        return;
    }
    let x0 = a.0[0].min(b.0[0]).min(c.0[0]).floor().max(0.0) as usize;
    let x1 = (a.0[0].max(b.0[0]).max(c.0[0]).ceil().max(0.0) as usize).min(w);
    let y0 = a.0[1].min(b.0[1]).min(c.0[1]).floor().max(0.0) as usize;
    let y1 = (a.0[1].max(b.0[1]).max(c.0[1]).ceil().max(0.0) as usize).min(h);
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let wa = ((b.0[0] - px) * (c.0[1] - py) - (b.0[1] - py) * (c.0[0] - px)) / area;
            let wb = ((c.0[0] - px) * (a.0[1] - py) - (c.0[1] - py) * (a.0[0] - px)) / area;
            let wc = 1.0 - wa - wb;
            if wa >= -1e-6 && wb >= -1e-6 && wc >= -1e-6 {
                let (wa, wb, wc) = (wa as f32, wb as f32, wc as f32);
                out[y * w + x] = Rgba {
                    r: a.1.r * wa + b.1.r * wb + c.1.r * wc,
                    g: a.1.g * wa + b.1.g * wb + c.1.g * wc,
                    b: a.1.b * wa + b.1.b * wb + c.1.b * wc,
                    a: a.1.a * wa + b.1.a * wb + c.1.a * wc,
                };
            }
        }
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
    Chevron,
    Polka,
    Cubes,
    GreekKey,
    Tiles,
    Flowers,
    Rings,
    Clover,
    Argyle,
    Quatrefoil,
    Trellis,
    Seigaiha,
    Ogee,
    Truchet,
    Pinwheel,
    Lattice,
    Arrows,
    Spirals,
}

impl PatternKind {
    pub const ALL: [PatternKind; 40] = [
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
        PatternKind::Chevron,
        PatternKind::Polka,
        PatternKind::Cubes,
        PatternKind::GreekKey,
        PatternKind::Tiles,
        PatternKind::Flowers,
        PatternKind::Rings,
        PatternKind::Clover,
        PatternKind::Argyle,
        PatternKind::Quatrefoil,
        PatternKind::Trellis,
        PatternKind::Seigaiha,
        PatternKind::Ogee,
        PatternKind::Truchet,
        PatternKind::Pinwheel,
        PatternKind::Lattice,
        PatternKind::Arrows,
        PatternKind::Spirals,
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
            PatternKind::Chevron => "Galones",
            PatternKind::Polka => "Topos alternos",
            PatternKind::Cubes => "Cubos",
            PatternKind::GreekKey => "Greca",
            PatternKind::Tiles => "Tejas",
            PatternKind::Flowers => "Flores",
            PatternKind::Rings => "Anillos enlazados",
            PatternKind::Clover => "Tréboles",
            PatternKind::Argyle => "Rombos escoceses",
            PatternKind::Quatrefoil => "Cuadrifolios",
            PatternKind::Trellis => "Celosía",
            PatternKind::Seigaiha => "Olas japonesas",
            PatternKind::Ogee => "Ojivas",
            PatternKind::Truchet => "Truchet",
            PatternKind::Pinwheel => "Molinillos",
            PatternKind::Lattice => "Enrejado",
            PatternKind::Arrows => "Flechas",
            PatternKind::Spirals => "Espirales",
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
    Triangle,
    Hexagon,
    Cross,
    Ellipse,
    Drop,
    Octagon,
    Plus,
    Moon,
    Flower,
    Pentagon,
    Asterisk,
}

impl DotShape {
    pub const ALL: [DotShape; 18] = [DotShape::Circle, DotShape::Square, DotShape::Diamond, DotShape::Ring, DotShape::Star, DotShape::Heart, DotShape::Line, DotShape::Triangle, DotShape::Hexagon, DotShape::Cross, DotShape::Ellipse, DotShape::Drop, DotShape::Octagon, DotShape::Plus, DotShape::Moon, DotShape::Flower, DotShape::Pentagon, DotShape::Asterisk];
    pub fn name(self) -> &'static str {
        match self {
            DotShape::Circle => "Círculos",
            DotShape::Square => "Cuadrados",
            DotShape::Diamond => "Rombos",
            DotShape::Ring => "Anillos",
            DotShape::Star => "Estrellas",
            DotShape::Heart => "Corazones",
            DotShape::Line => "Líneas",
            DotShape::Triangle => "Triángulos",
            DotShape::Hexagon => "Hexágonos",
            DotShape::Cross => "Cruces",
            DotShape::Ellipse => "Elipses",
            DotShape::Drop => "Gotas",
            DotShape::Octagon => "Octógonos",
            DotShape::Plus => "Signos más",
            DotShape::Moon => "Lunas",
            DotShape::Flower => "Flores",
            DotShape::Pentagon => "Pentágonos",
            DotShape::Asterisk => "Asteriscos",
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
    Ridged,
    Swirl,
    Interference,
    Lava,
    Flames,
    Veins,
    Ripples,
    Contours,
    Crystals,
    Nebula,
    Zebra,
    Bubbles,
    Warp,
    Aurora,
}

impl ProcKind {
    pub const ALL: [ProcKind; 28] = [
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
        ProcKind::Ridged,
        ProcKind::Swirl,
        ProcKind::Interference,
        ProcKind::Lava,
        ProcKind::Flames,
        ProcKind::Veins,
        ProcKind::Ripples,
        ProcKind::Contours,
        ProcKind::Crystals,
        ProcKind::Nebula,
        ProcKind::Zebra,
        ProcKind::Bubbles,
        ProcKind::Warp,
        ProcKind::Aurora,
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
            ProcKind::Ridged => "Crestas",
            ProcKind::Swirl => "Remolino",
            ProcKind::Interference => "Interferencias",
            ProcKind::Lava => "Lava",
            ProcKind::Flames => "Llamas",
            ProcKind::Veins => "Venas",
            ProcKind::Ripples => "Ondulaciones",
            ProcKind::Contours => "Curvas de nivel",
            ProcKind::Crystals => "Cristales",
            ProcKind::Nebula => "Nebulosa",
            ProcKind::Zebra => "Cebra",
            ProcKind::Bubbles => "Burbujas",
            ProcKind::Warp => "Damero deformado",
            ProcKind::Aurora => "Aurora",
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
    Stone,
    Denim,
    Foam,
    Smoke,
    Gravel,
    Caustics,
    Fur,
    Bark,
    Crumpled,
    Ice,
    Moss,
    Strata,
    Burlap,
    Snow,
}

impl TextureKind {
    pub const ALL: [TextureKind; 28] = [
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
        TextureKind::Stone,
        TextureKind::Denim,
        TextureKind::Foam,
        TextureKind::Smoke,
        TextureKind::Gravel,
        TextureKind::Caustics,
        TextureKind::Fur,
        TextureKind::Bark,
        TextureKind::Crumpled,
        TextureKind::Ice,
        TextureKind::Moss,
        TextureKind::Strata,
        TextureKind::Burlap,
        TextureKind::Snow,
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
            TextureKind::Stone => "Piedra",
            TextureKind::Denim => "Tela vaquera",
            TextureKind::Foam => "Espuma",
            TextureKind::Smoke => "Humo",
            TextureKind::Gravel => "Grava",
            TextureKind::Caustics => "Reflejos de piscina",
            TextureKind::Fur => "Pelaje",
            TextureKind::Bark => "Corteza",
            TextureKind::Crumpled => "Papel arrugado",
            TextureKind::Ice => "Hielo",
            TextureKind::Moss => "Musgo",
            TextureKind::Strata => "Estratos",
            TextureKind::Burlap => "Arpillera",
            TextureKind::Snow => "Nieve",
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

/// How a rectangle's corner is cut (InDesign's corner options, Affinity's and CorelDRAW's corner
/// types): sharp, rounded, scalloped (a hollow quarter circle), bevelled (cut straight), inset (a
/// square notch) or fancy (an ornamental double curve), as big as its radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CornerKind {
    None,
    #[default]
    Rounded,
    Scallop,
    Bevel,
    Inset,
    Fancy,
    Stepped,
    DoubleBevel,
    VNotch,
    Wave,
    RoundInset,
    Spike,
    Petal,
    // Ornamental corners, each with how it is shaped (0–100: how far it reaches or cuts in, or
    // how many steps), dragged with its round handle on the Lienzo.
    /// An S: out towards the corner, then in.
    Ogee(u8),
    /// Three round lobes.
    Trefoil(u8),
    /// A leaf's tip, pointed, towards the corner.
    Leaf(u8),
    /// A pointed arch cut in.
    Gothic(u8),
    /// A round arch out towards the corner.
    Arch(u8),
    /// A round knob between two coves.
    Knob(u8),
    /// Three teeth.
    Crown(u8),
    /// A dovetail cut into a bevel.
    Dovetail(u8),
    /// Two to six steps.
    Steps(u8),
    /// Little scallops cut in, like a shell's edge; its handle sets how many (2 to 10).
    Shell(u8),
    /// A straight-sided notch across the corner.
    Bracket(u8),
    /// A rounded tab standing out of the corner.
    Tab(u8),
    /// Saw teeth cut in; its handle sets how many (2 to 10).
    Zigzag(u8),
    /// A curl, as a scroll's end.
    Swirl(u8),
    /// Two hollow curves meeting in a point.
    Cusp(u8),
    /// One of the document's own corners (made in the corner editor, see `CustomCorner`): its
    /// id, and how far it reaches (0–100, 50 as drawn) or, when it repeats, how many times.
    Custom(u32, u8),
}

impl CornerKind {
    /// The kinds offered (Elegante, Escalonada, Ondulada and Pétalo are only read from older
    /// documents).
    pub const ALL: [CornerKind; 24] = [
        CornerKind::None,
        CornerKind::Rounded,
        CornerKind::Scallop,
        CornerKind::Bevel,
        CornerKind::DoubleBevel,
        CornerKind::Inset,
        CornerKind::RoundInset,
        CornerKind::VNotch,
        CornerKind::Spike,
        CornerKind::Ogee(50),
        CornerKind::Trefoil(50),
        CornerKind::Leaf(50),
        CornerKind::Gothic(50),
        CornerKind::Arch(50),
        CornerKind::Knob(50),
        CornerKind::Crown(50),
        CornerKind::Dovetail(50),
        CornerKind::Steps(50),
        CornerKind::Shell(25),
        CornerKind::Bracket(50),
        CornerKind::Tab(50),
        CornerKind::Zigzag(25),
        CornerKind::Swirl(50),
        CornerKind::Cusp(50),
    ];
    /// The kinds offered: the built-in ones and the document's own (`lib`).
    pub fn offered(lib: &crate::model::StrokeLibrary) -> Vec<CornerKind> {
        let mut v = Self::ALL.to_vec();
        v.extend(lib.corners.iter().map(|c| c.kind()));
        v
    }
    /// How an ornamental corner is shaped (0–100); None for the others.
    pub fn shape(self) -> Option<u8> {
        match self {
            CornerKind::Ogee(v) | CornerKind::Trefoil(v) | CornerKind::Leaf(v) | CornerKind::Gothic(v) | CornerKind::Arch(v) | CornerKind::Knob(v) | CornerKind::Crown(v) | CornerKind::Dovetail(v) | CornerKind::Steps(v) | CornerKind::Shell(v) | CornerKind::Bracket(v) | CornerKind::Tab(v) | CornerKind::Zigzag(v) | CornerKind::Swirl(v) | CornerKind::Cusp(v) | CornerKind::Custom(_, v) => Some(v.min(100)),
            _ => None,
        }
    }
    /// The same kind shaped `v` (0–100).
    pub fn with_shape(self, v: u8) -> CornerKind {
        let v = v.min(100);
        match self {
            CornerKind::Ogee(_) => CornerKind::Ogee(v),
            CornerKind::Trefoil(_) => CornerKind::Trefoil(v),
            CornerKind::Leaf(_) => CornerKind::Leaf(v),
            CornerKind::Gothic(_) => CornerKind::Gothic(v),
            CornerKind::Arch(_) => CornerKind::Arch(v),
            CornerKind::Knob(_) => CornerKind::Knob(v),
            CornerKind::Crown(_) => CornerKind::Crown(v),
            CornerKind::Dovetail(_) => CornerKind::Dovetail(v),
            CornerKind::Steps(_) => CornerKind::Steps(v),
            CornerKind::Shell(_) => CornerKind::Shell(v),
            CornerKind::Bracket(_) => CornerKind::Bracket(v),
            CornerKind::Tab(_) => CornerKind::Tab(v),
            CornerKind::Zigzag(_) => CornerKind::Zigzag(v),
            CornerKind::Swirl(_) => CornerKind::Swirl(v),
            CornerKind::Cusp(_) => CornerKind::Cusp(v),
            CornerKind::Custom(id, _) => CornerKind::Custom(id, v),
            k => k,
        }
    }
    /// The same kind, whatever its shape.
    pub fn same(self, o: CornerKind) -> bool {
        match (self, o) {
            (CornerKind::Custom(a, _), CornerKind::Custom(b, _)) => a == b,
            _ => std::mem::discriminant(&self) == std::mem::discriminant(&o),
        }
    }
    /// Ornaments that cut into the shape (their handle sits inside); the others reach out
    /// towards the corner.
    fn cuts_in(self) -> bool {
        match self {
            CornerKind::Custom(id, _) => custom_corner(id).is_some_and(|c| c.cuts_in),
            _ => matches!(self, CornerKind::Gothic(_) | CornerKind::Dovetail(_) | CornerKind::Steps(_) | CornerKind::Shell(_) | CornerKind::Bracket(_) | CornerKind::Zigzag(_)),
        }
    }
    /// Corners whose handle sets how many times their motif repeats (not how deep it goes).
    pub fn counts(self) -> bool {
        match self {
            CornerKind::Custom(id, _) => custom_corner(id).is_some_and(|c| c.corner.repeat >= 2),
            _ => matches!(self, CornerKind::Shell(_) | CornerKind::Zigzag(_)),
        }
    }
    /// How many scallops or teeth a counting corner has for its shape (0–100): 2 to 10.
    pub fn repeats(self) -> Option<usize> {
        self.counts().then(|| 2 + ((self.shape().unwrap_or(25) as f64 / 100.0) * 8.0).round() as usize)
    }
    /// How far an ornament reaches (or cuts in), across the corner's bevel, for its shape `s`
    /// (0–1).
    fn reach(s: f64) -> f64 {
        0.06 + 0.40 * s.clamp(0.0, 1.0)
    }
    /// Where an ornamental corner's handle sits, in the corner's frame (see `corner_frames`).
    pub fn shape_handle(self) -> Option<(f64, f64)> {
        let s = self.shape()? as f64 / 100.0;
        let a = Self::reach(s);
        let d = if self.cuts_in() { a } else { -a };
        Some((0.5 + d, 0.5 + d))
    }
    /// The shape (0–100) that puts the handle at `p` (in the corner's frame).
    pub fn shape_at(self, p: (f64, f64)) -> u8 {
        let along = (p.0 + p.1) / 2.0 - 0.5;
        let a = if self.cuts_in() { along } else { -along };
        (((a - 0.06) / 0.40).clamp(0.0, 1.0) * 100.0).round() as u8
    }
    /// An ornament's outline in the corner's frame, from (1, 0) on the side coming in to (0, 1)
    /// on the side going out, and whether it's smooth (drawn through its points) or straight.
    fn ornament(self) -> Option<(Vec<(f64, f64)>, bool)> {
        let s = self.shape()? as f64 / 100.0;
        let a = Self::reach(s);
        use std::f64::consts::PI;
        // Across the bevel from (1, 0) to (0, 1), `off` towards the corner (negative: in).
        let across = |pts: &[(f64, f64)]| -> Vec<(f64, f64)> { pts.iter().map(|&(t, off)| (1.0 - t - off, t - off)).collect() };
        let profile = |f: &dyn Fn(f64) -> f64, n: usize| -> Vec<(f64, f64)> {
            let (f0, f1) = (f(0.0), f(1.0));
            let pts: Vec<(f64, f64)> = (0..=n).map(|i| {
                let t = i as f64 / n as f64;
                (t, f(t) - (f0 * (1.0 - t) + f1 * t))
            }).collect();
            across(&pts)
        };
        Some(match self {
            CornerKind::Ogee(_) => (profile(&|t| a * (2.0 * PI * t).sin(), 24), true),
            CornerKind::Trefoil(_) => (profile(&|t| a * 0.8 * (3.0 * PI * t).sin().abs(), 36), true),
            CornerKind::Leaf(_) => {
                let n = 24;
                let pts: Vec<(f64, f64)> = (0..=n).map(|i| {
                    let t = i as f64 / n as f64;
                    (t, a * 1.8 * (1.0 - (2.0 * t - 1.0).abs()).powf(0.6))
                }).collect();
                // Two curved sides meeting at a point: drawn straight between close points.
                (across(&pts), false)
            }
            CornerKind::Gothic(_) => {
                let n = 24;
                let pts: Vec<(f64, f64)> = (0..=n).map(|i| {
                    let t = i as f64 / n as f64;
                    (t, -a * (1.0 - (2.0 * t - 1.0).abs()).powf(0.6))
                }).collect();
                (across(&pts), false)
            }
            CornerKind::Arch(_) => (profile(&|t| a * (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt(), 32), false),
            CornerKind::Knob(_) => (profile(&|t| {
                let u = (t - 0.5) * 3.4;
                a * 1.3 * (1.0 - 2.0 * u * u) * (-u * u).exp()
            }, 32), true),
            CornerKind::Crown(_) => {
                let pts = [(0.0, 0.0), (1.0 / 6.0, a), (2.0 / 6.0, 0.0), (0.5, a * 1.25), (4.0 / 6.0, 0.0), (5.0 / 6.0, a), (1.0, 0.0)];
                (across(&pts), false)
            }
            CornerKind::Dovetail(_) => {
                let pts = [(0.0, 0.0), (0.38, 0.0), (0.27, -a), (0.73, -a), (0.62, 0.0), (1.0, 0.0)];
                (across(&pts), false)
            }
            CornerKind::Steps(_) => {
                let n = 2 + (s * 4.0).round() as usize;
                let mut pts = vec![(1.0, 0.0)];
                for k in 1..=n {
                    let (x0, y) = (1.0 - (k - 1) as f64 / n as f64, k as f64 / n as f64);
                    pts.push((x0, y));
                    pts.push((1.0 - k as f64 / n as f64, y));
                }
                (pts, false)
            }
            CornerKind::Shell(_) => {
                // Its handle sets how many scallops, each as deep as a third of its width.
                let n = self.repeats().unwrap_or(4) as f64;
                let depth = (0.5 / n).max(0.05);
                (profile(&|t| -depth * (n * PI * t).sin().abs(), (n as usize * 12).max(24)), false)
            }
            CornerKind::Zigzag(_) => {
                let n = self.repeats().unwrap_or(4) as f64;
                let depth = (0.6 / n).max(0.06);
                (profile(&|t| -depth * (1.0 - ((n * t).fract() * 2.0 - 1.0).abs()), (n as usize * 2).max(4)), false)
            }
            CornerKind::Bracket(_) => {
                let pts = [(0.0, 0.0), (0.2, 0.0), (0.2, -a), (0.8, -a), (0.8, 0.0), (1.0, 0.0)];
                (across(&pts), false)
            }
            CornerKind::Tab(_) => {
                let n = 32;
                let pts: Vec<(f64, f64)> = (0..=n).map(|i| {
                    let t = i as f64 / n as f64;
                    let u = ((t - 0.5) * 2.6).clamp(-1.0, 1.0);
                    (t, a * 1.1 * (1.0 - u * u).max(0.0).sqrt())
                }).collect();
                (across(&pts), false)
            }
            CornerKind::Swirl(_) => (profile(&|t| a * 1.2 * (2.0 * PI * t).sin() * (1.0 - t * 0.6) + a * 0.5 * (4.0 * PI * t).sin() * t, 40), true),
            CornerKind::Cusp(_) => {
                let n = 24;
                let pts: Vec<(f64, f64)> = (0..=n).map(|i| {
                    let t = i as f64 / n as f64;
                    (t, a * 1.5 * (1.0 - (2.0 * t - 1.0).abs()).powi(2))
                }).collect();
                (across(&pts), false)
            }
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            CornerKind::None => "Ninguna",
            CornerKind::Rounded => "Redondeada",
            CornerKind::Scallop => "Festoneada",
            CornerKind::Bevel => "Biselada",
            CornerKind::Inset => "Inserción",
            CornerKind::Fancy => "Elegante",
            CornerKind::Stepped => "Escalonada",
            CornerKind::DoubleBevel => "Doble bisel",
            CornerKind::VNotch => "Muesca en V",
            CornerKind::Wave => "Ondulada",
            CornerKind::RoundInset => "Inserción redondeada",
            CornerKind::Spike => "Punta",
            CornerKind::Petal => "Pétalo",
            CornerKind::Ogee(_) => "Cimacio",
            CornerKind::Trefoil(_) => "Trébol",
            CornerKind::Leaf(_) => "Hoja",
            CornerKind::Gothic(_) => "Ojiva",
            CornerKind::Arch(_) => "Arco",
            CornerKind::Knob(_) => "Lóbulo",
            CornerKind::Crown(_) => "Corona",
            CornerKind::Dovetail(_) => "Cola de milano",
            CornerKind::Steps(_) => "Escalera",
            CornerKind::Shell(_) => "Concha",
            CornerKind::Bracket(_) => "Muesca recta",
            CornerKind::Tab(_) => "Pestaña",
            CornerKind::Zigzag(_) => "Dientes",
            CornerKind::Swirl(_) => "Voluta",
            CornerKind::Cusp(_) => "Cúspide",
            CornerKind::Custom(id, _) => custom_corner(id).map(|c| c.name).unwrap_or("Personalizada"),
        }
    }
}

/// Each corner of a rectangle (top left, top right, bottom right, bottom left) with its frame:
/// the corner point, the way along the side coming in (from the corner) and along the side going
/// out. A point (x, y) of a corner's frame is `p + u·x·radius + v·y·radius`; inside the shape
/// both are positive.
pub fn corner_frames(r: kurbo::Rect) -> [(kurbo::Point, kurbo::Vec2, kurbo::Vec2); 4] {
    use kurbo::{Point, Vec2};
    let r = r.abs();
    [
        (Point::new(r.x0, r.y0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)),
        (Point::new(r.x1, r.y0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0)),
        (Point::new(r.x1, r.y1), Vec2::new(0.0, -1.0), Vec2::new(-1.0, 0.0)),
        (Point::new(r.x0, r.y1), Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0)),
    ]
}

/// A rectangle's outline with each corner cut its own way, as big as its radius (top left, top
/// right, bottom right, bottom left), clockwise from the top left corner's end on the top side.
pub fn cornered_rect(r: kurbo::Rect, radii: [f64; 4], kinds: [CornerKind; 4]) -> kurbo::BezPath {
    let r = r.abs();
    let mut b = kurbo::BezPath::new();
    // The corners, each with the ways along its two sides (towards the previous corner and
    // towards the next one).
    let corners = corner_frames(r);
    let mut first = true;
    for (i, (p, u, v)) in corners.iter().enumerate() {
        let k = if radii[i] > 0.0 { kinds[i] } else { CornerKind::None };
        let rad = radii[i];
        // `a` on the side coming in.
        let a = *p + *u * rad;
        if first {
            b.move_to(a);
            first = false;
        } else {
            b.line_to(a);
        }
        // The corner's own frame: `x` along the side coming in (from the corner), `y` along the
        // side going out, in radii; inside the shape both are positive.
        let at = Affine::new([u.x * rad, u.y * rad, v.x * rad, v.y * rad, p.x, p.y]);
        for el in corner_profile(k).elements().iter().skip(1) {
            b.push(at * *el);
        }
    }
    b.close_path();
    b
}

/// How a corner is cut, in its own frame (see `cornered_rect`): from (1, 0) on the side coming
/// in to (0, 1) on the side going out, the corner itself at (0, 0).
pub fn corner_profile(k: CornerKind) -> kurbo::BezPath {
    const K: f64 = 0.552_284_75;
    let at = |x: f64, y: f64| Point::new(x, y);
    let z = at(0.0, 1.0);
    let mut b = kurbo::BezPath::new();
    b.move_to(at(1.0, 0.0));
    match k {
        CornerKind::None => {
            b.line_to(at(0.0, 0.0));
            b.line_to(z);
        }
        CornerKind::Rounded => b.curve_to(at(1.0 - K, 0.0), at(0.0, 1.0 - K), z),
        CornerKind::Scallop => b.curve_to(at(1.0, K), at(K, 1.0), z),
        CornerKind::Bevel => b.line_to(z),
        CornerKind::Inset => {
            b.line_to(at(1.0, 1.0));
            b.line_to(z);
        }
        CornerKind::Fancy => {
            b.quad_to(at(1.0, 0.5), at(0.5, 0.5));
            b.quad_to(at(0.5, 1.0), z);
        }
        // The document's own: its profile (as a rounded corner while it isn't known).
        CornerKind::Custom(id, v) => match custom_profile(id, v) {
            Some(p) => return p,
            None => b.curve_to(at(1.0 - K, 0.0), at(0.0, 1.0 - K), z),
        },
        _ => {
            // The ornaments: their points, straight or drawn smoothly through.
            if let Some((pts, smooth)) = k.ornament() {
                let q: Vec<Point> = pts.iter().map(|&(x, y)| at(x, y)).collect();
                if smooth {
                    for i in 0..q.len().saturating_sub(1) {
                        let p0 = q[i.saturating_sub(1)];
                        let (p1, p2) = (q[i], q[i + 1]);
                        let p3 = q[(i + 2).min(q.len() - 1)];
                        b.curve_to(p1 + (p2 - p0) / 6.0, p2 - (p3 - p1) / 6.0, p2);
                    }
                } else {
                    for pt in q.iter().skip(1) {
                        b.line_to(*pt);
                    }
                }
                return b;
            }
            match k {
                CornerKind::Stepped => {
                    b.line_to(at(1.0, 0.5));
                    b.line_to(at(0.5, 0.5));
                    b.line_to(at(0.5, 1.0));
                    b.line_to(z);
                }
                CornerKind::DoubleBevel => {
                    b.line_to(at(0.293, 0.293));
                    b.line_to(z);
                }
                CornerKind::VNotch => {
                    b.line_to(at(0.8, 0.8));
                    b.line_to(z);
                }
                CornerKind::Wave => {
                    b.quad_to(at(0.5, 0.0), at(0.5, 0.5));
                    b.quad_to(at(0.5, 1.0), z);
                }
                CornerKind::RoundInset => {
                    b.line_to(at(1.0, 0.45));
                    b.curve_to(at(1.0, 0.45 + 0.55 * K), at(0.45 + 0.55 * K, 1.0), at(0.45, 1.0));
                    b.line_to(z);
                }
                CornerKind::Spike => {
                    b.line_to(at(-0.3, -0.3));
                    b.line_to(z);
                }
                _ => {
                    // Petal: a bulge out past the corner.
                    b.curve_to(at(0.15, -0.35), at(-0.35, 0.15), z);
                }
            }
        }
    }
    b
}

/// A corner's profile ready to edit in the corner editor: once across the corner, and how many
/// times it repeats («Concha» and «Dientes»: one scallop or tooth, repeated).
pub fn corner_period(k: CornerKind) -> (kurbo::BezPath, u8) {
    let n = match k {
        // Its own profile as it was made (before its repeats and mirroring).
        CornerKind::Custom(id, _) => match custom_corner(id) {
            Some(c) => return (c.corner.path.to_bez(), c.corner.repeat.max(1)),
            None => 1,
        },
        _ if k.counts() => k.repeats().unwrap_or(1),
        _ => 1,
    };
    let full = corner_profile(k);
    if n < 2 {
        return (full, 1);
    }
    // The first of the `n` copies (what ends no further across than 1/n), made whole.
    let along = |p: Point| (1.0 + p.y - p.x) / 2.0;
    let mut one = kurbo::BezPath::new();
    for el in full.elements() {
        let end = match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => *p,
            PathEl::ClosePath => break,
        };
        if !one.elements().is_empty() && along(end) > 1.0 / n as f64 + 1e-6 {
            break;
        }
        one.push(*el);
    }
    one.apply_affine(repeat_place(0, n).inverse());
    (one, n as u8)
}

/// Copy `j` of `n` across a corner (each `1/n` as big, one after another from (1, 0)), in the
/// corner's frame.
fn repeat_place(j: usize, n: usize) -> Affine {
    let n = n.max(1) as f64;
    Affine::new([1.0 / n, 0.0, 0.0, 1.0 / n, 1.0 - (j as f64 + 1.0) / n, j as f64 / n])
}

/// A corner's profile made `k` times as deep across the straight cut between its ends (0 flat,
/// 1 as it is), in the corner's frame.
fn depth_place(k: f64) -> Affine {
    Affine::new([(1.0 + k) / 2.0, (k - 1.0) / 2.0, (k - 1.0) / 2.0, (1.0 + k) / 2.0, (1.0 - k) / 2.0, (1.0 - k) / 2.0])
}

/// A corner kind of the document's own (made in the corner editor, kept in its library by name):
/// its profile in the corner's frame from (1, 0) to (0, 1) (see `cornered_rect`), how many times
/// it repeats across the corner, and whether it is mirrored (its two sides swapped).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomCorner {
    pub name: String,
    pub path: VPath,
    pub repeat: u8,
    pub mirror: bool,
}

impl Default for CustomCorner {
    fn default() -> Self {
        CustomCorner { name: String::new(), path: VPath::default(), repeat: 1, mirror: false }
    }
}

/// A document's own corner as every drawing knows it (outlines are drawn without their document
/// at hand): its profile ready to draw, its name and which way it goes.
pub struct KnownCorner {
    pub corner: CustomCorner,
    pub name: &'static str,
    /// The profile mirrored as asked, from (1, 0) to (0, 1).
    pub path: kurbo::BezPath,
    /// It cuts into the shape more than it stands out of it.
    pub cuts_in: bool,
}

type KnownCorners = std::sync::RwLock<std::collections::HashMap<u32, std::sync::Arc<KnownCorner>>>;

fn known_corners() -> &'static KnownCorners {
    static KNOWN: std::sync::OnceLock<KnownCorners> = std::sync::OnceLock::new();
    KNOWN.get_or_init(Default::default)
}

/// The document's own corner `id`, once it has been seen (opened or made).
pub fn custom_corner(id: u32) -> Option<std::sync::Arc<KnownCorner>> {
    known_corners().read().ok()?.get(&id).cloned()
}

/// Makes a document's own corners known to every drawing (when it opens, and as they are made).
pub fn register_corners(list: &[CustomCorner]) {
    for c in list {
        c.register();
    }
}

impl CustomCorner {
    /// Its id: the same for the same profile, repeats and mirroring, whatever its name (the
    /// corners of rectangles refer to it by this).
    pub fn id(&self) -> u32 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |x: u64| {
            for b in x.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        eat(self.repeat.max(1) as u64);
        eat(self.mirror as u64);
        for s in &self.path.subs {
            eat(s.closed as u64 + 2);
            for n in &s.nodes {
                for c in [n.p, n.cin, n.cout] {
                    eat(c[0].to_bits());
                    eat(c[1].to_bits());
                }
            }
        }
        (h ^ (h >> 32)) as u32
    }
    /// Its kind for a rectangle's corners: as drawn, or repeated as many times as it was made.
    pub fn kind(&self) -> CornerKind {
        self.register();
        CornerKind::Custom(self.id(), self.default_shape())
    }
    /// The shape (0–100) a rectangle's corners first take it with: as made (50), or repeated as
    /// many times as made.
    pub fn default_shape(&self) -> u8 {
        if self.repeat >= 2 {
            (((self.repeat.min(10) as f64 - 2.0) / 8.0) * 100.0).round() as u8
        } else {
            50
        }
    }
    /// Its profile as made, mirrored when asked: from (1, 0) to (0, 1) in the corner's frame.
    pub fn base(&self) -> kurbo::BezPath {
        let path = ends_on_sides(first_piece(&self.path.to_bez()));
        if self.mirror {
            (Affine::new([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]) * path).reverse_subpaths()
        } else {
            path
        }
    }
    /// How it cuts a corner (see `corner_profile`) with the shape `v` (0–100).
    pub fn profile(&self, v: u8) -> Option<kurbo::BezPath> {
        place_custom(&self.base(), self.repeat, v)
    }
    /// Known to every drawing from now on (by its latest name).
    pub fn register(&self) {
        let id = self.id();
        if let Ok(known) = known_corners().read() {
            if known.get(&id).is_some_and(|k| k.name == self.name.as_str() || (self.name.trim().is_empty() && k.name == "Personalizada")) {
                return;
            }
        }
        let name: &'static str = if self.name.trim().is_empty() { "Personalizada" } else { Box::leak(self.name.clone().into_boxed_str()) };
        let path = self.base();
        // Which way it goes: the area between it and the straight cut from (0, 1) back to (1, 0)
        // (positive when it runs inside the shape).
        let mut closed = path.clone();
        closed.close_path();
        let cuts_in = kurbo::Shape::area(&closed) > 0.0;
        let k = KnownCorner { corner: self.clone(), name, path, cuts_in };
        if let Ok(mut known) = known_corners().write() {
            known.insert(id, std::sync::Arc::new(k));
        }
    }
    /// A corner from any path: its first outline (opened at its two farthest nodes when it is
    /// closed) set across the corner, its leftmost end on the side coming in.
    pub fn from_path(name: &str, path: &kurbo::BezPath) -> Option<CustomCorner> {
        let mut first = first_outline(path)?;
        let (s, e) = (start_of(&first)?, end_of_path(&first)?);
        if e.x < s.x || (e.x == s.x && e.y < s.y) {
            first = first.reverse_subpaths();
        }
        let p = profile_of(&first);
        (p.elements().len() >= 2).then(|| CustomCorner { name: name.to_string(), path: VPath::from_bez(&p), repeat: 1, mirror: false })
    }
}

/// A path's first outline, open (a closed one from its first node of the two farthest apart to
/// the other, the way it runs).
fn first_outline(path: &kurbo::BezPath) -> Option<kurbo::BezPath> {
    let vp = VPath::from_bez(path);
    let sub = vp.subs.into_iter().find(|s| s.nodes.len() >= 2)?;
    if !sub.closed {
        return Some(VPath { subs: vec![sub] }.to_bez());
    }
    let n = sub.nodes.len();
    let mut best = (0usize, 1usize, -1.0f64);
    for i in 0..n {
        for j in i + 1..n {
            let d = (sub.nodes[i].p[0] - sub.nodes[j].p[0]).hypot(sub.nodes[i].p[1] - sub.nodes[j].p[1]);
            if d > best.2 {
                best = (i, j, d);
            }
        }
    }
    let mut nodes: Vec<crate::model::PNode> = (best.0..=best.1).map(|k| sub.nodes[k]).collect();
    if let Some(f) = nodes.first_mut() {
        f.cin = f.p;
    }
    if let Some(l) = nodes.last_mut() {
        l.cout = l.p;
    }
    Some(VPath { subs: vec![crate::model::SubPath { nodes, closed: false }] }.to_bez())
}

fn start_of(b: &kurbo::BezPath) -> Option<Point> {
    match b.elements().first()? {
        PathEl::MoveTo(p) => Some(*p),
        _ => None,
    }
}

fn end_of_path(b: &kurbo::BezPath) -> Option<Point> {
    b.elements().iter().rev().find_map(|el| match el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => Some(*p),
        PathEl::ClosePath => None,
    })
}

/// An open path set across a corner: its first point on (1, 0), its last on (0, 1) (turned,
/// scaled and mirrored as one piece, so that what rises above it, from its first end to its
/// last, stands out of the corner).
fn profile_of(path: &kurbo::BezPath) -> kurbo::BezPath {
    let b = first_piece(path);
    let (Some(s), Some(e)) = (start_of(&b), end_of_path(&b)) else { return kurbo::BezPath::new() };
    let d = e - s;
    let l2 = d.hypot2();
    if l2 < 1e-18 {
        return kurbo::BezPath::new();
    }
    // z ↦ A·conj(z − s) + (1, 0), with A·conj(d) = (−1, 1): a mirrored turn and scale.
    let (ar, ai) = ((-d.x - d.y) / l2, (d.x - d.y) / l2);
    let f = Affine::translate((1.0, 0.0)) * Affine::new([ar, ai, ai, -ar, 0.0, 0.0]) * Affine::translate(-s.to_vec2());
    ends_on_sides(f * b)
}

/// A path's first piece (up to its next start or its close).
fn first_piece(path: &kurbo::BezPath) -> kurbo::BezPath {
    let mut one: Vec<PathEl> = vec![];
    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) if !one.is_empty() => break,
            PathEl::ClosePath => break,
            _ => one.push(*el),
        }
    }
    kurbo::BezPath::from_vec(one)
}

/// A profile exactly on the corner's sides at both ends: (1, 0) and (0, 1).
fn ends_on_sides(b: kurbo::BezPath) -> kurbo::BezPath {
    let mut els: Vec<PathEl> = b.elements().to_vec();
    if els.len() < 2 {
        return kurbo::BezPath::new();
    }
    if let Some(PathEl::MoveTo(p)) = els.first_mut() {
        *p = Point::new(1.0, 0.0);
    }
    if let Some(PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p)) = els.last_mut() {
        *p = Point::new(0.0, 1.0);
    }
    kurbo::BezPath::from_vec(els)
}

/// A document's own corner drawn in the corner's frame: repeated as many times as asked, or as
/// deep as asked (0–100, 50 as made).
fn custom_profile(id: u32, v: u8) -> Option<kurbo::BezPath> {
    let c = custom_corner(id)?;
    place_custom(&c.path, c.corner.repeat, v)
}

/// A profile (from (1, 0) to (0, 1)) repeated across the corner as many times as the shape `v`
/// says (when it repeats), or made as deep as it says (50: as it is).
fn place_custom(base: &kurbo::BezPath, repeat: u8, v: u8) -> Option<kurbo::BezPath> {
    if base.elements().len() < 2 {
        return None;
    }
    let mut b = kurbo::BezPath::new();
    b.move_to(Point::new(1.0, 0.0));
    if repeat >= 2 {
        // As «Concha» counts its scallops: 2 to 10.
        let n = 2 + ((v.min(100) as f64 / 100.0) * 8.0).round() as usize;
        for j in 0..n {
            let f = repeat_place(j, n);
            for el in base.elements().iter().skip(1) {
                b.push(f * *el);
            }
        }
    } else {
        let f = depth_place(v.min(100) as f64 / 50.0);
        for el in base.elements().iter().skip(1) {
            b.push(f * *el);
        }
    }
    Some(b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ArrowHead {
    #[default]
    None,
    Triangle,
    Open,
    Circle,
    Square,
    Diamond,
    Bar,
    /// UML: inheritance (a hollow triangle) and aggregation (a hollow diamond).
    HollowTriangle,
    HollowDiamond,
    /// Entity-relationship cardinalities (crow's foot): many, one or many, zero or many, one and
    /// only one, zero or one.
    CrowMany,
    CrowOneMany,
    CrowZeroMany,
    CrowOne,
    CrowZeroOne,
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
    /// Stretch: only the part between these two places (motif units along it) stretches with the
    /// line; before and after keep their proportions (Illustrator's stretch between guides), so
    /// an arrow's head and tail stay arrow-shaped on any line.
    pub keep_ends: Option<[f64; 2]>,
}

impl Default for Motif {
    fn default() -> Self {
        Motif { name: String::new(), shapes: vec![], image: None, w: 1.0, h: 1.0, mode: MotifMode::Repeat, size: 1.0, spacing: 0.1, rotate: true, scatter: 0.0, jitter: 0.0, seed: 3, keep_line: false, tint: true, keep_ends: None }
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

/// A shape filled `fill` and outlined `line` wide in `ink` (motif units).
fn tone(d: &str, fill: u32, ink: Option<(u32, f64)>) -> MotifShape {
    MotifShape { path: VPath::from_bez(&BezPath::from_svg(d).unwrap_or_default()), fill: Paint::Solid(Rgba::hex(fill)), stroke: ink.map(|(c, w)| (Paint::Solid(Rgba::hex(c)), w)) }
}

/// A line only, `w` wide in `ink`.
fn line_only(d: &str, ink: u32, w: f64) -> MotifShape {
    MotifShape { path: VPath::from_bez(&BezPath::from_svg(d).unwrap_or_default()), fill: Paint::None, stroke: Some((Paint::Solid(Rgba::hex(ink)), w)) }
}

/// A twisted rope, 0.42 × 1: one fat slanted strand (with its sheen) per copy; each one lies
/// over the next, as the strands of a rope do.
pub fn rope_shapes() -> Vec<MotifShape> {
    let turn = kurbo::Affine::rotate_about(-0.95, kurbo::Point::new(0.21, 0.5));
    let strand = turn * kurbo::Ellipse::new((0.21, 0.5), (0.62, 0.2), 0.0).to_path(0.004);
    let sheen = turn * BezPath::from_svg("M-0.30 0.44 C-0.05 0.40 0.40 0.40 0.70 0.45").unwrap_or_default();
    vec![
        MotifShape { path: VPath::from_bez(&strand), fill: Paint::Solid(Rgba::hex(0xC9A36A)), stroke: Some((Paint::Solid(Rgba::hex(0x7B5A2B)), 0.035)) },
        MotifShape { path: VPath::from_bez(&sheen), fill: Paint::None, stroke: Some((Paint::Solid(Rgba::hex(0xF1DDB3)), 0.05)) },
    ]
}

/// Basket weave, 2 × 1: three slats across, then three along.
pub fn basket_shapes() -> Vec<MotifShape> {
    let mut v = vec![];
    for x in [0.08, 0.39, 0.70] {
        let b = kurbo::RoundedRect::new(x, 0.06, x + 0.22, 0.94, 0.05).to_path(0.01);
        v.push(MotifShape { path: VPath::from_bez(&b), fill: Paint::Solid(Rgba::hex(0xD6A85F)), stroke: Some((Paint::Solid(Rgba::hex(0x8B5E2A)), 0.03)) });
    }
    for y in [0.06, 0.37, 0.68] {
        let b = kurbo::RoundedRect::new(1.04, y, 1.96, y + 0.26, 0.05).to_path(0.01);
        v.push(MotifShape { path: VPath::from_bez(&b), fill: Paint::Solid(Rgba::hex(0xB8823A)), stroke: Some((Paint::Solid(Rgba::hex(0x8B5E2A)), 0.03)) });
    }
    v
}

/// A Greek key (meander), 1 × 1, drawn as a line.
pub fn greek_key_shapes() -> Vec<MotifShape> {
    vec![line_only("M0 0.92 L1.0 0.92 M0.08 0.92 L0.08 0.10 L0.86 0.10 L0.86 0.72 L0.32 0.72 L0.32 0.34 L0.62 0.34 L0.62 0.54", 0x1D3557, 0.09)]
}

/// Pearls on a thread, 1.5 × 1: a pearl with its gleam and a small bead.
pub fn pearl_shapes() -> Vec<MotifShape> {
    let circle = |x: f64, y: f64, r: f64| kurbo::Circle::new((x, y), r).to_path(0.005);
    vec![
        line_only("M0 0.5 L1.5 0.5", 0xB9AE9C, 0.025),
        MotifShape { path: VPath::from_bez(&circle(0.5, 0.5, 0.42)), fill: Paint::Solid(Rgba::hex(0xF4EFE6)), stroke: Some((Paint::Solid(Rgba::hex(0xB9AE9C)), 0.03)) },
        MotifShape { path: VPath::from_bez(&circle(0.37, 0.36, 0.1)), fill: Paint::Solid(Rgba::WHITE), stroke: None },
        MotifShape { path: VPath::from_bez(&circle(1.22, 0.5, 0.16)), fill: Paint::Solid(Rgba::hex(0xD9CFC0)), stroke: Some((Paint::Solid(Rgba::hex(0xB9AE9C)), 0.03)) },
    ]
}

/// A laurel branch, 1.2 × 1: its stem and a leaf to each side.
pub fn laurel_shapes() -> Vec<MotifShape> {
    vec![
        line_only("M0 0.5 L1.2 0.5", 0x2D6A4F, 0.05),
        tone("M0.15 0.5 C0.3 0.18 0.55 0.06 0.78 0.10 C0.66 0.30 0.42 0.46 0.15 0.5 Z", 0x40916C, Some((0x1B4332, 0.02))),
        tone("M0.55 0.5 C0.7 0.82 0.95 0.94 1.18 0.90 C1.06 0.70 0.82 0.54 0.55 0.5 Z", 0x52B788, Some((0x1B4332, 0.02))),
    ]
}

/// A zip, 0.8 × 1: its two tapes and a tooth to each side.
pub fn zipper_shapes() -> Vec<MotifShape> {
    let rr = |x0: f64, y0: f64, x1: f64, y1: f64, r: f64| VPath::from_bez(&kurbo::RoundedRect::new(x0, y0, x1, y1, r).to_path(0.005));
    vec![
        MotifShape { path: rr(0.0, 0.0, 0.8, 0.13, 0.0), fill: Paint::Solid(Rgba::hex(0x2B2D42)), stroke: None },
        MotifShape { path: rr(0.0, 0.87, 0.8, 1.0, 0.0), fill: Paint::Solid(Rgba::hex(0x2B2D42)), stroke: None },
        MotifShape { path: rr(0.05, 0.12, 0.38, 0.54, 0.06), fill: Paint::Solid(Rgba::hex(0xC9C9C9)), stroke: Some((Paint::Solid(Rgba::hex(0x7D7D7D)), 0.03)) },
        MotifShape { path: rr(0.45, 0.46, 0.78, 0.88, 0.06), fill: Paint::Solid(Rgba::hex(0xB3B3B3)), stroke: Some((Paint::Solid(Rgba::hex(0x7D7D7D)), 0.03)) },
    ]
}

/// Barbed wire, 1.6 × 1: two twisted strands and a barb.
pub fn barbed_shapes() -> Vec<MotifShape> {
    vec![
        line_only("M0 0.42 C0.4 0.30 0.8 0.70 1.2 0.58 C1.4 0.52 1.5 0.45 1.6 0.42", 0x6C757D, 0.05),
        line_only("M0 0.58 C0.4 0.70 0.8 0.30 1.2 0.42 C1.4 0.48 1.5 0.55 1.6 0.58", 0x868E96, 0.05),
        line_only("M0.68 0.16 L0.92 0.84 M0.92 0.16 L0.68 0.84", 0x495057, 0.05),
    ]
}

/// A hand stitch, 1 × 1: one slanted stitch.
pub fn stitch_shapes() -> Vec<MotifShape> {
    let b = kurbo::RoundedRect::new(0.18, 0.42, 0.82, 0.58, 0.08).to_path(0.005);
    let b = kurbo::Affine::rotate_about(-0.35, kurbo::Point::new(0.5, 0.5)) * b;
    vec![MotifShape { path: VPath::from_bez(&b), fill: Paint::Solid(Rgba::hex(0xE63946)), stroke: Some((Paint::Solid(Rgba::hex(0x9D0208)), 0.02)) }]
}

/// A running wave (Vitruvian scroll), 1.2 × 1, drawn as a line.
pub fn wave_scroll_shapes() -> Vec<MotifShape> {
    vec![line_only("M0 0.75 C0.25 0.75 0.35 0.25 0.6 0.25 C0.85 0.25 0.9 0.55 0.72 0.6 C0.58 0.64 0.52 0.48 0.62 0.44 M0.6 0.25 C0.95 0.25 1.05 0.75 1.2 0.75", 0x1D3557, 0.07)]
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
    pub const ALL: [ArrowHead; 14] = [
        ArrowHead::None,
        ArrowHead::Triangle,
        ArrowHead::Open,
        ArrowHead::Circle,
        ArrowHead::Square,
        ArrowHead::Diamond,
        ArrowHead::Bar,
        ArrowHead::HollowTriangle,
        ArrowHead::HollowDiamond,
        ArrowHead::CrowMany,
        ArrowHead::CrowOneMany,
        ArrowHead::CrowZeroMany,
        ArrowHead::CrowOne,
        ArrowHead::CrowZeroOne,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ArrowHead::None => "Ninguna",
            ArrowHead::Triangle => "Flecha",
            ArrowHead::Open => "Flecha abierta",
            ArrowHead::Circle => "Círculo",
            ArrowHead::Square => "Cuadrado",
            ArrowHead::Diamond => "Rombo",
            ArrowHead::Bar => "Barra",
            ArrowHead::HollowTriangle => "Triángulo hueco (herencia)",
            ArrowHead::HollowDiamond => "Rombo hueco (agregación)",
            ArrowHead::CrowMany => "Muchos",
            ArrowHead::CrowOneMany => "Uno o muchos",
            ArrowHead::CrowZeroMany => "Cero o muchos",
            ArrowHead::CrowOne => "Uno y solo uno",
            ArrowHead::CrowZeroOne => "Cero o uno",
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
    /// In front of the object (the object its far face) instead of behind it.
    #[serde(default)]
    pub front: bool,
    /// The far face's size, % of the object's (100: the same; less: it narrows to a point).
    #[serde(default = "full_base")]
    pub base: f64,
    /// How its faces are coloured: one colour (0), the object's fill (1), or shaded from `color`
    /// by the object to `color2` at the far end (2).
    #[serde(default)]
    pub color_mode: u8,
    #[serde(default = "far_colour")]
    pub color2: Rgba,
    /// Where the light comes from (degrees, 0 = from the right, 90 = from below) and how strong
    /// it is (0..1).
    #[serde(default = "light_from")]
    pub light: f64,
    #[serde(default = "full_power")]
    pub power: f32,
    /// A bevel round the object's face: how wide (points; 0: none).
    #[serde(default)]
    pub bevel: f64,
    /// The far face (the base) left without fill: the sides end in an open rim.
    #[serde(default)]
    pub open_base: bool,
}

fn full_base() -> f64 {
    100.0
}

fn far_colour() -> Rgba {
    Rgba::hex(0x0E0A24)
}

fn light_from() -> f64 {
    233.0
}

fn full_power() -> f32 {
    1.0
}

impl Default for Extrude {
    fn default() -> Self {
        Extrude { depth: 24.0, angle: 45.0, color: Rgba::hex(0x3B2A7A), shade: 0.45, front: false, base: 100.0, color_mode: 0, color2: far_colour(), light: light_from(), power: 1.0, bevel: 0.0, open_base: false }
    }
}

/// CorelDRAW's six kinds of extrusion: where it goes (behind or in front of the object) and how
/// its far face is (smaller, larger or the same, parallel).
pub const EXTRUDE_KINDS: [(&str, bool, f64); 6] = [("Atrás pequeño", false, 55.0), ("Adelante pequeño", true, 55.0), ("Atrás grande", false, 150.0), ("Adelante grande", true, 150.0), ("Atrás paralelo", false, 100.0), ("Adelante paralelo", true, 100.0)];

impl Extrude {
    /// Which of the six kinds it is (by where it goes and its far face's size).
    pub fn kind(&self) -> usize {
        let size = if (self.base - 100.0).abs() < 0.5 { 2 } else if self.base < 100.0 { 0 } else { 1 };
        size * 2 + usize::from(self.front)
    }
}

/// How a warp bends an object (Illustrator's Warp effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WarpKind {
    #[default]
    Arc,
    ArcLower,
    ArcUpper,
    Arch,
    Bulge,
    ShellLower,
    ShellUpper,
    Flag,
    Wave,
    Fish,
    Rise,
    Fisheye,
    Inflate,
    Squeeze,
    Twist,
}

impl WarpKind {
    pub const ALL: [WarpKind; 15] = [WarpKind::Arc, WarpKind::ArcLower, WarpKind::ArcUpper, WarpKind::Arch, WarpKind::Bulge, WarpKind::ShellLower, WarpKind::ShellUpper, WarpKind::Flag, WarpKind::Wave, WarpKind::Fish, WarpKind::Rise, WarpKind::Fisheye, WarpKind::Inflate, WarpKind::Squeeze, WarpKind::Twist];
    pub fn name(self) -> &'static str {
        match self {
            WarpKind::Arc => "Arco",
            WarpKind::ArcLower => "Arco inferior",
            WarpKind::ArcUpper => "Arco superior",
            WarpKind::Arch => "Arco de puente",
            WarpKind::Bulge => "Abombar",
            WarpKind::ShellLower => "Concha inferior",
            WarpKind::ShellUpper => "Concha superior",
            WarpKind::Flag => "Bandera",
            WarpKind::Wave => "Onda",
            WarpKind::Fish => "Pez",
            WarpKind::Rise => "Ascender",
            WarpKind::Fisheye => "Ojo de pez",
            WarpKind::Inflate => "Inflar",
            WarpKind::Squeeze => "Comprimir",
            WarpKind::Twist => "Torcer",
        }
    }
}

/// A warp: its kind, how much it bends (-1..1) and how much it distorts across and down
/// (-1..1, a perspective of its own).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warp {
    pub kind: WarpKind,
    pub bend: f64,
    pub hdist: f64,
    pub vdist: f64,
}

impl Default for Warp {
    fn default() -> Self {
        Warp { kind: WarpKind::Arc, bend: 0.5, hdist: 0.0, vdist: 0.0 }
    }
}

impl Warp {
    /// Where (u, v) of the box (0..1) goes.
    pub fn map(&self, u: f64, v: f64) -> (f64, f64) {
        use std::f64::consts::PI;
        let b = self.bend.clamp(-1.0, 1.0);
        let (cu, cv) = (u - 0.5, v - 0.5);
        let arch = 1.0 - 4.0 * cu * cu;
        let (mut x, mut y) = match self.kind {
            WarpKind::Arc => {
                if b.abs() < 1e-4 {
                    (u, v)
                } else {
                    // Wrapped round a circle: the box's middle row becomes an arc as long as it was
                    // (worked out in widths, the box taken as half as tall as wide).
                    let hf = 0.5;
                    let (vv, up) = if b > 0.0 { (v, true) } else { (1.0 - v, false) };
                    let rad = 1.0 / (b.abs() * PI * 0.9);
                    let y = (vv - 0.5) * hf;
                    let r = (rad - y).max(1e-6);
                    let th = cu / rad;
                    let (xx, yy) = (0.5 + r * th.sin(), 0.5 + (rad - r * th.cos()) / hf);
                    (xx, if up { yy } else { 1.0 - yy })
                }
            }
            WarpKind::ArcLower => (u, v + b * 0.35 * arch * v),
            WarpKind::ArcUpper => (u, v - b * 0.35 * arch * (1.0 - v)),
            WarpKind::Arch => (u, v - b * 0.35 * arch),
            WarpKind::Bulge => (u, v + b * 0.35 * arch * (2.0 * v - 1.0)),
            WarpKind::ShellLower => (0.5 + cu * (1.0 - b * 0.25 * (1.0 - v)), v + b * 0.4 * arch * v * v),
            WarpKind::ShellUpper => (0.5 + cu * (1.0 - b * 0.25 * v), v - b * 0.4 * arch * (1.0 - v) * (1.0 - v)),
            WarpKind::Flag => (u, v + b * 0.14 * (2.0 * PI * u).sin()),
            WarpKind::Wave => (u, v + b * 0.12 * (2.0 * PI * u).sin() * (1.0 - 2.0 * cv.abs() * 0.6)),
            WarpKind::Fish => {
                let f = 1.0 + b * 0.9 * (PI * u).sin() * (1.0 - u) - b * 0.35 * u;
                (u, 0.5 + cv * f)
            }
            WarpKind::Rise => (u, v - b * 0.45 * (u * u - u * 0.5)),
            WarpKind::Fisheye => {
                let r = ((cu * cu + cv * cv).sqrt() / 0.7071).min(1.0);
                let f = 1.0 + b * 0.6 * (1.0 - r * r);
                (0.5 + cu * f, 0.5 + cv * f)
            }
            WarpKind::Inflate => (0.5 + cu * (1.0 + b * 0.5 * (1.0 - 4.0 * cv * cv)), 0.5 + cv * (1.0 + b * 0.5 * arch)),
            WarpKind::Squeeze => (0.5 + cu * (1.0 - b * 0.5 * (1.0 - 4.0 * cv * cv)), 0.5 + cv * (1.0 + b * 0.3 * arch)),
            WarpKind::Twist => {
                let r = ((cu * cu + cv * cv).sqrt() / 0.7071).min(1.0);
                let th = b * PI * 0.6 * (1.0 - r);
                let (s, c) = th.sin_cos();
                (0.5 + cu * c - cv * s, 0.5 + cu * s + cv * c)
            }
        };
        // Its own distortion: one side larger than the other, across and down.
        if self.hdist.abs() > 1e-6 {
            y = 0.5 + (y - 0.5) * (1.0 + self.hdist.clamp(-1.0, 1.0) * (x - 0.5) * 1.2);
        }
        if self.vdist.abs() > 1e-6 {
            x = 0.5 + (x - 0.5) * (1.0 + self.vdist.clamp(-1.0, 1.0) * (y - 0.5) * 1.2);
        }
        (x, y)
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
    /// A warp (arc, bulge, flag, fisheye, twist...), before the envelope and the perspective.
    pub warp: Option<Warp>,
    /// The envelope's shape when it came from the list (0 puff, 1 pinch, 2 funnel) and how much.
    pub envelope_kind: Option<u8>,
    pub envelope_amount: f64,
    /// A contour (Silueta): copies of the outline stepped outward or inward.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contour: Option<Contour>,
}

/// A contour (Silueta, CorelDRAW's and TraceDraw's Contour): the object's outline repeated in
/// steps outward, inward or to its middle, each a little further, coloured from the object's own
/// fill and outline to the last step's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contour {
    /// 0 outside, 1 inside, 2 to the middle.
    pub dir: u8,
    pub steps: u32,
    /// The distance between one step and the next (points).
    pub offset: f64,
    /// Its corners: 0 mitered, 1 round, 2 beveled.
    pub corners: u8,
    /// The last step's fill and outline colours.
    pub fill: Rgba,
    pub stroke: Rgba,
}

impl Default for Contour {
    fn default() -> Self {
        Contour { dir: 0, steps: 4, offset: 6.0, corners: 1, fill: Rgba::hex(0xF2F0FF), stroke: Rgba::hex(0x7B5CFF) }
    }
}

impl VectorFx {
    pub fn warps(&self) -> bool {
        self.envelope.is_some() || self.perspective.is_some() || self.warp.is_some()
    }
    /// Where (u, v) of the box (0..1) goes after the warp, the envelope and the perspective, in
    /// box units.
    pub fn warp_uv(&self, u: f64, v: f64) -> (f64, f64) {
        let (mut x, mut y) = match &self.warp {
            Some(w) => w.map(u, v),
            None => (u, v),
        };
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
        // Straight stretches are cut into short ones first, so they bend too (a rectangle's
        // sides follow an arc, a flag's wave...).
        let step = (b.width().max(b.height()) / 64.0).max(tol * 4.0);
        let mut out = BezPath::new();
        let (mut start, mut last) = (Point::ZERO, Point::ZERO);
        let along = |out: &mut BezPath, from: Point, to: Point| {
            let n = ((from.distance(to) / step).ceil() as usize).clamp(1, 256);
            for i in 1..=n {
                out.line_to(map(from.lerp(to, i as f64 / n as f64)));
            }
        };
        kurbo::flatten(path.elements().iter().copied(), tol, |el| match el {
            PathEl::MoveTo(p) => {
                out.move_to(map(p));
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                along(&mut out, last, p);
                last = p;
            }
            PathEl::ClosePath => {
                if last.distance(start) > 1e-9 {
                    along(&mut out, last, start);
                }
                out.close_path();
                last = start;
            }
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
    /// Its name (Crear tabla ▸ General).
    #[serde(default)]
    pub name: String,
    /// How many rows at its top are headers (with `header` on; 0 counts as one).
    #[serde(default)]
    pub heads: usize,
    /// The header rows again at the top of each part, when it continues on another page.
    #[serde(default)]
    pub repeat_header: bool,
    /// Kept whole on one Lienzo (never split across pages).
    #[serde(default = "yes")]
    pub keep_whole: bool,
    /// Where the text sits in its cells, top to bottom (centred in tables made before).
    #[serde(default = "middle")]
    pub valign: VAlign,
    /// How the table's own lines are drawn (Trazado de celda ▸ Estilo).
    #[serde(default)]
    pub line_style: LineKind,
    /// Which of the table's own lines show: its outline, the lines between rows and the lines
    /// between columns (each cell may have its own lines over these).
    #[serde(default = "all_rules")]
    pub rules: [bool; 3],
    /// The space round the text in its cells: left, top, right and bottom (None: `pad` all round).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pads: Option<[f64; 4]>,
    /// Merged cells: first row and column, last row and column (inclusive).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merges: Vec<[usize; 4]>,
    /// What cells hold besides text: a picture or a graphic, fitted inside them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<CellObject>,
    /// Cells with a fill or an outline of their own (over the table's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cell_looks: Vec<CellLook>,
    /// Anchored in text that goes on in another frame: it shows its rows up to this one (the
    /// rest go on in parts there). Set by the layout.
    #[serde(skip)]
    pub view: Option<usize>,
    /// A part of a table that goes on from another frame (made by the layout; what's edited in
    /// it goes back to the table).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<TablePart>,
}

/// Where a part of a table comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TablePart {
    /// The table it continues.
    pub of: u64,
    /// Its first row of the table, and how many header rows it repeats on top.
    pub start: usize,
    pub head: usize,
    /// Its content as it was made (to tell whether it was edited since).
    pub hash: u64,
}

/// A cell's own look: fill, lines, padding, alignment and type (each None: the table's).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellLook {
    pub row: usize,
    pub col: usize,
    #[serde(default)]
    pub fill: Option<Rgba>,
    /// An outline on every side (colour, width), as documents made before kept it; `sides`
    /// goes over it.
    #[serde(default)]
    pub border: Option<(Rgba, f64)>,
    /// Its own lines: left, top, right and bottom (a width of 0: no line there).
    #[serde(default)]
    pub sides: [Option<CellLine>; 4],
    /// The space round its content: left, top, right and bottom.
    #[serde(default)]
    pub pad: Option<[f64; 4]>,
    #[serde(default)]
    pub halign: Option<Align>,
    #[serde(default)]
    pub valign: Option<VAlign>,
    #[serde(default)]
    pub font: Option<CellFont>,
}

impl CellLook {
    /// Sets nothing of its own.
    pub fn is_plain(&self) -> bool {
        self.fill.is_none() && self.border.is_none() && self.sides.iter().all(|s| s.is_none()) && self.pad.is_none() && self.halign.is_none() && self.valign.is_none() && self.font.as_ref().is_none_or(|f| f.is_plain())
    }
}

/// How a cell's line is drawn (LibreOffice's line styles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineKind {
    #[default]
    Solid,
    Dotted,
    Dashed,
    FineDashed,
    DashDot,
    DashDotDot,
    Double,
    ThinThick,
    ThickThin,
}

impl LineKind {
    pub const ALL: [LineKind; 9] = [LineKind::Solid, LineKind::Dotted, LineKind::Dashed, LineKind::FineDashed, LineKind::DashDot, LineKind::DashDotDot, LineKind::Double, LineKind::ThinThick, LineKind::ThickThin];
    pub fn name(self) -> &'static str {
        match self {
            LineKind::Solid => "Continua",
            LineKind::Dotted => "Punteada",
            LineKind::Dashed => "Discontinua",
            LineKind::FineDashed => "Discontinua fina",
            LineKind::DashDot => "Raya y punto",
            LineKind::DashDotDot => "Raya, punto, punto",
            LineKind::Double => "Doble",
            LineKind::ThinThick => "Fina y gruesa",
            LineKind::ThickThin => "Gruesa y fina",
        }
    }
    /// Its dashes for a line `w` points wide (empty: unbroken).
    pub fn dashes(self, w: f64) -> Vec<f64> {
        let w = w.max(0.25);
        match self {
            LineKind::Dotted => vec![w, w * 1.4],
            LineKind::Dashed => vec![w * 4.0, w * 2.5],
            LineKind::FineDashed => vec![w * 2.0, w * 1.6],
            LineKind::DashDot => vec![w * 4.0, w * 1.6, w, w * 1.6],
            LineKind::DashDotDot => vec![w * 4.0, w * 1.6, w, w * 1.6, w, w * 1.6],
            _ => vec![],
        }
    }
    /// Two lines side by side: the first line's, the gap's and the second line's share of the
    /// width.
    pub fn double(self) -> Option<(f64, f64, f64)> {
        match self {
            LineKind::Double => Some((1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)),
            LineKind::ThinThick => Some((0.2, 0.3, 0.5)),
            LineKind::ThickThin => Some((0.5, 0.3, 0.2)),
            _ => None,
        }
    }
}

/// A line along a side of a cell: its width (points; 0: none), colour and style.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellLine {
    pub width: f64,
    pub color: Rgba,
    #[serde(default)]
    pub style: LineKind,
}

impl CellLine {
    /// No line.
    pub const NONE: CellLine = CellLine { width: 0.0, color: Rgba::BLACK, style: LineKind::Solid };
    pub fn shows(&self) -> bool {
        self.width > 0.0 && self.color.a > 0.0
    }
}

/// A cell's own type (each None: the table's).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellFont {
    #[serde(default)]
    pub family: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub size: Option<f64>,
    #[serde(default)]
    pub color: Option<Rgba>,
}

impl CellFont {
    pub fn is_plain(&self) -> bool {
        self.family.is_none() && self.style.is_none() && self.size.is_none() && self.color.is_none()
    }
}

/// A table's look kept as a style (Tabla ▸ Estilo ▸ «Agregar estilo», in the document): its
/// header, alternate rows, background, lines and text. The ready-made styles leave the table's
/// type, alignment and padding as they are (None).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableLook {
    #[serde(default)]
    pub name: String,
    pub header_fill: Rgba,
    pub header_color: Rgba,
    #[serde(default)]
    pub stripe: Option<Rgba>,
    pub fill: Rgba,
    pub border: Rgba,
    pub border_w: f64,
    #[serde(default)]
    pub line_style: LineKind,
    #[serde(default = "all_rules")]
    pub rules: [bool; 3],
    pub color: Rgba,
    /// Its type: family, style and size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<(String, String, f64)>,
    /// Where the text sits in the cells, across and down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<(Align, VAlign)>,
    /// The space round the text in the cells: left, top, right and bottom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pads: Option<[f64; 4]>,
}

impl TableLook {
    /// The look of a table, all of it, named `name`.
    pub fn of(t: &TableData, name: &str) -> TableLook {
        TableLook {
            name: name.to_string(),
            header_fill: t.header_fill,
            header_color: t.header_color,
            stripe: t.stripe,
            fill: t.fill,
            border: t.border,
            border_w: t.border_w,
            line_style: t.line_style,
            rules: t.rules,
            color: t.color,
            font: Some((t.family.clone(), t.style.clone(), t.size)),
            align: Some((t.align, t.valign)),
            pads: Some(t.table_pads()),
        }
    }
    /// Gives a table this look (its cells' own fills, lines and type stay).
    pub fn apply(&self, t: &mut TableData) {
        t.header_fill = self.header_fill;
        t.header_color = self.header_color;
        t.stripe = self.stripe;
        t.fill = self.fill;
        t.border = self.border;
        t.border_w = self.border_w;
        t.line_style = self.line_style;
        t.rules = self.rules;
        t.color = self.color;
        if let Some((family, style, size)) = &self.font {
            t.family = family.clone();
            t.style = style.clone();
            t.size = *size;
        }
        if let Some((a, v)) = self.align {
            t.align = a;
            t.valign = v;
        }
        if let Some(p) = self.pads {
            t.pads = Some(p);
            t.pad = p[0];
        }
    }
}

impl TableData {
    /// A cell's own look (its anchor's when it's merged).
    pub fn cell_look(&self, r: usize, c: usize) -> Option<&CellLook> {
        self.cell_looks.iter().find(|l| l.row == r && l.col == c)
    }
    /// Sets a cell's own fill and outline (both None: the table's again), leaving the rest of
    /// its look as it is.
    pub fn set_cell_look(&mut self, r: usize, c: usize, fill: Option<Rgba>, border: Option<(Rgba, f64)>) {
        let l = self.look_mut(r, c);
        l.fill = fill;
        l.border = border;
        self.tidy_looks();
    }
    /// A cell's look to change (made when it has none).
    pub fn look_mut(&mut self, r: usize, c: usize) -> &mut CellLook {
        match self.cell_looks.iter().position(|l| l.row == r && l.col == c) {
            Some(i) => &mut self.cell_looks[i],
            None => {
                self.cell_looks.push(CellLook { row: r, col: c, ..Default::default() });
                self.cell_looks.last_mut().expect("just pushed")
            }
        }
    }
    /// Drops the looks that set nothing.
    pub fn tidy_looks(&mut self) {
        self.cell_looks.retain(|l| !l.is_plain());
    }
    /// Where a cell's content sits: across and down (its own, else the table's).
    pub fn cell_align(&self, r: usize, c: usize) -> (Align, VAlign) {
        let (ar, ac) = self.anchor(r, c);
        let l = self.cell_look(ar, ac);
        (l.and_then(|l| l.halign).unwrap_or(self.align), l.and_then(|l| l.valign).unwrap_or(self.valign))
    }
    /// The table's space round the text in its cells: left, top, right and bottom.
    pub fn table_pads(&self) -> [f64; 4] {
        self.pads.unwrap_or([self.pad; 4]).map(|v| v.max(0.0))
    }
    /// The space round a cell's content: left, top, right and bottom.
    pub fn cell_pads(&self, r: usize, c: usize) -> [f64; 4] {
        let (ar, ac) = self.anchor(r, c);
        self.cell_look(ar, ac).and_then(|l| l.pad).map(|p| p.map(|v| v.max(0.0))).unwrap_or_else(|| self.table_pads())
    }
    /// A cell's box less its padding (merged cells as one).
    pub fn cell_inner(&self, r: usize, c: usize) -> Rect {
        let b = self.span_rect(r, c);
        let [l, t, rr, bb] = self.cell_pads(r, c);
        Rect::new(b.x0 + l, b.y0 + t, (b.x1 - rr).max(b.x0 + l), (b.y1 - bb).max(b.y0 + t))
    }
    /// A cell's type: family, style, size and colour (header rows bold and in the header's
    /// colour unless the cell says otherwise).
    pub fn cell_font(&self, r: usize, c: usize) -> (String, String, f64, Rgba) {
        let (ar, ac) = self.anchor(r, c);
        let own = self.cell_look(ar, ac).and_then(|l| l.font.as_ref());
        let head = self.is_header(ar);
        let family = own.and_then(|f| f.family.clone()).unwrap_or_else(|| self.family.clone());
        let style = own.and_then(|f| f.style.clone()).unwrap_or_else(|| if head { "Bold".to_string() } else { self.style.clone() });
        let size = own.and_then(|f| f.size).unwrap_or(self.size).max(1.0);
        let color = own.and_then(|f| f.color).unwrap_or(if head { self.header_color } else { self.color });
        (family, style, size, color)
    }
    /// The table's own line: 0 its outline, 1 between rows, 2 between columns.
    pub fn table_line(&self, which: usize) -> CellLine {
        if self.rules.get(which).copied().unwrap_or(true) {
            CellLine { width: self.border_w.max(0.0), color: self.border, style: self.line_style }
        } else {
            CellLine::NONE
        }
    }
    /// A cell's own line on one side (0 left, 1 top, 2 right, 3 bottom).
    fn own_side(&self, r: usize, c: usize, side: usize) -> Option<CellLine> {
        let (ar, ac) = self.anchor(r, c);
        let l = self.cell_look(ar, ac)?;
        l.sides[side].or_else(|| l.border.map(|(color, width)| CellLine { width, color, style: LineKind::Solid }))
    }
    /// The line along the edge at the top of row `k` (k = rows: the table's bottom) in column
    /// `c`; None when nothing shows there (inside a merged cell, or no line). The two cells'
    /// own lines go over the table's; of two, the wider shows.
    pub fn h_edge(&self, k: usize, c: usize) -> Option<CellLine> {
        if c >= self.cols || k > self.rows || (k > 0 && k < self.rows && self.anchor(k - 1, c) == self.anchor(k, c)) {
            return None;
        }
        let above = if k > 0 { self.own_side(k - 1, c, 3) } else { None };
        let below = if k < self.rows { self.own_side(k, c, 1) } else { None };
        let line = match (above, below) {
            (Some(a), Some(b)) => Some(if b.width > a.width { b } else { a }),
            (a, b) => a.or(b),
        }
        .unwrap_or_else(|| self.table_line(if k == 0 || k == self.rows { 0 } else { 1 }));
        line.shows().then_some(line)
    }
    /// The line along the edge at the left of column `k` (k = cols: the table's right side) in
    /// row `r`.
    pub fn v_edge(&self, k: usize, r: usize) -> Option<CellLine> {
        if r >= self.rows || k > self.cols || (k > 0 && k < self.cols && self.anchor(r, k - 1) == self.anchor(r, k)) {
            return None;
        }
        let left = if k > 0 { self.own_side(r, k - 1, 2) } else { None };
        let right = if k < self.cols { self.own_side(r, k, 0) } else { None };
        let line = match (left, right) {
            (Some(a), Some(b)) => Some(if b.width > a.width { b } else { a }),
            (a, b) => a.or(b),
        }
        .unwrap_or_else(|| self.table_line(if k == 0 || k == self.cols { 0 } else { 2 }));
        line.shows().then_some(line)
    }
    /// LibreOffice's «Disposición de líneas» on the cells from (r0, c0) to (r1, c1): which of
    /// their outline and inner lines get `line` (the others none); `keep_inner` leaves the inner
    /// ones as they are. The whole table changes its own lines instead.
    pub fn set_borders(&mut self, r0: usize, c0: usize, r1: usize, c1: usize, outer: bool, inner_h: bool, inner_v: bool, keep_inner: bool, line: CellLine) {
        let (r1, c1) = (r1.min(self.rows - 1), c1.min(self.cols - 1));
        let whole = r0 == 0 && c0 == 0 && r1 == self.rows - 1 && c1 == self.cols - 1;
        if whole {
            self.border = line.color;
            self.border_w = line.width;
            self.line_style = line.style;
            if keep_inner {
                self.rules[0] = outer;
            } else {
                self.rules = [outer, inner_h, inner_v];
            }
            for l in &mut self.cell_looks {
                l.border = None;
                if keep_inner {
                    if l.row == r0 {
                        l.sides[1] = None;
                    }
                    if l.row == r1 {
                        l.sides[3] = None;
                    }
                    if l.col == c0 {
                        l.sides[0] = None;
                    }
                    if l.col == c1 {
                        l.sides[2] = None;
                    }
                } else {
                    l.sides = [None; 4];
                }
            }
            self.tidy_looks();
            return;
        }
        let pick = |on: bool| if on { line } else { CellLine::NONE };
        for r in r0..=r1 {
            for c in c0..=c1 {
                if self.covered(r, c) {
                    continue;
                }
                let span = self.merge_of(r, c).unwrap_or([r, c, r, c]);
                let l = self.look_mut(r, c);
                l.border = None;
                let sides = [
                    if span[1] == c0 { Some(pick(outer)) } else if keep_inner { l.sides[0] } else { Some(pick(inner_v)) },
                    if span[0] == r0 { Some(pick(outer)) } else if keep_inner { l.sides[1] } else { Some(pick(inner_h)) },
                    if span[3] == c1 { Some(pick(outer)) } else if keep_inner { l.sides[2] } else { Some(pick(inner_v)) },
                    if span[2] == r1 { Some(pick(outer)) } else if keep_inner { l.sides[3] } else { Some(pick(inner_h)) },
                ];
                l.sides = sides;
            }
        }
        // The neighbours' sides on the range's outline follow it.
        for c in c0..=c1 {
            if r0 > 0 && !self.covered(r0 - 1, c) {
                let (ar, ac) = self.anchor(r0 - 1, c);
                let l = self.look_mut(ar, ac);
                l.sides[3] = None;
            }
            if r1 + 1 < self.rows {
                let (ar, ac) = self.anchor(r1 + 1, c);
                let l = self.look_mut(ar, ac);
                l.sides[1] = None;
            }
        }
        for r in r0..=r1 {
            if c0 > 0 {
                let (ar, ac) = self.anchor(r, c0 - 1);
                let l = self.look_mut(ar, ac);
                l.sides[2] = None;
            }
            if c1 + 1 < self.cols {
                let (ar, ac) = self.anchor(r, c1 + 1);
                let l = self.look_mut(ar, ac);
                l.sides[0] = None;
            }
        }
        self.tidy_looks();
    }
    /// LibreOffice's «Definido por el usuario»: one line of the cells from (r0, c0) to (r1, c1)
    /// on or off — 0 left, 1 top, 2 right, 3 bottom of the range, 4 between its rows, 5 between
    /// its columns.
    pub fn set_border_line(&mut self, r0: usize, c0: usize, r1: usize, c1: usize, which: usize, line: CellLine) {
        let (r1, c1) = (r1.min(self.rows - 1), c1.min(self.cols - 1));
        for r in r0..=r1 {
            for c in c0..=c1 {
                if self.covered(r, c) {
                    continue;
                }
                let span = self.merge_of(r, c).unwrap_or([r, c, r, c]);
                let l = self.look_mut(r, c);
                l.border = None;
                match which {
                    0 if span[1] == c0 => l.sides[0] = Some(line),
                    1 if span[0] == r0 => l.sides[1] = Some(line),
                    2 if span[3] == c1 => l.sides[2] = Some(line),
                    3 if span[2] == r1 => l.sides[3] = Some(line),
                    4 => {
                        if span[0] > r0 {
                            l.sides[1] = Some(line);
                        }
                        if span[2] < r1 {
                            l.sides[3] = Some(line);
                        }
                    }
                    5 => {
                        if span[1] > c0 {
                            l.sides[0] = Some(line);
                        }
                        if span[3] < c1 {
                            l.sides[2] = Some(line);
                        }
                    }
                    _ => {}
                }
            }
        }
        // The neighbour's side across the range's outline goes with it.
        let neighbours: Vec<(usize, usize, usize)> = match which {
            0 if c0 > 0 => (r0..=r1).map(|r| (r, c0 - 1, 2)).collect(),
            1 if r0 > 0 => (c0..=c1).map(|c| (r0 - 1, c, 3)).collect(),
            2 if c1 + 1 < self.cols => (r0..=r1).map(|r| (r, c1 + 1, 0)).collect(),
            3 if r1 + 1 < self.rows => (c0..=c1).map(|c| (r1 + 1, c, 1)).collect(),
            _ => vec![],
        };
        for (r, c, side) in neighbours {
            let (ar, ac) = self.anchor(r, c);
            self.look_mut(ar, ac).sides[side] = None;
        }
        self.tidy_looks();
    }
    /// Whether one line of a range shows (see `set_border_line`): Some(true) all of it,
    /// Some(false) none of it, None partly.
    pub fn border_line_shows(&self, r0: usize, c0: usize, r1: usize, c1: usize, which: usize) -> Option<bool> {
        let (r1, c1) = (r1.min(self.rows - 1), c1.min(self.cols - 1));
        let mut seen: Vec<bool> = vec![];
        match which {
            0 | 2 => {
                let k = if which == 0 { c0 } else { c1 + 1 };
                for r in r0..=r1 {
                    seen.push(self.v_edge(k, r).is_some());
                }
            }
            1 | 3 => {
                let k = if which == 1 { r0 } else { r1 + 1 };
                for c in c0..=c1 {
                    seen.push(self.h_edge(k, c).is_some());
                }
            }
            4 => {
                for k in r0 + 1..=r1 {
                    for c in c0..=c1 {
                        if self.anchor(k - 1, c) != self.anchor(k, c) {
                            seen.push(self.h_edge(k, c).is_some());
                        }
                    }
                }
            }
            _ => {
                for k in c0 + 1..=c1 {
                    for r in r0..=r1 {
                        if self.anchor(r, k - 1) != self.anchor(r, k) {
                            seen.push(self.v_edge(k, r).is_some());
                        }
                    }
                }
            }
        }
        if seen.is_empty() {
            return Some(false);
        }
        if seen.iter().all(|v| *v) {
            Some(true)
        } else if seen.iter().all(|v| !*v) {
            Some(false)
        } else {
            None
        }
    }
    /// The looks of row `from` copied to the new row `to` (an inserted row takes after its
    /// neighbour).
    fn copy_row_looks(&mut self, from: usize, to: usize) {
        let copies: Vec<CellLook> = self.cell_looks.iter().filter(|l| l.row == from).map(|l| CellLook { row: to, ..l.clone() }).collect();
        self.cell_looks.extend(copies);
    }
    fn copy_col_looks(&mut self, from: usize, to: usize) {
        let copies: Vec<CellLook> = self.cell_looks.iter().filter(|l| l.col == from).map(|l| CellLook { col: to, ..l.clone() }).collect();
        self.cell_looks.extend(copies);
    }
}

fn yes() -> bool {
    true
}

/// The kinds of PDF a document is saved as (Guardar como ▸ Tipo de PDF). All keep the editable
/// document inside, as PressCraft reads it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PdfKind {
    /// PDF/X-4 (ISO 15930-7): ready for print, with transparency, layers and colour profiles.
    #[default]
    X4,
    /// PDF/A-3b (ISO 19005-3): for keeping, with the editable document attached.
    A3b,
    /// PDF 1.7 (ISO 32000-1): for any use.
    Standard,
}

impl PdfKind {
    pub const ALL: [PdfKind; 3] = [PdfKind::X4, PdfKind::A3b, PdfKind::Standard];
    pub fn name(self) -> &'static str {
        match self {
            PdfKind::X4 => "PDF/X-4 (preimpresión)",
            PdfKind::A3b => "PDF/A-3b (archivo)",
            PdfKind::Standard => "PDF 1.7 (estándar)",
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            PdfKind::X4 => "Para imprenta: conserva transparencias, capas y perfiles de color, con las marcas de PDF/X",
            PdfKind::A3b => "Para archivar a largo plazo: PDF/A con el documento editable adjunto",
            PdfKind::Standard => "Para cualquier uso: el PDF de siempre",
        }
    }
}

fn middle() -> VAlign {
    VAlign::Center
}

fn all_rules() -> [bool; 3] {
    [true; 3]
}

/// A picture or a graphic held by a table cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellObject {
    pub row: usize,
    pub col: usize,
    pub content: CellContent,
    #[serde(default)]
    pub fit: CellFit,
    /// Its size over the fit (1: as fitted).
    #[serde(default = "one")]
    pub scale: f64,
    /// Turned (degrees) and slanted (degrees), flipped across and down.
    #[serde(default)]
    pub rotate: f64,
    #[serde(default)]
    pub skew: f64,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    /// Moved from the cell's middle (points).
    #[serde(default)]
    pub dx: f64,
    #[serde(default)]
    pub dy: f64,
    /// The mask: the share of its own box hidden at the left, top, right and bottom.
    #[serde(default)]
    pub crop: [f64; 4],
}

fn one() -> f64 {
    1.0
}

/// How a cell's content is fitted in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CellFit {
    /// Whole, inside the cell.
    #[default]
    Fit,
    /// Covering the cell (cut at its edges).
    Fill,
    /// At its own size.
    Original,
}

impl CellObject {
    pub fn new(row: usize, col: usize, content: CellContent) -> CellObject {
        CellObject { row, col, content, fit: CellFit::Fit, scale: 1.0, rotate: 0.0, skew: 0.0, flip_h: false, flip_v: false, dx: 0.0, dy: 0.0, crop: [0.0; 4] }
    }
    /// Where the content goes in the cell's inner box: the map from its own units (an image's
    /// pixels, a graphic's page units, whose box is `own`) to the table's, and the part of its
    /// own box that shows (its mask).
    pub fn placement(&self, own: Rect, inner: Rect, pixels: bool) -> (kurbo::Affine, Rect) {
        let (w, h) = (own.width().max(1e-9), own.height().max(1e-9));
        let k0 = match self.fit {
            CellFit::Fit => (inner.width() / w).min(inner.height() / h),
            CellFit::Fill => (inner.width() / w).max(inner.height() / h),
            CellFit::Original => {
                if pixels {
                    0.24
                } else {
                    1.0
                }
            }
        };
        let k = k0 * self.scale.clamp(0.01, 100.0);
        let c = inner.center() + kurbo::Vec2::new(self.dx, self.dy);
        let flip = kurbo::Affine::scale_non_uniform(if self.flip_h { -1.0 } else { 1.0 }, if self.flip_v { -1.0 } else { 1.0 });
        let skew = kurbo::Affine::new([1.0, 0.0, self.skew.clamp(-80.0, 80.0).to_radians().tan(), 1.0, 0.0, 0.0]);
        let m = kurbo::Affine::translate(c.to_vec2()) * kurbo::Affine::rotate(self.rotate.to_radians()) * skew * kurbo::Affine::scale(k) * flip * kurbo::Affine::translate(-own.center().to_vec2());
        let [l, t, r, b] = self.crop.map(|v| v.clamp(0.0, 0.49));
        (m, Rect::new(own.x0 + w * l, own.y0 + h * t, own.x1 - w * r, own.y1 - h * b))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CellContent {
    /// A picture, fitted into the cell whole.
    Image(crate::model::Raster),
    /// Objects (shapes, text, a chart...), fitted into the cell whole.
    Graphic(Box<crate::model::Node>),
}

impl TableData {
    pub fn new(w: f64, h: f64, rows: usize, cols: usize) -> TableData {
        let (rows, cols) = (rows.clamp(1, 1000), cols.clamp(1, 50));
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
            name: String::new(),
            heads: 1,
            repeat_header: true,
            keep_whole: true,
            valign: VAlign::Center,
            line_style: LineKind::Solid,
            rules: [true; 3],
            pads: None,
            merges: vec![],
            objects: vec![],
            cell_looks: vec![],
            view: None,
            part: None,
        }
    }
    /// Row `r`'s height (the table's own units).
    pub fn row_abs(&self, r: usize) -> f64 {
        self.row_h.get(r).copied().unwrap_or(0.0) * self.h
    }
    /// How tall it shows: all of it, or its rows up to its view.
    pub fn shown_h(&self) -> f64 {
        match self.view {
            Some(end) if end < self.rows => (0..end).map(|r| self.row_abs(r)).sum::<f64>().max(1.0),
            _ => self.h,
        }
    }
    /// What it shows: itself, or its rows up to its view.
    pub fn shown(&self) -> std::borrow::Cow<'_, TableData> {
        match self.view {
            Some(end) if end < self.rows => std::borrow::Cow::Owned(self.slice(0, 0, end)),
            _ => std::borrow::Cow::Borrowed(self),
        }
    }
    /// A table of its first `head` rows and its rows `start..end`, with their merges, looks and
    /// pictures.
    pub fn slice(&self, head: usize, start: usize, end: usize) -> TableData {
        let end = end.min(self.rows).max(start.min(self.rows));
        let head = head.min(start);
        let map: Vec<usize> = (0..head).chain(start..end).collect();
        let heights: Vec<f64> = map.iter().map(|r| self.row_abs(*r)).collect();
        let h = heights.iter().sum::<f64>().max(1e-6);
        let mut t = self.clone();
        t.view = None;
        t.part = None;
        t.rows = map.len().max(1);
        t.h = h;
        t.row_h = if heights.is_empty() { vec![1.0] } else { heights.iter().map(|x| x / h).collect() };
        let cols = self.cols;
        t.cells = map.iter().flat_map(|r| (0..cols).map(move |c| (*r, c))).map(|(r, c)| self.cells.get(r * cols + c).cloned().unwrap_or_default()).collect();
        if t.cells.is_empty() {
            t.cells = vec![String::new(); cols];
        }
        let new_of = |r: usize| map.iter().position(|m| *m == r);
        t.merges = self
            .merges
            .iter()
            .filter_map(|m| {
                let rows: Vec<usize> = (m[0]..=m[2]).filter_map(new_of).collect();
                let (a, b) = (*rows.first()?, *rows.last()?);
                Some([a, m[1], b, m[3]])
            })
            .filter(|m| m[0] != m[2] || m[1] != m[3])
            .collect();
        t.objects = self.objects.iter().filter_map(|o| new_of(o.row).map(|r| CellObject { row: r, ..o.clone() })).collect();
        t.cell_looks = self.cell_looks.iter().filter_map(|l| new_of(l.row).map(|r| CellLook { row: r, ..l.clone() })).collect();
        if head == 0 && start > 0 {
            t.header = false;
        } else if head > 0 {
            t.heads = head;
        }
        t
    }
    /// Its content, as a number (a part's, to tell whether it was edited).
    pub fn content_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut c = self.clone();
        c.part = None;
        c.view = None;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(&c).unwrap_or_default().hash(&mut h);
        h.finish()
    }
    /// What a part of it holds (edited in another frame), back in its rows.
    pub fn take_back(&mut self, part: &TableData, start: usize, head: usize) {
        let head = head.min(start);
        let body = part.rows.saturating_sub(head);
        let map: Vec<usize> = (0..head).chain(start..(start + body).min(self.rows)).collect();
        for (k, r) in map.iter().enumerate() {
            for c in 0..self.cols.min(part.cols) {
                if let (Some(v), Some(dst)) = (part.cells.get(k * part.cols + c), self.cells.get_mut(r * self.cols + c)) {
                    dst.clone_from(v);
                }
            }
        }
        self.cell_looks.retain(|l| !map.contains(&l.row));
        self.cell_looks.extend(part.cell_looks.iter().filter_map(|l| map.get(l.row).map(|r| CellLook { row: *r, ..l.clone() })));
        self.objects.retain(|o| !map.contains(&o.row));
        self.objects.extend(part.objects.iter().filter_map(|o| map.get(o.row).map(|r| CellObject { row: *r, ..o.clone() })));
        if part.cols == self.cols {
            self.col_w.clone_from(&part.col_w);
        }
    }
    /// How many rows are headers.
    pub fn header_count(&self) -> usize {
        if self.header {
            self.heads.max(1).min(self.rows)
        } else {
            0
        }
    }
    pub fn is_header(&self, r: usize) -> bool {
        r < self.header_count()
    }
    /// The merged cells a cell belongs to.
    pub fn merge_of(&self, r: usize, c: usize) -> Option<[usize; 4]> {
        self.merges.iter().copied().find(|m| r >= m[0] && r <= m[2] && c >= m[1] && c <= m[3])
    }
    /// Inside merged cells and not their first (its text and lines are the first's).
    pub fn covered(&self, r: usize, c: usize) -> bool {
        self.merge_of(r, c).is_some_and(|m| (m[0], m[1]) != (r, c))
    }
    /// The first cell of the merged cells it's in (or itself).
    pub fn anchor(&self, r: usize, c: usize) -> (usize, usize) {
        self.merge_of(r, c).map(|m| (m[0], m[1])).unwrap_or((r, c))
    }
    /// A cell's box, all its merged cells together.
    pub fn span_rect(&self, r: usize, c: usize) -> Rect {
        match self.merge_of(r, c) {
            Some(m) => Rect::new(self.col_x(m[1]), self.row_y(m[0]), self.col_x(m[3] + 1), self.row_y(m[2] + 1)),
            None => self.cell_rect(r, c),
        }
    }
    /// Merges the cells from (r0, c0) to (r1, c1): one cell with their texts together in the
    /// first (merged cells they touch join in).
    pub fn merge(&mut self, r0: usize, c0: usize, r1: usize, c1: usize) {
        let (mut a, mut b, mut c, mut d) = (r0.min(r1), c0.min(c1), r0.max(r1).min(self.rows - 1), c0.max(c1).min(self.cols - 1));
        // Grow to take in whole merges it overlaps.
        loop {
            let mut grown = false;
            for m in &self.merges {
                let overlaps = m[0] <= c && m[2] >= a && m[1] <= d && m[3] >= b;
                if overlaps && (m[0] < a || m[1] < b || m[2] > c || m[3] > d) {
                    a = a.min(m[0]);
                    b = b.min(m[1]);
                    c = c.max(m[2]);
                    d = d.max(m[3]);
                    grown = true;
                }
            }
            if !grown {
                break;
            }
        }
        if a == c && b == d {
            return;
        }
        self.merges.retain(|m| !(m[0] >= a && m[2] <= c && m[1] >= b && m[3] <= d));
        let mut texts = vec![];
        for r in a..=c {
            for k in b..=d {
                let t = self.cell(r, k).trim().to_string();
                if !t.is_empty() {
                    texts.push(t);
                }
                if (r, k) != (a, b) {
                    self.set_cell(r, k, "");
                }
            }
        }
        self.set_cell(a, b, &texts.join(" "));
        self.objects.retain(|o| !(o.row >= a && o.row <= c && o.col >= b && o.col <= d) || (o.row, o.col) == (a, b));
        self.merges.push([a, b, c, d]);
    }
    /// Splits the merged cells a cell is in back into cells; false when it wasn't merged.
    pub fn unmerge(&mut self, r: usize, c: usize) -> bool {
        let n = self.merges.len();
        self.merges.retain(|m| !(r >= m[0] && r <= m[2] && c >= m[1] && c <= m[3]));
        self.merges.len() != n
    }
    pub fn object_at(&self, r: usize, c: usize) -> Option<&CellObject> {
        self.objects.iter().find(|o| o.row == r && o.col == c)
    }
    /// Gives a cell a picture or a graphic (None takes it away).
    pub fn set_object(&mut self, r: usize, c: usize, content: Option<CellContent>) {
        self.objects.retain(|o| !(o.row == r && o.col == c));
        if let Some(content) = content {
            self.objects.push(CellObject::new(r, c, content));
        }
    }
    /// What a cell shows: its text, or what its formula computes.
    /// Its cells as text with tabs between columns and a line per row (as spreadsheets take it).
    pub fn to_tsv(&self) -> String {
        (0..self.rows).map(|r| (0..self.cols).map(|c| self.display(r, c).replace(['\t', '\n'], " ")).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
    }

    /// A table from an HTML one (a spreadsheet's or a web page's): its rows and cells as text,
    /// its first row a header when it's made of header cells.
    pub fn from_html(html: &str) -> Option<TableData> {
        let low = html.to_lowercase();
        let start = low.find("<table")?;
        let end = low[start..].find("</table>").map(|e| start + e).unwrap_or(low.len());
        let (body, lbody) = (&html[start..end], &low[start..end]);
        let text_of = |s: &str| -> String {
            let mut out = String::new();
            let mut tag = false;
            for ch in s.chars() {
                match ch {
                    '<' => tag = true,
                    '>' => tag = false,
                    _ if !tag => out.push(ch),
                    _ => {}
                }
            }
            let out = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
            out.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let mut rows: Vec<Vec<String>> = vec![];
        let mut head_row = false;
        let mut at = 0;
        while let Some(tr) = lbody[at..].find("<tr") {
            let r0 = at + tr;
            let r1 = lbody[r0 + 3..].find("</tr").map(|e| r0 + 3 + e).unwrap_or(lbody.len());
            let (row, lrow) = (&body[r0..r1], &lbody[r0..r1]);
            let mut cells = vec![];
            let mut c = 0;
            loop {
                let td = lrow[c..].find("<td");
                let th = lrow[c..].find("<th");
                let Some(k) = (match (td, th) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                }) else { break };
                let c0 = c + k;
                if rows.is_empty() && lrow[c0..].starts_with("<th") {
                    head_row = true;
                }
                let open_end = lrow[c0..].find('>').map(|e| c0 + e + 1).unwrap_or(lrow.len());
                let close = ["</td", "</th"].iter().filter_map(|t| lrow[open_end..].find(t)).min().map(|e| open_end + e).unwrap_or(lrow.len());
                cells.push(text_of(&row[open_end..close]));
                c = close.min(lrow.len());
                if c >= lrow.len() {
                    break;
                }
            }
            if !cells.is_empty() {
                rows.push(cells);
            }
            at = r1.max(r0 + 3);
            if at >= lbody.len() {
                break;
            }
        }
        let cols = rows.iter().map(|r| r.len()).max()?;
        if rows.is_empty() || cols == 0 {
            return None;
        }
        let mut t = TableData::new(cols as f64 * 96.0, rows.len() as f64 * 22.0, rows.len(), cols);
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                t.set_cell(r, c, v);
            }
        }
        t.header = head_row;
        Some(t)
    }

    pub fn display(&self, r: usize, c: usize) -> String {
        crate::formulas::display(self, r, c)
    }
    /// Row heights and column widths in points.
    pub fn row_heights(&self) -> Vec<f64> {
        self.row_h.iter().map(|f| f * self.h).collect()
    }
    pub fn col_widths(&self) -> Vec<f64> {
        self.col_w.iter().map(|f| f * self.w).collect()
    }
    /// New row heights (points): the table grows or shrinks to them.
    pub fn set_row_heights(&mut self, hs: &[f64]) {
        let hs: Vec<f64> = hs.iter().map(|v| v.max(2.0)).collect();
        let total: f64 = hs.iter().sum::<f64>().max(1e-6);
        self.h = total;
        self.row_h = hs.iter().map(|v| v / total).collect();
    }
    pub fn set_col_widths(&mut self, ws: &[f64]) {
        let ws: Vec<f64> = ws.iter().map(|v| v.max(2.0)).collect();
        let total: f64 = ws.iter().sum::<f64>().max(1e-6);
        self.w = total;
        self.col_w = ws.iter().map(|v| v / total).collect();
    }
    /// Rows (or columns) all the same height (width), the table as tall (wide) as it was.
    pub fn distribute_rows(&mut self, from: usize, to: usize) {
        let mut hs = self.row_heights();
        let (a, b) = (from.min(to), from.max(to).min(self.rows - 1));
        let share = hs[a..=b].iter().sum::<f64>() / (b - a + 1) as f64;
        for h in &mut hs[a..=b] {
            *h = share;
        }
        self.set_row_heights(&hs);
    }
    pub fn distribute_cols(&mut self, from: usize, to: usize) {
        let mut ws = self.col_widths();
        let (a, b) = (from.min(to), from.max(to).min(self.cols - 1));
        let share = ws[a..=b].iter().sum::<f64>() / (b - a + 1) as f64;
        for w in &mut ws[a..=b] {
            *w = share;
        }
        self.set_col_widths(&ws);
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
    pub fn insert_row(&mut self, at: usize) {
        let at = at.min(self.rows);
        for m in &mut self.merges {
            if m[0] >= at {
                m[0] += 1;
                m[2] += 1;
            } else if m[2] >= at {
                m[2] += 1;
            }
        }
        for o in &mut self.objects {
            if o.row >= at {
                o.row += 1;
            }
        }
        for l in &mut self.cell_looks {
            if l.row >= at {
                l.row += 1;
            }
        }
        // Its cells look like the row it goes in front of (or, at the end, the last one).
        if at < self.rows {
            self.copy_row_looks(at + 1, at);
        } else if at > 0 {
            self.copy_row_looks(at - 1, at);
        }
        // The new row as tall as the one it goes in front of (or the last); the table grows.
        let mut hs = self.row_heights();
        let h = hs.get(at).or(hs.last()).copied().unwrap_or(20.0);
        for _ in 0..self.cols {
            self.cells.insert(at * self.cols, String::new());
        }
        self.rows += 1;
        hs.insert(at, h);
        self.set_row_heights(&hs);
        self.shift_formulas(true, at, 1);
    }
    /// Every formula's references after rows or columns were inserted or deleted.
    fn shift_formulas(&mut self, rows: bool, at: usize, delta: i32) {
        for cell in &mut self.cells {
            if cell.starts_with('=') {
                *cell = crate::formulas::shift_refs(cell, rows, at, delta);
            }
        }
    }
    pub fn delete_row(&mut self, at: usize) {
        if self.rows <= 1 || at >= self.rows {
            return;
        }
        for m in &mut self.merges {
            if m[0] > at {
                m[0] -= 1;
                m[2] -= 1;
            } else if m[2] >= at && m[2] > m[0] {
                m[2] -= 1;
            } else if m[0] == at && m[2] == at {
                m[0] = usize::MAX;
            }
        }
        self.merges.retain(|m| m[0] != usize::MAX && !(m[0] == m[2] && m[1] == m[3]));
        self.objects.retain(|o| o.row != at);
        for o in &mut self.objects {
            if o.row > at {
                o.row -= 1;
            }
        }
        self.cell_looks.retain(|l| l.row != at);
        for l in &mut self.cell_looks {
            if l.row > at {
                l.row -= 1;
            }
        }
        let mut hs = self.row_heights();
        hs.remove(at);
        self.cells.drain(at * self.cols..(at + 1) * self.cols);
        self.rows -= 1;
        self.set_row_heights(&hs);
        self.shift_formulas(true, at, -1);
    }
    pub fn insert_col(&mut self, at: usize) {
        let at = at.min(self.cols);
        for m in &mut self.merges {
            if m[1] >= at {
                m[1] += 1;
                m[3] += 1;
            } else if m[3] >= at {
                m[3] += 1;
            }
        }
        for o in &mut self.objects {
            if o.col >= at {
                o.col += 1;
            }
        }
        for l in &mut self.cell_looks {
            if l.col >= at {
                l.col += 1;
            }
        }
        if at < self.cols {
            self.copy_col_looks(at + 1, at);
        } else if at > 0 {
            self.copy_col_looks(at - 1, at);
        }
        // The new column as wide as the one it goes in front of (or the last); the table grows.
        let mut ws = self.col_widths();
        let w = ws.get(at).or(ws.last()).copied().unwrap_or(60.0);
        for r in (0..self.rows).rev() {
            self.cells.insert(r * self.cols + at, String::new());
        }
        self.cols += 1;
        ws.insert(at, w);
        self.set_col_widths(&ws);
        self.shift_formulas(false, at, 1);
    }
    pub fn delete_col(&mut self, at: usize) {
        if self.cols <= 1 || at >= self.cols {
            return;
        }
        for m in &mut self.merges {
            if m[1] > at {
                m[1] -= 1;
                m[3] -= 1;
            } else if m[3] >= at && m[3] > m[1] {
                m[3] -= 1;
            } else if m[1] == at && m[3] == at {
                m[1] = usize::MAX;
            }
        }
        self.merges.retain(|m| m[1] != usize::MAX && !(m[0] == m[2] && m[1] == m[3]));
        self.objects.retain(|o| o.col != at);
        for o in &mut self.objects {
            if o.col > at {
                o.col -= 1;
            }
        }
        self.cell_looks.retain(|l| l.col != at);
        for l in &mut self.cell_looks {
            if l.col > at {
                l.col -= 1;
            }
        }
        let mut ws = self.col_widths();
        ws.remove(at);
        for r in (0..self.rows).rev() {
            self.cells.remove(r * self.cols + at);
        }
        self.cols -= 1;
        self.set_col_widths(&ws);
        self.shift_formulas(false, at, -1);
    }
    /// Whether a row (column) holds nothing: no text in its cells, no picture or graphic.
    pub fn row_empty(&self, r: usize) -> bool {
        (0..self.cols).all(|c| self.cell(r, c).trim().is_empty()) && !self.objects.iter().any(|o| o.row == r)
    }
    pub fn col_empty(&self, c: usize) -> bool {
        (0..self.rows).all(|r| self.cell(r, c).trim().is_empty()) && !self.objects.iter().any(|o| o.col == c)
    }
    /// Whether its body rows (below the header rows) can be sorted: two or more, none of them
    /// merged with another row.
    pub fn can_sort(&self) -> bool {
        let head = self.header_count();
        self.rows >= head + 2 && !self.merges.iter().any(|m| m[2] > m[0] && m[2] >= head)
    }
    /// Sorts the body rows by what column `col` shows (Numbers' «Ordenar»): numbers by value
    /// before text in alphabetical order, empty cells last; `ascending` false turns it round.
    /// Each row takes its cells, height, looks, pictures and merges along, and every formula's
    /// references to a single cell follow that cell's row. False when it can't be sorted.
    pub fn sort_rows(&mut self, col: usize, ascending: bool) -> bool {
        if col >= self.cols || !self.can_sort() {
            return false;
        }
        let head = self.header_count();
        enum Key {
            Num(f64),
            Text(String),
        }
        let fold = |s: &str| -> String {
            s.trim()
                .to_lowercase()
                .chars()
                .map(|ch| match ch {
                    'á' | 'à' | 'ä' | 'â' | 'ã' => "a".to_string(),
                    'é' | 'è' | 'ë' | 'ê' => "e".to_string(),
                    'í' | 'ì' | 'ï' | 'î' => "i".to_string(),
                    'ó' | 'ò' | 'ö' | 'ô' | 'õ' => "o".to_string(),
                    'ú' | 'ù' | 'ü' | 'û' => "u".to_string(),
                    'ñ' => "n~".to_string(),
                    'ç' => "c".to_string(),
                    c => c.to_string(),
                })
                .collect()
        };
        let keys: Vec<Option<Key>> = (head..self.rows)
            .map(|r| {
                let v = self.display(r, col);
                if v.trim().is_empty() {
                    None
                } else if let Some(n) = crate::chart::parse_number(&v) {
                    Some(Key::Num(n))
                } else {
                    Some(Key::Text(fold(&v)))
                }
            })
            .collect();
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|a, b| match (&keys[*a], &keys[*b]) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, _) => std::cmp::Ordering::Greater,
            (_, None) => std::cmp::Ordering::Less,
            (Some(x), Some(y)) => {
                let o = match (x, y) {
                    (Key::Num(p), Key::Num(q)) => p.total_cmp(q),
                    (Key::Num(_), Key::Text(_)) => std::cmp::Ordering::Less,
                    (Key::Text(_), Key::Num(_)) => std::cmp::Ordering::Greater,
                    (Key::Text(p), Key::Text(q)) => p.cmp(q),
                };
                if ascending {
                    o
                } else {
                    o.reverse()
                }
            }
        });
        // Where each old row goes.
        let mut new_of: Vec<usize> = (0..self.rows).collect();
        for (k, old) in order.iter().enumerate() {
            new_of[head + old] = head + k;
        }
        let cols = self.cols;
        let old_cells = self.cells.clone();
        let hs = self.row_heights();
        let mut nh = hs.clone();
        for (old, new) in new_of.iter().enumerate() {
            for c in 0..cols {
                if let Some(v) = old_cells.get(old * cols + c) {
                    self.cells[new * cols + c].clone_from(v);
                }
            }
            nh[*new] = hs[old];
        }
        self.set_row_heights(&nh);
        for l in &mut self.cell_looks {
            if l.row < new_of.len() {
                l.row = new_of[l.row];
            }
        }
        for o in &mut self.objects {
            if o.row < new_of.len() {
                o.row = new_of[o.row];
            }
        }
        for m in &mut self.merges {
            if m[0] >= head && m[0] < new_of.len() {
                m[0] = new_of[m[0]];
                m[2] = m[0];
            }
        }
        let map = |r: usize| new_of.get(r).copied();
        for cell in &mut self.cells {
            if cell.starts_with('=') {
                *cell = crate::formulas::remap_rows(cell, &map);
            }
        }
        true
    }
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

#[cfg(test)]
mod mesh_tests {
    use super::*;

    #[test]
    fn mesh_nodes_add_move_and_go() {
        let (a, b) = (Rgba::hex(0xff0000), Rgba::hex(0x0000ff));
        let mut m = Mesh::new(2, 2, a, b);
        assert!(!m.warped());
        // A double click adds a column and a row through the point.
        let (c, r) = m.insert_at(0.3, 0.6).unwrap();
        assert_eq!((m.cols, m.rows, c, r), (3, 3, 1, 1));
        assert!((m.pos(1, 1)[0] - 0.3).abs() < 1e-9 && (m.pos(1, 1)[1] - 0.6).abs() < 1e-9);
        assert_eq!(m.node(0, 0), a);
        assert_eq!(m.node(2, 2), b);
        // Dragged nodes: the inner one moves, the corners stay.
        m.set_pos(1, 1, [0.5, 0.5]);
        assert!(m.warped());
        m.set_pos(0, 0, [0.4, 0.4]);
        assert_eq!(m.pos(0, 0), [0.0, 0.0]);
        // The colour at a node is the node's, drawn or sampled.
        let n = m.node(1, 1);
        let s = m.color_at(0.5, 0.5);
        assert!((s.r - n.r).abs() < 1e-3 && (s.b - n.b).abs() < 1e-3);
        let px = m.raster(40, 40);
        assert_eq!(px.len(), 1600);
        let mid = px[20 * 40 + 20];
        assert!((mid.r - n.r).abs() < 0.05 && (mid.b - n.b).abs() < 0.05);
        // Supr: the node's row and column go; the edges stay.
        assert!(m.remove_lines(1, 1));
        assert_eq!((m.cols, m.rows), (2, 2));
        assert!(!m.remove_lines(0, 0));
        // Handles: straight ones are a third of the way; a dragged one curves the line.
        let mut m = Mesh::new(2, 2, a, b);
        let h = m.handle(0, 0, 1);
        assert!((h[0] - 1.0 / 3.0).abs() < 1e-9 && h[1].abs() < 1e-9);
        m.set_handle(0, 0, 1, [0.33, 0.3]);
        assert!(m.curved() && m.warped());
        let mid = m.patch(0, 0, 0.5, 0.0);
        assert!(mid[1] > 0.05, "the top edge bends down: {mid:?}");
        // A row added keeps the curve: the new node sits on it.
        let (c, r) = m.insert_at(0.5, 0.5).unwrap();
        assert_eq!((m.cols, m.rows), (3, 3));
        assert!(m.curved());
        let top_mid = m.pos(c, 0);
        assert!((top_mid[1] - mid[1]).abs() < 0.02, "{top_mid:?} {mid:?}");
        let _ = r;
        assert_eq!(m.raster(16, 16).len(), 256);
    }
}
