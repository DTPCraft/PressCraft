//! Reading a picture of a formula or of a graph on this computer, without any outside service
//! (Math mode, «Leer una imagen»).
//!
//! Formulas: the picture's ink is found (the paper's brightness evened out, light signs on a
//! dark ground turned round, a slight tilt straightened) and split into connected pieces; pieces
//! that make one sign are joined (the dot of an i, the bars of =, the parts of ≤, ÷ or :), and
//! each sign is compared with signs drawn here from the fonts this computer has (digits, Latin
//! letters upright and italic, Greek, operators, big operators and delimiters, also the way the
//! Math mode draws them): a normalized picture of its shape, the directions of its edges, its
//! proportions and its holes; the nearest wins. The formula's structure comes from where the
//! signs are: fraction bars with what is above and below them, roots with what is under their
//! roof and their index, big operators with their limits, delimiters that grow (matrices inside
//! them), superscripts and subscripts from the line each sign sits on, accents, and function
//! names as words. It is written out in the LaTeX the Math mode's formulas keep.
//!
//! Graphs (plotread.rs): the axes, their ticks and numbers (read the same way) give the scale;
//! each curve is sampled and fitted with the usual functions.

use crate::text::{FaceInfo, FontData, FontDb};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// What was read in a picture.
#[derive(Clone, Debug)]
pub enum Reading {
    /// A formula: its LaTeX, the size of its letters in the picture (pixels per em), how many
    /// signs it has and how many of them were read with doubts.
    Formula { latex: String, em: f64, signs: usize, unsure: usize },
    /// A graph: its functions (as the Gráfica tab writes them, with their colour), its view,
    /// whether it has a grid, the size of its box in the picture (pixels) and what to tell.
    Graph { functions: Vec<(String, [u8; 4])>, x: [f64; 2], y: [f64; 2], grid: bool, size: (f64, f64), note: Option<String> },
    /// Nothing readable, and why.
    Nothing(String),
}

/// Reads a picture: a graph when it has axes, else a formula. `faces` are this computer's
/// fonts and `family` the formulas' family (the signs compared with are drawn from them).
pub fn read(pm: &tiny_skia::Pixmap, faces: &[FaceInfo], family: &str) -> Reading {
    if pm.width() < 4 || pm.height() < 4 {
        return Reading::Nothing("La imagen es demasiado pequeña para leerla.".into());
    }
    let tm = templates(faces, family);
    match crate::plotread::read_graph(pm, &tm) {
        Some((g, true)) => g,
        // No numbers by its axes: perhaps a formula whose strokes looked like axes; the
        // formula wins when its signs were read without doubts.
        Some((g, false)) => match read_formula(pm, &tm) {
            f @ Reading::Formula { signs, unsure, .. } if signs >= 2 && unsure * 5 <= signs => f,
            _ => g,
        },
        None => read_formula(pm, &tm),
    }
}

// ---------------------------------------------------------------------------------------------
// Pictures as numbers

/// A grey picture: one value per pixel (ink 0 … 1, or a brightness).
#[derive(Clone, Debug)]
pub(crate) struct Gray {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

impl Gray {
    pub fn new(w: usize, h: usize) -> Gray {
        Gray { w, h, v: vec![0.0; w * h] }
    }
    #[inline]
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.v[y * self.w + x]
    }
}

/// The picture's colours over white paper (a transparent picture is read as on paper), and
/// their brightness.
pub(crate) fn colours(pm: &tiny_skia::Pixmap) -> (Vec<[f32; 3]>, Gray) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let mut rgb = Vec::with_capacity(w * h);
    let mut lum = Gray::new(w, h);
    for (i, p) in pm.pixels().iter().enumerate() {
        let a = p.alpha() as f32;
        let f = |c: u8| ((c as f32 + 255.0 - a) / 255.0).clamp(0.0, 1.0);
        let c = [f(p.red()), f(p.green()), f(p.blue())];
        lum.v[i] = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        rgb.push(c);
    }
    (rgb, lum)
}

/// The largest value in a window `k` wide sliding along a line (a monotonic queue).
fn running_max(src: &[f32], k: usize, out: &mut [f32]) {
    let n = src.len();
    let r = k / 2;
    let mut q: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut next = 0;
    for i in 0..n {
        let hi = (i + r).min(n - 1);
        while next <= hi {
            while q.back().is_some_and(|&j| src[j] <= src[next]) {
                q.pop_back();
            }
            q.push_back(next);
            next += 1;
        }
        let lo = i.saturating_sub(r);
        while q.front().is_some_and(|&j| j < lo) {
            q.pop_front();
        }
        out[i] = q.front().map(|&j| src[j]).unwrap_or(src[i]);
    }
}

fn max_filter(g: &Gray, k: usize) -> Gray {
    let mut tmp = Gray::new(g.w, g.h);
    for y in 0..g.h {
        running_max(&g.v[y * g.w..(y + 1) * g.w], k, &mut tmp.v[y * g.w..(y + 1) * g.w]);
    }
    let mut out = Gray::new(g.w, g.h);
    let (mut col, mut res) = (vec![0.0; g.h], vec![0.0; g.h]);
    for x in 0..g.w {
        for y in 0..g.h {
            col[y] = tmp.v[y * g.w + x];
        }
        running_max(&col, k, &mut res);
        for y in 0..g.h {
            out.v[y * g.w + x] = res[y];
        }
    }
    out
}

/// A box blur `k` wide (running sums, edges clamped).
fn box_blur(g: &Gray, k: usize) -> Gray {
    let r = (k / 2) as isize;
    let pass = |src: &[f32], out: &mut [f32]| {
        let n = src.len() as isize;
        let at = |i: isize| src[i.clamp(0, n - 1) as usize];
        let mut s: f32 = (-r..=r).map(at).sum();
        for i in 0..n {
            out[i as usize] = s / (2 * r + 1) as f32;
            s += at(i + r + 1) - at(i - r);
        }
    };
    let mut tmp = Gray::new(g.w, g.h);
    for y in 0..g.h {
        pass(&g.v[y * g.w..(y + 1) * g.w], &mut tmp.v[y * g.w..(y + 1) * g.w]);
    }
    let mut out = Gray::new(g.w, g.h);
    let (mut col, mut res) = (vec![0.0; g.h], vec![0.0; g.h]);
    for x in 0..g.w {
        for y in 0..g.h {
            col[y] = tmp.v[y * g.w + x];
        }
        pass(&col, &mut res);
        for y in 0..g.h {
            out.v[y * g.w + x] = res[y];
        }
    }
    out
}

/// Whether the picture is light signs on a dark ground (most of it is dark).
pub(crate) fn dark_ground(lum: &Gray) -> bool {
    let step = (lum.v.len() / 20000).max(1);
    let mut s: Vec<f32> = lum.v.iter().step_by(step).copied().collect();
    s.sort_by(f32::total_cmp);
    s.get(s.len() / 2).is_some_and(|m| *m < 0.45)
}

/// How much ink each pixel holds (0 … 1): the paper's own brightness, measured around each
/// pixel, is taken away (shadows, a tinted page), and light signs on a dark ground are turned
/// round first. Ink as dark as the darkest of the picture counts as full.
pub(crate) fn ink_of(lum: &Gray) -> Gray {
    let (w, h) = (lum.w, lum.h);
    let l = if dark_ground(lum) { Gray { w, h, v: lum.v.iter().map(|v| 1.0 - v).collect() } } else { lum.clone() };
    let k = (w.min(h) / 6).clamp(15, 121) | 1;
    let bg = box_blur(&max_filter(&l, k), k);
    let ratio: Vec<f32> = l.v.iter().zip(&bg.v).map(|(v, b)| (v / b.max(0.05)).min(1.0)).collect();
    let mut dark: Vec<f32> = ratio.iter().copied().filter(|r| *r < 0.8).collect();
    if dark.is_empty() {
        return Gray::new(w, h);
    }
    dark.sort_by(f32::total_cmp);
    let level = dark[dark.len() / 50];
    let span = (1.0 - level).max(0.15);
    Gray { w, h, v: ratio.iter().map(|r| ((1.0 - r) / span).clamp(0.0, 1.0)).collect() }
}

/// Ink above this counts as part of a sign.
pub(crate) const INK: f32 = 0.35;

// ---------------------------------------------------------------------------------------------
// Straightening

/// The tilt (degrees) that lines the ink up best with the rows: the one whose rows' ink is
/// most uneven (signs on lines, paper between them).
fn skew(mask: &[bool], w: usize, h: usize) -> f32 {
    let mut pts: Vec<(f32, f32)> = vec![];
    let total = mask.iter().filter(|m| **m).count();
    let step = (total / 40000).max(1);
    let mut k = 0usize;
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                if k % step == 0 {
                    pts.push((x as f32, y as f32));
                }
                k += 1;
            }
        }
    }
    if pts.len() < 50 {
        return 0.0;
    }
    let n = (w + h) * 2 + 4;
    let score = |deg: f32| -> f64 {
        let (s, c) = deg.to_radians().sin_cos();
        let mut hist = vec![0u32; n];
        for &(x, y) in &pts {
            let r = (y * c - x * s + w as f32 + 1.0).round();
            if r >= 0.0 && (r as usize) < n {
                hist[r as usize] += 1;
            }
        }
        hist.iter().map(|&v| (v as f64) * (v as f64)).sum()
    };
    let base = score(0.0);
    let mut best = (0.0f32, base);
    let mut a = -6.0f32;
    while a <= 6.0 {
        let s = score(a);
        if s > best.1 {
            best = (a, s);
        }
        a += 0.25;
    }
    let mut a = best.0 - 0.25;
    while a <= best.0 + 0.25 {
        let s = score(a);
        if s > best.1 {
            best = (a, s);
        }
        a += 0.05;
    }
    if best.0.abs() < 0.3 || best.1 < base * 1.03 {
        0.0
    } else {
        best.0
    }
}

/// The picture turned by `deg` degrees about its middle (bilinear, on a canvas that holds it).
fn rotate(g: &Gray, deg: f32) -> Gray {
    let (s, c) = deg.to_radians().sin_cos();
    let (w, h) = (g.w as f32, g.h as f32);
    let nw = (w * c.abs() + h * s.abs()).ceil() as usize + 2;
    let nh = (w * s.abs() + h * c.abs()).ceil() as usize + 2;
    let mut out = Gray::new(nw, nh);
    let (cx, cy, ncx, ncy) = (w / 2.0, h / 2.0, nw as f32 / 2.0, nh as f32 / 2.0);
    let px = |xx: f32, yy: f32| -> f32 {
        if xx < 0.0 || yy < 0.0 || xx >= w || yy >= h {
            0.0
        } else {
            g.at(xx as usize, yy as usize)
        }
    };
    for y in 0..nh {
        for x in 0..nw {
            let (dx, dy) = (x as f32 + 0.5 - ncx, y as f32 + 0.5 - ncy);
            let sx = dx * c - dy * s + cx - 0.5;
            let sy = dx * s + dy * c + cy - 0.5;
            if sx < -1.0 || sy < -1.0 || sx > w || sy > h {
                continue;
            }
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            out.v[y * nw + x] = px(x0, y0) * (1.0 - fx) * (1.0 - fy) + px(x0 + 1.0, y0) * fx * (1.0 - fy) + px(x0, y0 + 1.0) * (1.0 - fx) * fy + px(x0 + 1.0, y0 + 1.0) * fx * fy;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Connected pieces

/// A box in pixels: x0, y0 inclusive, x1, y1 exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Bx {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Bx {
    pub fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn h(&self) -> f32 {
        self.y1 - self.y0
    }
    pub fn cx(&self) -> f32 {
        (self.x0 + self.x1) / 2.0
    }
    pub fn cy(&self) -> f32 {
        (self.y0 + self.y1) / 2.0
    }
    pub fn union(&self, o: &Bx) -> Bx {
        Bx { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    /// How much two boxes share across (pixels; negative: the gap between them).
    pub fn x_overlap(&self, o: &Bx) -> f32 {
        self.x1.min(o.x1) - self.x0.max(o.x0)
    }
    pub fn y_overlap(&self, o: &Bx) -> f32 {
        self.y1.min(o.y1) - self.y0.max(o.y0)
    }
}

/// A connected piece of ink: its box and its pixels (indices into the picture).
#[derive(Clone, Debug)]
pub(crate) struct Comp {
    pub bx: Bx,
    pub px: Vec<u32>,
}

/// The connected pieces (8 neighbours) of a mask, and each pixel's piece (number + 1; 0 none).
pub(crate) fn components(mask: &[bool], w: usize, h: usize) -> (Vec<Comp>, Vec<u32>) {
    let mut label = vec![0u32; w * h];
    let mut out = vec![];
    let mut stack: Vec<usize> = vec![];
    for start in 0..w * h {
        if !mask[start] || label[start] != 0 {
            continue;
        }
        let id = out.len() as u32 + 1;
        label[start] = id;
        stack.push(start);
        let mut px = vec![];
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(i) = stack.pop() {
            px.push(i as u32);
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if mask[j] && label[j] == 0 {
                        label[j] = id;
                        stack.push(j);
                    }
                }
            }
        }
        out.push(Comp { bx: Bx { x0: x0 as f32, y0: y0 as f32, x1: x1 as f32 + 1.0, y1: y1 as f32 + 1.0 }, px });
    }
    (out, label)
}

/// A sign's own ink cut out of the picture: its pieces' pixels and their soft edge (pixels
/// beside them too light to count, which no other piece holds), in its box with a margin of 1.
pub(crate) fn cut_out(ink: &Gray, label: &[u32], comps: &[Comp], ids: &[usize]) -> (Gray, Bx) {
    let mut b = comps[ids[0]].bx;
    for &i in &ids[1..] {
        b = b.union(&comps[i].bx);
    }
    let (ox, oy) = (b.x0 as isize - 1, b.y0 as isize - 1);
    let (cw, ch) = (b.w() as usize + 2, b.h() as usize + 2);
    let mut g = Gray::new(cw, ch);
    let mine: HashSet<u32> = ids.iter().map(|i| *i as u32 + 1).collect();
    let inside = |x: isize, y: isize| x >= 0 && y >= 0 && x < ink.w as isize && y < ink.h as isize;
    for y in 0..ch {
        for x in 0..cw {
            let (px, py) = (ox + x as isize, oy + y as isize);
            if !inside(px, py) {
                continue;
            }
            let i = py as usize * ink.w + px as usize;
            let l = label[i];
            let take = if l != 0 {
                mine.contains(&l)
            } else {
                // The soft edge: beside one of its pixels.
                (-1isize..=1).any(|dy| (-1isize..=1).any(|dx| inside(px + dx, py + dy) && mine.contains(&label[(py + dy) as usize * ink.w + (px + dx) as usize])))
            };
            if take {
                g.v[y * cw + x] = ink.v[i];
            }
        }
    }
    (g, Bx { x0: 1.0, y0: 1.0, x1: 1.0 + b.w(), y1: 1.0 + b.h() })
}

// ---------------------------------------------------------------------------------------------
// What a sign looks like

/// Side of the normalized picture of a sign.
const N: usize = 32;
const IMG: usize = 256;
const DIR: usize = 128;

/// A sign's features: its shape normalized to a square (16 × 16), the directions of its edges
/// in 4 × 4 zones (8 directions), its proportions and its holes.
#[derive(Clone, Debug)]
pub(crate) struct Feat {
    img: [f32; IMG],
    dir: [f32; DIR],
    aspect: f32,
    holes: u8,
}

/// The features of the ink in `g` within box `b` (continuous pixel coordinates).
pub(crate) fn features(g: &Gray, b: Bx) -> Feat {
    let (bw, bh) = (b.w().max(1.0), b.h().max(1.0));
    // Summed-area table of g: the integral over any rectangle, also between pixels.
    let (w, h) = (g.w, g.h);
    let mut sat = vec![0.0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0.0f64;
        for x in 0..w {
            row += g.v[y * w + x] as f64;
            sat[(y + 1) * (w + 1) + x + 1] = sat[y * (w + 1) + x + 1] + row;
        }
    }
    let integral = |x: f32, y: f32| -> f64 {
        let x = x.clamp(0.0, w as f32) as f64;
        let y = y.clamp(0.0, h as f32) as f64;
        let (xi, yi) = ((x.floor() as usize).min(w), (y.floor() as usize).min(h));
        let (xj, yj) = ((xi + 1).min(w), (yi + 1).min(h));
        let (fx, fy) = (x - xi as f64, y - yi as f64);
        let s = |xx: usize, yy: usize| sat[yy * (w + 1) + xx];
        s(xi, yi) * (1.0 - fx) * (1.0 - fy) + s(xj, yi) * fx * (1.0 - fy) + s(xi, yj) * (1.0 - fx) * fy + s(xj, yj) * fx * fy
    };
    // Aspect-adaptive normalization: the long side fills the square, the short one by the root
    // of the proportion (a bar stays a bar, a dot a dot).
    let long = bw.max(bh);
    let r = bw.min(bh) / long;
    let side = (N - 4) as f32;
    let short = (side * r.sqrt()).max(2.0);
    let (tw, th) = if bw >= bh { (side, short) } else { (short, side) };
    let (sx, sy) = (tw / bw, th / bh);
    let (offx, offy) = ((N as f32 - tw) / 2.0, (N as f32 - th) / 2.0);
    let mut img = [0.0f32; N * N];
    for j in 0..N {
        for i in 0..N {
            let (ax, bx2) = (b.x0 + (i as f32 - offx) / sx, b.x0 + (i as f32 + 1.0 - offx) / sx);
            let (ay, by2) = (b.y0 + (j as f32 - offy) / sy, b.y0 + (j as f32 + 1.0 - offy) / sy);
            let area = ((bx2 - ax) * (by2 - ay)) as f64;
            if area <= 0.0 {
                continue;
            }
            let v = integral(bx2, by2) - integral(ax, by2) - integral(bx2, ay) + integral(ax, ay);
            img[j * N + i] = (v / area).clamp(0.0, 1.0) as f32;
        }
    }
    // A soft blur, so small shifts and stroke weights matter less.
    let k = [0.12f32, 0.23, 0.30, 0.23, 0.12];
    let mut tmp = [0.0f32; N * N];
    for j in 0..N {
        for i in 0..N {
            let mut s = 0.0;
            for (t, kk) in k.iter().enumerate() {
                let ii = i as isize + t as isize - 2;
                if ii >= 0 && ii < N as isize {
                    s += kk * img[j * N + ii as usize];
                }
            }
            tmp[j * N + i] = s;
        }
    }
    let mut sm = [0.0f32; N * N];
    for j in 0..N {
        for i in 0..N {
            let mut s = 0.0;
            for (t, kk) in k.iter().enumerate() {
                let jj = j as isize + t as isize - 2;
                if jj >= 0 && jj < N as isize {
                    s += kk * tmp[jj as usize * N + i];
                }
            }
            sm[j * N + i] = s;
        }
    }
    let mut f = Feat { img: [0.0; IMG], dir: [0.0; DIR], aspect: (bh / bw).ln().clamp(-3.0, 3.0), holes: 0 };
    for j in 0..16 {
        for i in 0..16 {
            f.img[j * 16 + i] = (sm[(2 * j) * N + 2 * i] + sm[(2 * j) * N + 2 * i + 1] + sm[(2 * j + 1) * N + 2 * i] + sm[(2 * j + 1) * N + 2 * i + 1]) / 4.0;
        }
    }
    // Edge directions (Sobel), 8 of them, pooled in 4 × 4 zones with soft borders.
    for y in 1..N - 1 {
        for x in 1..N - 1 {
            let p = |dx: isize, dy: isize| sm[(y as isize + dy) as usize * N + (x as isize + dx) as usize];
            let gx = (p(1, -1) + 2.0 * p(1, 0) + p(1, 1)) - (p(-1, -1) + 2.0 * p(-1, 0) + p(-1, 1));
            let gy = (p(-1, 1) + 2.0 * p(0, 1) + p(1, 1)) - (p(-1, -1) + 2.0 * p(0, -1) + p(1, -1));
            let m = (gx * gx + gy * gy).sqrt();
            if m < 1e-4 {
                continue;
            }
            let a = gy.atan2(gx).rem_euclid(std::f32::consts::TAU) / (std::f32::consts::TAU / 8.0);
            let b0 = a.floor() as usize % 8;
            let fb = a - a.floor();
            let zx = (x as f32 + 0.5) / 8.0 - 0.5;
            let zy = (y as f32 + 0.5) / 8.0 - 0.5;
            let (zx0, zy0) = (zx.floor(), zy.floor());
            let (fx, fy) = (zx - zx0, zy - zy0);
            for (ddx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
                for (ddy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
                    let (cx, cy) = (zx0 + ddx, zy0 + ddy);
                    if !(0.0..4.0).contains(&cx) || !(0.0..4.0).contains(&cy) {
                        continue;
                    }
                    let z = (cy as usize * 4 + cx as usize) * 8;
                    f.dir[z + b0] += m * wx * wy * (1.0 - fb);
                    f.dir[z + (b0 + 1) % 8] += m * wx * wy * fb;
                }
            }
        }
    }
    for v in f.dir.iter_mut() {
        *v = v.sqrt();
    }
    let norm = |v: &mut [f32]| {
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if n > 1e-6 {
            for x in v.iter_mut() {
                *x /= n;
            }
        }
    };
    norm(&mut f.img);
    norm(&mut f.dir);
    f.holes = holes(g, b);
    f
}

/// How many closed holes the sign's ink has (up to 3), small specks of paper left out.
fn holes(g: &Gray, b: Bx) -> u8 {
    let (x0, y0) = (b.x0.floor().max(0.0) as usize, b.y0.floor().max(0.0) as usize);
    let (x1, y1) = ((b.x1.ceil() as usize).min(g.w), (b.y1.ceil() as usize).min(g.h));
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return 0;
    }
    let (w, h) = (x1 - x0 + 2, y1 - y0 + 2);
    let ink = |x: usize, y: usize| x >= 1 && y >= 1 && x - 1 + x0 < x1 && y - 1 + y0 < y1 && g.at(x - 1 + x0, y - 1 + y0) >= INK;
    let mut seen = vec![false; w * h];
    let flood = |sx: usize, sy: usize, seen: &mut Vec<bool>| -> usize {
        let mut st = vec![(sx, sy)];
        seen[sy * w + sx] = true;
        let mut n = 0;
        while let Some((x, y)) = st.pop() {
            n += 1;
            for (dx, dy) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                if !seen[ny * w + nx] && !ink(nx, ny) {
                    seen[ny * w + nx] = true;
                    st.push((nx, ny));
                }
            }
        }
        n
    };
    flood(0, 0, &mut seen);
    let least = ((b.w() * b.h()) * 0.004).max(1.0) as usize;
    let mut n = 0u8;
    for y in 0..h {
        for x in 0..w {
            if !seen[y * w + x] && !ink(x, y) {
                let size = flood(x, y, &mut seen);
                if size >= least {
                    n += 1;
                }
            }
        }
    }
    n.min(3)
}

fn feat_distance(a: &Feat, b: &Feat) -> f32 {
    let mut d1 = 0.0f32;
    for i in 0..IMG {
        let t = a.img[i] - b.img[i];
        d1 += t * t;
    }
    let mut d2 = 0.0f32;
    for i in 0..DIR {
        let t = a.dir[i] - b.dir[i];
        d2 += t * t;
    }
    let da = a.aspect - b.aspect;
    d1 + d2 + 0.25 * da * da + 0.08 * (a.holes as f32 - b.holes as f32).abs()
}

// ---------------------------------------------------------------------------------------------
// The signs known

/// What a sign is, for the formula's structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum K {
    Digit,
    Lower,
    Upper,
    Greek,
    GreekUp,
    /// Binary operators (+, ×, ±…), centred on the math axis.
    Bin,
    /// Relations (=, <, →, ∈…), centred on the math axis.
    Rel,
    Open,
    Close,
    /// | and ‖, opening or closing.
    Fence,
    /// . , ; ! ?
    Punct,
    Prime,
    /// Other symbols (∞, ∂, ∇, %…).
    Ord,
    /// ∑, ∏, ∫…
    Big,
    Root,
    /// A horizontal bar: minus, fraction bar, overline.
    Minus,
    /// Small signs that go over others (^ over a, ~ over n).
    Accent,
}

#[derive(Clone, Debug)]
pub(crate) struct Class {
    pub ch: char,
    pub tex: String,
    pub kind: K,
    /// Added to the distance: rare signs must look more alike to win.
    pub prior: f32,
}

/// Every sign the reader knows.
pub(crate) fn classes() -> &'static [Class] {
    static TABLE: std::sync::OnceLock<Vec<Class>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut v = vec![];
        let mut add = |ch: char, tex: &str, kind: K, prior: f32| v.push(Class { ch, tex: tex.to_string(), kind, prior });
        for c in '0'..='9' {
            add(c, &c.to_string(), K::Digit, 0.0);
        }
        for c in 'a'..='z' {
            add(c, &c.to_string(), K::Lower, 0.0);
        }
        for c in 'A'..='Z' {
            add(c, &c.to_string(), K::Upper, 0.01);
        }
        for (c, t, p) in [
            ('α', "\\alpha", 0.02),
            ('β', "\\beta", 0.02),
            ('γ', "\\gamma", 0.03),
            ('δ', "\\delta", 0.03),
            ('ϵ', "\\epsilon", 0.05),
            ('ε', "\\varepsilon", 0.05),
            ('ζ', "\\zeta", 0.06),
            ('η', "\\eta", 0.05),
            ('θ', "\\theta", 0.02),
            ('κ', "\\kappa", 0.07),
            ('λ', "\\lambda", 0.02),
            ('μ', "\\mu", 0.03),
            ('ν', "\\nu", 0.08),
            ('ξ', "\\xi", 0.06),
            ('π', "\\pi", 0.01),
            ('ρ', "\\rho", 0.05),
            ('σ', "\\sigma", 0.03),
            ('τ', "\\tau", 0.05),
            ('φ', "\\varphi", 0.04),
            ('ϕ', "\\phi", 0.04),
            ('χ', "\\chi", 0.07),
            ('ψ', "\\psi", 0.05),
            ('ω', "\\omega", 0.03),
        ] {
            add(c, t, K::Greek, p);
        }
        for (c, t, p) in [('Γ', "\\Gamma", 0.04), ('Δ', "\\Delta", 0.02), ('Θ', "\\Theta", 0.04), ('Λ', "\\Lambda", 0.05), ('Ξ', "\\Xi", 0.08), ('Π', "\\Pi", 0.04), ('Σ', "\\Sigma", 0.04), ('Φ', "\\Phi", 0.04), ('Ψ', "\\Psi", 0.05), ('Ω', "\\Omega", 0.03)] {
            add(c, t, K::GreekUp, p);
        }
        for (c, t, p) in [('+', "+", 0.0), ('×', "\\times", 0.02), ('÷', "\\div", 0.03), ('±', "\\pm", 0.02), ('∓', "\\mp", 0.06), ('∗', "\\ast", 0.08), ('∘', "\\circ", 0.08), ('∪', "\\cup", 0.06), ('∩', "\\cap", 0.06), ('∧', "\\wedge", 0.08), ('∨', "\\vee", 0.08), ('⊕', "\\oplus", 0.08), ('⊗', "\\otimes", 0.08)] {
            add(c, t, K::Bin, p);
        }
        for (c, t, p) in [
            ('=', "=", 0.0),
            ('≠', "\\neq", 0.02),
            ('<', "<", 0.01),
            ('>', ">", 0.01),
            ('≤', "\\leq", 0.02),
            ('≥', "\\geq", 0.02),
            ('≈', "\\approx", 0.03),
            ('≡', "\\equiv", 0.04),
            ('∼', "\\sim", 0.05),
            ('∝', "\\propto", 0.08),
            ('→', "\\to", 0.01),
            ('←', "\\leftarrow", 0.06),
            ('↔', "\\leftrightarrow", 0.08),
            ('⇒', "\\Rightarrow", 0.04),
            ('⇔', "\\Leftrightarrow", 0.05),
            ('∈', "\\in", 0.03),
            ('∉', "\\notin", 0.06),
            ('⊂', "\\subset", 0.05),
            ('⊆', "\\subseteq", 0.06),
            ('⊃', "\\supset", 0.07),
            ('⊥', "\\perp", 0.08),
            ('∥', "\\parallel", 0.08),
            (':', ":", 0.02),
        ] {
            add(c, t, K::Rel, p);
        }
        for (c, t, k, p) in [('(', "(", K::Open, 0.0), (')', ")", K::Close, 0.0), ('[', "[", K::Open, 0.01), (']', "]", K::Close, 0.01), ('{', "\\{", K::Open, 0.02), ('}', "\\}", K::Close, 0.02), ('⟨', "\\langle", K::Open, 0.06), ('⟩', "\\rangle", K::Close, 0.06), ('⌊', "\\lfloor", K::Open, 0.08), ('⌋', "\\rfloor", K::Close, 0.08), ('⌈', "\\lceil", K::Open, 0.08), ('⌉', "\\rceil", K::Close, 0.08), ('|', "|", K::Fence, 0.01), ('‖', "\\|", K::Fence, 0.06)] {
            add(c, t, k, p);
        }
        for (c, t, p) in [(',', ",", 0.0), ('.', ".", 0.0), (';', ";", 0.02), ('!', "!", 0.02), ('?', "?", 0.06)] {
            add(c, t, K::Punct, p);
        }
        add('′', "'", K::Prime, 0.02);
        for (c, t, p) in [('∞', "\\infty", 0.01), ('∂', "\\partial", 0.01), ('∇', "\\nabla", 0.03), ('∀', "\\forall", 0.05), ('∃', "\\exists", 0.05), ('∅', "\\emptyset", 0.06), ('ℓ', "\\ell", 0.06), ('ℏ', "\\hbar", 0.07), ('%', "\\%", 0.03), ('/', "/", 0.01), ('°', "^{\\circ}", 0.06), ('∠', "\\angle", 0.08), ('¬', "\\neg", 0.08), ('ℝ', "\\mathbb{R}", 0.04), ('ℕ', "\\mathbb{N}", 0.05), ('ℤ', "\\mathbb{Z}", 0.05), ('ℚ', "\\mathbb{Q}", 0.06), ('ℂ', "\\mathbb{C}", 0.06)] {
            add(c, t, K::Ord, p);
        }
        for (c, t, p) in [('∑', "\\sum", 0.0), ('∏', "\\prod", 0.02), ('∫', "\\int", 0.0), ('∬', "\\iint", 0.03), ('∭', "\\iiint", 0.05), ('∮', "\\oint", 0.03), ('⋃', "\\bigcup", 0.06), ('⋂', "\\bigcap", 0.06)] {
            add(c, t, K::Big, p);
        }
        add('√', "\\sqrt", K::Root, 0.0);
        add('−', "-", K::Minus, 0.0);
        add('^', "\\hat", K::Accent, 0.06);
        add('~', "\\tilde", K::Accent, 0.08);
        v
    })
}

/// The class of a character, if the reader knows it.
pub(crate) fn class_of(c: char) -> Option<usize> {
    classes().iter().position(|k| k.ch == c)
}

/// A sign drawn from a font, to compare with.
struct Tmpl {
    class: u16,
    upright: bool,
    parts: u8,
    f: Feat,
}

/// The signs to compare with, and each sign's height above and below the baseline (em).
pub(crate) struct Templates {
    list: Vec<Tmpl>,
    /// (ink above the baseline, ink below it) in em, per class; (0, 0) when unknown.
    pub metrics: Vec<(f32, f32)>,
    /// Height of the math axis (the middle of + and of fraction bars) above the baseline, em.
    pub axis: f32,
}

static CACHE: Mutex<Option<(String, Arc<Templates>)>> = Mutex::new(None);

/// The signs to compare with, drawn once (and kept) from these fonts.
pub(crate) fn templates(faces: &[FaceInfo], family: &str) -> Arc<Templates> {
    let key = format!("{family}|{}", faces.len());
    if let Some((k, t)) = CACHE.lock().ok().and_then(|c| c.clone()) {
        if k == key {
            return t;
        }
    }
    // Drawn on several threads at once (each its own fonts), the signs shared out among them.
    let parts = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
    let done: Vec<(Vec<Tmpl>, Vec<Vec<(f32, f32)>>)> = std::thread::scope(|s| {
        let work: Vec<_> = (0..parts)
            .map(|part| {
                s.spawn(move || {
                    let mut db = FontDb::new();
                    db.set_faces(faces.to_vec());
                    build_templates(&db, family, part, parts)
                })
            })
            .collect();
        work.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut list = vec![];
    let mut ext: Vec<Vec<(f32, f32)>> = vec![vec![]; classes().len()];
    for (l, e) in done {
        list.extend(l);
        for (all, mine) in ext.iter_mut().zip(e) {
            all.extend(mine);
        }
    }
    let t = Arc::new(finish_templates(list, ext));
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((key, t.clone()));
    }
    t
}

/// A path's ink as coverage (0 … 1), `scale` pixels per unit, with a margin of 3 pixels.
fn raster(path: &tiny_skia::Path, scale: f32, rule: tiny_skia::FillRule) -> Option<Gray> {
    let b = path.bounds();
    let (w, h) = ((b.width() * scale).ceil() as usize + 6, (b.height() * scale).ceil() as usize + 6);
    if w > 2000 || h > 2000 {
        return None;
    }
    let mut pm = tiny_skia::Pixmap::new(w as u32, h as u32)?;
    let tr = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, 3.0 - b.left() * scale, 3.0 - b.top() * scale);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(0, 0, 0, 255);
    pm.fill_path(path, &paint, rule, tr, None);
    Some(Gray { w, h, v: pm.pixels().iter().map(|p| p.alpha() as f32 / 255.0).collect() })
}

/// The pieces of a drawn sign (specks left out) and its features (all its ink together).
fn drawn_features(cov: &Gray) -> Option<(Feat, u8)> {
    let mask: Vec<bool> = cov.v.iter().map(|v| *v >= INK).collect();
    let (comps, label) = components(&mask, cov.w, cov.h);
    let big = comps.iter().map(|c| c.bx.w().max(c.bx.h())).fold(0.0f32, f32::max);
    let ids: Vec<usize> = (0..comps.len()).filter(|&i| comps[i].bx.w().max(comps[i].bx.h()) >= (big * 0.06).max(1.0) && comps[i].px.len() >= 2).collect();
    if ids.is_empty() {
        return None;
    }
    let (g, b) = cut_out(cov, &label, &comps, &ids);
    Some((features(&g, b), ids.len().min(4) as u8))
}

/// The drawings of the signs whose class is `part` modulo `parts` (with the grown delimiters
/// in part 0), and the signs' extents above and below the baseline.
fn build_templates(db: &FontDb, family: &str, part: usize, parts: usize) -> (Vec<Tmpl>, Vec<Vec<(f32, f32)>>) {
    let table = classes();
    let mut list = vec![];
    let mut ext: Vec<Vec<(f32, f32)>> = vec![vec![]; table.len()];
    // The faces: the formulas' family as the Math mode sets it (missing signs from the fonts it
    // falls back on), then other common serif, math and sans families of this computer.
    struct Face {
        fd: Arc<FontData>,
        italic: bool,
        own: bool,
    }
    let mut faces: Vec<Face> = vec![];
    let mut seen: HashSet<usize> = HashSet::new();
    let mut add = |fam: &str, styles: &[(&str, bool)], own: bool, faces: &mut Vec<Face>| {
        if !db.has_family(fam) {
            return false;
        }
        for (st, italic) in styles {
            if let Some(fd) = db.face(fam, st) {
                if seen.insert(fd.id) {
                    faces.push(Face { fd, italic: *italic, own });
                }
            }
        }
        true
    };
    let all = [("Regular", false), ("Italic", true), ("Bold", false), ("Bold Italic", true)];
    let two = [("Regular", false), ("Italic", true)];
    add(family, &all, true, &mut faces);
    let mut serif = 0;
    for f in ["Times New Roman", "Latin Modern Roman", "CMU Serif", "STIX Two Text", "Cambria", "Palatino", "Georgia", "DejaVu Serif", "Noto Serif", "Liberation Serif", "Times"] {
        if serif < 3 && f != family && add(f, &two, false, &mut faces) {
            serif += 1;
        }
    }
    for f in ["STIX Two Math", "Latin Modern Math", "Cambria Math", "Noto Sans Math", "DejaVu Math TeX Gyre"] {
        if add(f, &[("Regular", false)], false, &mut faces) {
            break;
        }
    }
    for f in ["Helvetica Neue", "Arial", "Roboto", "Noto Sans", "DejaVu Sans", "Liberation Sans", "Helvetica"] {
        if add(f, &two, false, &mut faces) {
            break;
        }
    }
    let has_own = faces.iter().any(|f| f.own);
    let ink_height = |fd: &FontData, c: char| -> f32 { fd.shape(&c.to_string()).first().and_then(|g| fd.glyph_path(g.gid)).map(|p| p.bounds().height()).unwrap_or(0.0) };
    for face in &faces {
        // Old-style figures (a 0 as small as an o) are no digits a formula sets.
        let old_style = !face.own && ink_height(&face.fd, '0') < 1.15 * ink_height(&face.fd, 'o');
        for (ci, class) in table.iter().enumerate() {
            let letter = matches!(class.kind, K::Lower | K::Upper | K::Greek | K::GreekUp);
            // Italic faces draw only letters (digits and signs are upright in formulas).
            if ci % parts != part || (face.italic && !letter) || (old_style && class.kind == K::Digit) {
                continue;
            }
            if class.kind == K::Minus {
                continue;
            }
            let fd = if face.fd.has_char(class.ch) {
                face.fd.clone()
            } else if face.own && !face.italic {
                match db.fallback_for(class.ch) {
                    Some(f) => f,
                    None => continue,
                }
            } else {
                continue;
            };
            let s = class.ch.to_string();
            let Some(gid) = fd.shape(&s).first().map(|g| g.gid).filter(|g| *g != 0) else { continue };
            let Some(path) = fd.glyph_path(gid) else { continue };
            let b = path.bounds();
            if b.width() <= 0.0 || b.height() <= 0.0 {
                continue;
            }
            if face.own || !has_own {
                ext[ci].push((-b.top(), b.bottom()));
            }
            for scale in [64.0f32, 20.0] {
                if let Some(mut cov) = raster(&path, scale, tiny_skia::FillRule::Winding) {
                    if let Some((f, parts)) = drawn_features(&cov) {
                        list.push(Tmpl { class: ci as u16, upright: !face.italic, parts, f });
                    }
                    // An italic f leans over the next sign and touches it («f(»): also as it
                    // is when cut from it, the end of its hook gone.
                    if face.italic && class.ch == 'f' {
                        for keep in [0.8f32, 0.68] {
                            let cut = 3 + ((cov.w - 6) as f32 * keep) as usize;
                            for y in 0..cov.h {
                                for x in cut..cov.w {
                                    cov.v[y * cov.w + x] = 0.0;
                                }
                            }
                            if let Some((f, parts)) = drawn_features(&cov) {
                                list.push(Tmpl { class: ci as u16, upright: false, parts, f });
                            }
                        }
                    }
                }
            }
        }
    }
    // Delimiters as the Math mode draws them when they grow.
    let formula_path = |src: &str| -> Option<tiny_skia::Path> {
        let mut f = crate::mathobj::Formula::new(src, 20.0, db);
        f.family = family.to_string();
        let b = f.build(db);
        if b.error.is_some() {
            return None;
        }
        crate::render::to_skia_path(&b.path)
    };
    let delims: [(&str, char); 14] = [("(", '('), (")", ')'), ("[", '['), ("]", ']'), ("\\{", '{'), ("\\}", '}'), ("|", '|'), ("\\|", '‖'), ("\\langle", '⟨'), ("\\rangle", '⟩'), ("\\lfloor", '⌊'), ("\\rfloor", '⌋'), ("\\lceil", '⌈'), ("\\rceil", '⌉')];
    for (d, ch) in delims {
        let Some(ci) = class_of(ch).filter(|_| part == 0) else { continue };
        let open = matches!(table[ci].kind, K::Open | K::Fence);
        let mut sources: Vec<String> = ["\\big", "\\Big", "\\bigg", "\\Bigg"].iter().map(|s| format!("{s}{d}")).collect();
        let tall = "\\vphantom{\\begin{matrix}a\\\\b\\\\c\\\\d\\end{matrix}}";
        sources.push(if open { format!("\\left{d} {tall} \\right.") } else { format!("\\left. {tall} \\right{d}") });
        for src in sources {
            if let Some(path) = formula_path(&src) {
                if let Some(cov) = raster(&path, 3.0, tiny_skia::FillRule::EvenOdd) {
                    if let Some((f, parts)) = drawn_features(&cov) {
                        list.push(Tmpl { class: ci as u16, upright: true, parts, f });
                    }
                }
            }
        }
    }
    (list, ext)
}

/// The templates from all the drawings: each sign's usual extents, and the math axis.
fn finish_templates(list: Vec<Tmpl>, ext: Vec<Vec<(f32, f32)>>) -> Templates {
    let metrics: Vec<(f32, f32)> = ext
        .iter()
        .map(|v| {
            if v.is_empty() {
                return (0.0, 0.0);
            }
            let mut a: Vec<f32> = v.iter().map(|e| e.0).collect();
            let mut b: Vec<f32> = v.iter().map(|e| e.1).collect();
            a.sort_by(f32::total_cmp);
            b.sort_by(f32::total_cmp);
            (a[a.len() / 2], b[b.len() / 2])
        })
        .collect();
    let axis = class_of('+').map(|i| metrics[i]).filter(|m| m.0 > 0.2).map(|m| (m.0 - m.1) / 2.0).unwrap_or(0.25).clamp(0.18, 0.4);
    Templates { list, metrics, axis }
}

impl Templates {
    /// The nearest classes for a sign of `parts` pieces (one per class, nearest first), with
    /// whether the nearest drawing of each was upright; `keep` limits the classes.
    pub(crate) fn classify(&self, f: &Feat, parts: u8, keep: &dyn Fn(usize) -> bool) -> Vec<(usize, f32, bool)> {
        let table = classes();
        let mut best: Vec<(f32, bool)> = vec![(f32::INFINITY, true); table.len()];
        for t in &self.list {
            if t.parts != parts.min(4) {
                continue;
            }
            let c = t.class as usize;
            if (t.f.aspect - f.aspect).abs() > 1.3 || !keep(c) {
                continue;
            }
            let d = feat_distance(f, &t.f);
            if d < best[c].0 {
                best[c] = (d, t.upright);
            }
        }
        let mut out: Vec<(usize, f32, bool)> = best.iter().enumerate().filter(|(_, b)| b.0.is_finite()).map(|(c, b)| (c, b.0 + table[c].prior, b.1)).collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out.truncate(8);
        out
    }

    /// Ink height of a class in em (0 when unknown).
    fn height(&self, c: usize) -> f32 {
        let m = self.metrics[c];
        m.0 + m.1
    }
}

// ---------------------------------------------------------------------------------------------
// Signs from the pieces

/// A sign read in the picture.
#[derive(Clone, Debug)]
pub(crate) struct Sign {
    pub bx: Bx,
    pub class: usize,
    /// How far it is from the nearest drawn sign (lower: surer).
    pub dist: f32,
    /// The candidates, nearest first (the chosen one included).
    pub alts: Vec<(usize, f32, bool)>,
    pub upright: bool,
    /// A root sign drawn with its roof: where the roof starts (x).
    pub roof: Option<f32>,
}

/// The ink of the picture, straightened, as signs; and a typical letter size (pixels per em).
pub(crate) struct Page {
    pub signs: Vec<Sign>,
    pub em: f32,
}

/// Whether a piece is a filled horizontal bar: its height hardly more than its stroke (soft
/// rows above and below it allowed; a long thin one may waver by a row in a photo).
pub(crate) fn is_bar(c: &Comp) -> bool {
    let (w, h) = (c.bx.w(), c.bx.h());
    let stroke = c.px.len() as f32 / w.max(1.0);
    w >= 2.4 * h && w >= 4.0 && (h <= 1.35 * stroke + 0.8 || (w >= 12.0 * h && h <= stroke + 2.0))
}

/// Where a root sign's roof starts, when the piece is a root drawn with its roof (√ and a bar
/// to the right along its top, nothing under the bar).
fn roof_of(c: &Comp, w: usize) -> Option<f32> {
    let (x0, y0) = (c.bx.x0 as usize, c.bx.y0 as usize);
    let (bw, bh) = (c.bx.w() as usize, c.bx.h() as usize);
    if bw < 6 || bh < 6 {
        return None;
    }
    let mut top = vec![usize::MAX; bw];
    let mut bottom = vec![0usize; bw];
    for &p in &c.px {
        let (x, y) = (p as usize % w - x0, p as usize / w - y0);
        top[x] = top[x].min(y);
        bottom[x] = bottom[x].max(y);
    }
    let band = ((bh as f32 * 0.14).ceil() as usize).max(2);
    // Roof columns: ink only in the top band.
    let roof = |x: usize| top[x] != usize::MAX && top[x] <= band && bottom[x] <= band + 1;
    let mut xv = bw;
    while xv > 0 && roof(xv - 1) {
        xv -= 1;
    }
    if bw - xv < bw / 4 || xv < 3 || bw - xv < 4 {
        return None;
    }
    // The roof is straight and even (not the curl at the top of an integral) past where the
    // stroke joins it.
    let run = (xv + (bw - xv) * 3 / 10).max(xv + 1)..(bw - 1);
    let spread = |v: &dyn Fn(usize) -> usize| run.clone().map(v).max().unwrap_or(0) - run.clone().map(v).min().unwrap_or(0);
    let slack = 1 + bh / 40;
    if spread(&|x| top[x]) > slack || spread(&|x| bottom[x] - top[x]) > slack {
        return None;
    }
    // The tick: the leftmost columns have ink low, not in the top band.
    let left: Vec<usize> = (0..(xv / 4).max(1)).filter(|&x| top[x] != usize::MAX).collect();
    if left.is_empty() || left.iter().any(|&x| top[x] <= band) || left.iter().all(|&x| bottom[x] < bh / 3) {
        return None;
    }
    // The foot reaches the bottom, right of the tick.
    let foot: Vec<usize> = (0..xv).filter(|&x| top[x] != usize::MAX && bottom[x] + 2 >= bh).collect();
    if foot.is_empty() || foot[0] < xv / 6 {
        return None;
    }
    // The stroke up to the roof: the columns just left of it reach the top.
    if !(xv.saturating_sub(3)..xv).any(|x| top[x] <= band) {
        return None;
    }
    Some(c.bx.x0 + xv as f32)
}

/// Some pixels' ink cut out of the picture, with the soft edge beside them that no piece holds:
/// that picture, their box in it and their box in the page.
fn cut_pixels(ink: &Gray, label: &[u32], px: &[u32]) -> (Gray, Bx, Bx) {
    let w = ink.w;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for &p in px {
        let (x, y) = (p as usize % w, p as usize / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let (cw, ch) = (x1 - x0 + 3, y1 - y0 + 3);
    let mut g = Gray::new(cw, ch);
    let mut own = vec![false; cw * ch];
    for &p in px {
        let i = (p as usize / w - y0 + 1) * cw + p as usize % w - x0 + 1;
        own[i] = true;
        g.v[i] = ink.v[p as usize];
    }
    for y in 0..ch {
        for x in 0..cw {
            let (gx, gy) = ((x0 + x) as isize - 1, (y0 + y) as isize - 1);
            if own[y * cw + x] || gx < 0 || gy < 0 || gx >= w as isize || gy >= ink.h as isize {
                continue;
            }
            let i = gy as usize * w + gx as usize;
            if label[i] == 0 && (y.saturating_sub(1)..(y + 2).min(ch)).any(|yy| (x.saturating_sub(1)..(x + 2).min(cw)).any(|xx| own[yy * cw + xx])) {
                g.v[y * cw + x] = ink.v[i];
            }
        }
    }
    let inner = Bx { x0: 1.0, y0: 1.0, x1: (x1 - x0 + 2) as f32, y1: (y1 - y0 + 2) as f32 };
    (g, inner, Bx { x0: x0 as f32, y0: y0 as f32, x1: x1 as f32 + 1.0, y1: y1 as f32 + 1.0 })
}

/// Signs that touch (italic letters as «mx» or «dx», «f(»): the piece cut where a straight or
/// slanted cut crosses the least ink, its parts cut again (up to four); the parts when they read
/// clearly better than the whole (`whole`: its distance), else None.
fn split(ink: &Gray, label: &[u32], px: &[u32], tm: &Templates, em: f32, whole: f32, depth: u8) -> Option<Vec<Sign>> {
    let w = ink.w;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for &p in px {
        let (x, y) = (p as usize % w, p as usize / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let (bw, bh) = (cw as f32, ch as f32);
    if depth > 2 || bw < (if depth == 0 { 0.45 } else { 0.75 }) * em || bw < 0.6 * bh || px.len() < 16 {
        return None;
    }
    let mut m = vec![false; cw * ch];
    for &p in px {
        m[(p as usize / w - y0) * cw + p as usize % w - x0] = true;
    }
    let ink_at = |x: usize, y: usize| if m[y * cw + x] { 1.0f32 } else { 0.0 };
    let (lo, hi) = ((0.18 * bw).max(2.0) as usize, ((0.82 * bw) as usize).min(cw - 1));
    if hi <= lo + 1 {
        return None;
    }
    // The cheapest of some costs (lowest in their neighbourhood), a little apart.
    let cheapest = |costs: &[f32]| -> Vec<usize> {
        let least = costs.iter().copied().fold(f32::INFINITY, f32::min);
        let mut order: Vec<usize> = (0..costs.len()).filter(|&i| costs[i] <= least + 2.5 + bh / 8.0 && (i == 0 || costs[i] <= costs[i - 1]) && (i + 1 == costs.len() || costs[i] <= costs[i + 1])).collect();
        order.sort_by(|a, b| costs[*a].total_cmp(&costs[*b]));
        let mut picked: Vec<usize> = vec![];
        for i in order {
            if picked.len() < 3 && picked.iter().all(|&j| (i as f32 - j as f32).abs() >= 0.08 * em) {
                picked.push(i);
            }
        }
        picked
    };
    // Cuts: where each crosses each row. Straight ones, upright or leaning like italics…
    let mut cuts: Vec<Vec<f32>> = vec![];
    for slant in [0.0f32, 0.22] {
        let at = |xm: f32, y: usize| xm + slant * (bh / 2.0 - y as f32 - 0.5);
        let costs: Vec<f32> = (lo..=hi).map(|x| (0..ch).map(|y| at(x as f32 + 0.5, y)).enumerate().filter(|(_, c)| *c >= 0.0 && (*c as usize) < cw).map(|(y, c)| ink_at(c as usize, y)).sum()).collect();
        for i in cheapest(&costs) {
            cuts.push((0..ch).map(|y| at((lo + i) as f32 + 0.5, y)).collect());
        }
    }
    // …and ones that bend round the signs: the paths through the least ink, the cheapest for
    // each place they end at the bottom and for each place they start at the top (where the
    // signs touch, the cut may go through either).
    for up in [false, true] {
        let row = |y: usize| if up { ch - 1 - y } else { y };
        let mut acc = vec![f32::INFINITY; cw * ch];
        let mut from = vec![0usize; cw * ch];
        for x in lo..=hi {
            acc[x] = ink_at(x, row(0));
        }
        for y in 1..ch {
            for x in lo..=hi {
                let mut b = (f32::INFINITY, x);
                for p in x.saturating_sub(1).max(lo)..=(x + 1).min(hi) {
                    let v = acc[(y - 1) * cw + p] + if p == x { 0.0 } else { 0.05 };
                    if v < b.0 {
                        b = (v, p);
                    }
                }
                acc[y * cw + x] = b.0 + ink_at(x, row(y));
                from[y * cw + x] = b.1;
            }
        }
        let ends: Vec<f32> = (lo..=hi).map(|x| acc[(ch - 1) * cw + x]).collect();
        for i in cheapest(&ends) {
            let mut xs = vec![0.0f32; ch];
            let mut x = lo + i;
            for y in (0..ch).rev() {
                xs[row(y)] = x as f32;
                x = from[y * cw + x];
            }
            cuts.push(xs);
        }
    }
    let any = |_c: usize| true;
    let mut best: Option<(f32, Vec<Sign>)> = None;
    let mut seen: Vec<usize> = vec![];
    for cut in cuts {
        let (mut left, mut right): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
        for &p in px {
            let (x, y) = (p as usize % w - x0, p as usize / w - y0);
            if (x as f32 + 0.5) < cut[y] {
                left.push(p);
            } else {
                right.push(p);
            }
        }
        // The same cut found twice.
        if seen.contains(&left.len()) {
            continue;
        }
        seen.push(left.len());
        let mut parts: Vec<Sign> = vec![];
        for side in [left, right] {
            if side.len() < 6 {
                parts.clear();
                break;
            }
            let (g, inner, page) = cut_pixels(ink, label, &side);
            if page.w() < 0.12 * em {
                parts.clear();
                break;
            }
            let c = tm.classify(&features(&g, inner), 1, &any);
            let Some(&(class, dist, upright)) = c.first() else {
                parts.clear();
                break;
            };
            match if dist > 0.18 { split(ink, label, &side, tm, em, dist, depth + 1) } else { None } {
                Some(more) => parts.extend(more),
                None => parts.push(Sign { bx: page, class, dist, alts: c, upright, roof: None }),
            }
        }
        if parts.len() < 2 {
            continue;
        }
        // Each extra part must earn its place.
        let mean = parts.iter().map(|s| s.dist).sum::<f32>() / parts.len() as f32 + 0.03 * (parts.len() - 1) as f32;
        let worst = parts.iter().map(|s| s.dist).fold(0.0f32, f32::max);
        if worst < 0.4 && best.as_ref().is_none_or(|b| mean < b.0) {
            best = Some((mean, parts));
        }
    }
    best.filter(|b| b.0 < whole - 0.1 && b.0 < 0.6 * whole).map(|b| b.1)
}

/// The ink above INK and the fainter ink (above `low`) that reaches it: the thin strokes of
/// small type stay whole.
fn joined_ink(ink: &Gray, low: f32) -> Vec<bool> {
    let (w, h) = (ink.w, ink.h);
    let mut mask: Vec<bool> = ink.v.iter().map(|v| *v >= INK).collect();
    let mut stack: Vec<usize> = (0..w * h).filter(|&i| mask[i]).collect();
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        for (dx, dy) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x as isize + dx, y as isize + dy);
            if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if !mask[j] && ink.v[j] >= low {
                mask[j] = true;
                stack.push(j);
            }
        }
    }
    mask
}

/// Small type: pieces that fainter ink joins straight to each other are one piece (the thin
/// strokes that broke), but not a dot or a bar over or under another (i, !, =, ≤ keep theirs).
fn join_strokes(ink: &Gray, comps: Vec<Comp>, label: Vec<u32>, em: f32) -> (Vec<Comp>, Vec<u32>) {
    let (w, h) = (ink.w, ink.h);
    // The faint ink shared out among the pieces (each from the nearest), and where two meet.
    let mut owner = label.clone();
    let mut queue: std::collections::VecDeque<usize> = (0..w * h).filter(|&i| owner[i] != 0).collect();
    let mut meet: HashSet<(u32, u32)> = HashSet::new();
    while let Some(i) = queue.pop_front() {
        let (x, y) = (i % w, i / w);
        for (dx, dy) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x as isize + dx, y as isize + dy);
            if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if owner[j] == 0 {
                if ink.v[j] >= 0.18 {
                    owner[j] = owner[i];
                    queue.push_back(j);
                }
            } else if owner[j] != owner[i] {
                meet.insert((owner[i].min(owner[j]), owner[i].max(owner[j])));
            }
        }
    }
    let mut parent: Vec<usize> = (0..comps.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let small = |c: &Comp| c.bx.w().max(c.bx.h()) <= 0.34 * em;
    for (a, b) in meet {
        let (ca, cb) = (&comps[a as usize - 1], &comps[b as usize - 1]);
        let stacked = ca.bx.x_overlap(&cb.bx) > 0.3 * ca.bx.w().min(cb.bx.w()) && ca.bx.y_overlap(&cb.bx) <= 0.0;
        if stacked && (small(ca) || small(cb) || is_bar(ca) || is_bar(cb)) {
            continue;
        }
        let (ra, rb) = (root(&mut parent, a as usize - 1), root(&mut parent, b as usize - 1));
        parent[ra] = rb;
    }
    let mut id = vec![usize::MAX; comps.len()];
    let mut out: Vec<Comp> = vec![];
    for i in 0..comps.len() {
        let r = root(&mut parent, i);
        if id[r] == usize::MAX {
            id[r] = out.len();
            out.push(Comp { bx: comps[i].bx, px: vec![] });
        }
        let o = &mut out[id[r]];
        o.bx = o.bx.union(&comps[i].bx);
        o.px.extend_from_slice(&comps[i].px);
    }
    let label = label.iter().map(|&l| if l == 0 { 0 } else { id[root(&mut parent, l as usize - 1)] as u32 + 1 }).collect();
    (out, label)
}

/// The signs of a formula's picture (`small_type`: small type read larger).
pub(crate) fn signs_of(ink: &Gray, tm: &Templates, small_type: bool) -> Option<Page> {
    let mut ink = ink.clone();
    let mask: Vec<bool> = ink.v.iter().map(|v| *v >= INK).collect();
    let a = skew(&mask, ink.w, ink.h);
    if a != 0.0 {
        ink = rotate(&ink, -a);
    }
    let mask: Vec<bool> = ink.v.iter().map(|v| *v >= INK).collect();
    let (mut comps, mut label) = components(&mask, ink.w, ink.h);
    if comps.is_empty() {
        return None;
    }
    if small_type {
        let mut hs: Vec<f32> = comps.iter().filter(|c| c.bx.h() >= 3.0 && c.px.len() >= 4).map(|c| c.bx.h()).collect();
        hs.sort_by(f32::total_cmp);
        if let Some(t) = hs.get(hs.len() / 2) {
            (comps, label) = join_strokes(&ink, comps, label, t / 0.6);
        }
    }
    // A typical letter's height, for what counts as a speck.
    let mut hs: Vec<f32> = comps.iter().filter(|c| c.bx.h() >= 3.0 && c.px.len() >= 4).map(|c| c.bx.h()).collect();
    if hs.is_empty() {
        return None;
    }
    hs.sort_by(f32::total_cmp);
    let typical = hs[hs.len() / 2];
    let keep: Vec<usize> = (0..comps.len())
        .filter(|&i| {
            let c = &comps[i];
            c.px.len() >= 2 && c.bx.w().max(c.bx.h()) >= (typical * 0.1).max(1.5)
        })
        .collect();
    if keep.is_empty() || keep.len() > 1500 {
        return None;
    }
    let em0 = typical / 0.6;
    let table = classes();
    let minus = class_of('−').unwrap_or(0);
    let root = class_of('√').unwrap_or(0);
    let any = |_c: usize| true;
    // Each piece alone.
    let mut alone: Vec<Vec<(usize, f32, bool)>> = vec![];
    let mut roofs: Vec<Option<f32>> = vec![];
    for &i in &keep {
        let mut roof = roof_of(&comps[i], ink.w);
        let cands = if is_bar(&comps[i]) {
            vec![(minus, 0.0, true)]
        } else {
            let (g, b) = cut_out(&ink, &label, &comps, &[i]);
            let c = tm.classify(&features(&g, b), 1, &any);
            // Shaped like a root with its roof, unless it plainly is a big operator.
            if c.first().is_some_and(|f| f.1 < 0.15 && table[f.0].kind == K::Big) {
                roof = None;
            }
            if roof.is_some() {
                vec![(root, 0.1, true)]
            } else {
                c
            }
        };
        alone.push(cands);
        roofs.push(roof);
    }
    // Pieces that may make one sign: one above the other (or crossing), close, at least one of
    // them small or a bar; or pieces of one stroke, joined by fainter ink (small type).
    let n = keep.len();
    let small = |i: usize| comps[keep[i]].bx.w().max(comps[keep[i]].bx.h()) <= 0.34 * em0;
    let barish = |i: usize| is_bar(&comps[keep[i]]);
    let (_, faint) = components(&joined_ink(&ink, 0.18), ink.w, ink.h);
    let stroke = |i: usize| faint[comps[keep[i]].px[0] as usize];
    let mut pairs: Vec<Vec<usize>> = vec![vec![]; n];
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&comps[keep[i]].bx, &comps[keep[j]].bx);
            let ov = a.x_overlap(b);
            let narrow = a.w().min(b.w());
            let across = ov >= 0.25 * narrow || (a.cx() - b.cx()).abs() <= 0.5 * a.w().max(b.w()) + 0.08 * em0;
            let gap = -a.y_overlap(b);
            let crossing = a.x_overlap(b) > 0.0 && a.y_overlap(b) > 0.0;
            let joined = stroke(i) == stroke(j);
            if !((across && gap <= 0.45 * em0) || crossing || joined) {
                continue;
            }
            if !(small(i) || small(j) || barish(i) || barish(j) || crossing || joined) {
                continue;
            }
            if roofs[i].is_some() || roofs[j].is_some() {
                continue;
            }
            pairs[i].push(j);
            pairs[j].push(i);
        }
    }
    // Candidate groups of two and three pieces, judged as one sign.
    let mut groups: Vec<(Vec<usize>, Vec<(usize, f32, bool)>)> = vec![];
    let mut tried: HashSet<Vec<usize>> = HashSet::new();
    for i in 0..n {
        for &j in &pairs[i] {
            let mut g2 = vec![i, j];
            g2.sort();
            let mut sets = vec![g2];
            for &k in pairs[i].iter().chain(pairs[j].iter()) {
                if k != i && k != j {
                    let mut g3 = vec![i, j, k];
                    g3.sort();
                    sets.push(g3);
                }
            }
            for g in sets {
                if !tried.insert(g.clone()) {
                    continue;
                }
                // Bars together must be alike (= and ≡), not a minus over a fraction bar.
                let bars: Vec<&Bx> = g.iter().filter(|&&k| barish(k)).map(|&k| &comps[keep[k]].bx).collect();
                if bars.len() >= 2 && bars.iter().any(|b| (b.w() / bars[0].w() - 1.0).abs() > 0.3 || (b.x0 - bars[0].x0).abs() > 0.25 * bars[0].w()) {
                    continue;
                }
                // Two or three alike bars close one above the other: = and ≡.
                if bars.len() == g.len() {
                    let mut ys = bars.clone();
                    ys.sort_by(|a, b| a.y0.total_cmp(&b.y0));
                    if g.len() <= 3 && ys.windows(2).all(|p| p[1].y0 - p[0].y1 < 0.4 * em0 && p[1].y0 > p[0].y1 - 0.5) {
                        if let Some(c) = class_of(if g.len() == 2 { '=' } else { '≡' }) {
                            groups.push((g, vec![(c, 0.02, true)]));
                        }
                    }
                    continue;
                }
                let ids: Vec<usize> = g.iter().map(|&k| keep[k]).collect();
                let (gg, b) = cut_out(&ink, &label, &comps, &ids);
                let f = features(&gg, b);
                let mut c = tm.classify(&f, g.len() as u8, &any);
                // Pieces of one stroke are also judged as one piece.
                let mut strokes: Vec<u32> = g.iter().map(|&k| stroke(k)).collect();
                strokes.sort();
                strokes.dedup();
                if strokes.len() < g.len() {
                    let c1 = tm.classify(&f, strokes.len() as u8, &any);
                    if c1.first().is_some_and(|a| c.first().is_none_or(|b| a.1 < b.1)) {
                        c = c1;
                    }
                }
                if let Some(best) = c.first() {
                    let parts_best: f32 = g.iter().map(|&k| alone[k].first().map(|x| x.1).unwrap_or(1.0)).sum::<f32>() / g.len() as f32;
                    if best.1 < 0.42 && best.1 < parts_best + 0.12 {
                        groups.push((g, c));
                    }
                }
            }
        }
    }
    groups.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.1[0].1.total_cmp(&b.1[0].1)));
    // The letters' size from the pieces read clearly (the typical height misleads when tall
    // signs are many).
    let mut ems: Vec<f32> = (0..n)
        .filter_map(|k| alone[k].first().filter(|b| b.1 < 0.3 && matches!(table[b.0].kind, K::Digit | K::Lower | K::Upper | K::Greek | K::GreekUp)).map(|b| (k, b.0)))
        .filter_map(|(k, c)| {
            let h = tm.height(c);
            (h > 0.3).then(|| comps[keep[k]].bx.h() / h)
        })
        .collect();
    ems.sort_by(f32::total_cmp);
    let em1 = if ems.is_empty() { em0 } else { ems[(ems.len() * 7 / 10).min(ems.len() - 1)] };
    let mut taken = vec![false; n];
    let mut signs = vec![];
    for (g, c) in groups {
        if g.iter().any(|&k| taken[k]) {
            continue;
        }
        for &k in &g {
            taken[k] = true;
        }
        let mut bx = comps[keep[g[0]]].bx;
        for &k in &g[1..] {
            bx = bx.union(&comps[keep[k]].bx);
        }
        signs.push(Sign { bx, class: c[0].0, dist: c[0].1, upright: c[0].2, alts: c, roof: None });
    }
    for k in 0..n {
        if taken[k] {
            continue;
        }
        let c = &alone[k];
        let Some(best) = c.first() else { continue };
        // A lone speck that looks like nothing is noise.
        if best.1 > 0.9 && small(k) && comps[keep[k]].px.len() < 12 {
            continue;
        }
        // Signs that touch, cut apart.
        if roofs[k].is_none() && !barish(k) && best.1 > 0.18 {
            if let Some(parts) = split(&ink, &label, &comps[keep[k]].px, tm, em1, best.1, 0) {
                signs.extend(parts);
                continue;
            }
        }
        signs.push(Sign { bx: comps[keep[k]].bx, class: best.0, dist: best.1, upright: best.2, alts: c.clone(), roof: roofs[k] });
    }
    // The letters' size: from signs whose height in em is known.
    let mut ems: Vec<f32> = signs
        .iter()
        .filter(|s| matches!(table[s.class].kind, K::Digit | K::Lower | K::Upper | K::Greek | K::GreekUp) && s.dist < 0.5)
        .filter_map(|s| {
            let h = tm.height(s.class);
            (h > 0.3).then(|| s.bx.h() / h)
        })
        .collect();
    ems.sort_by(f32::total_cmp);
    let em = if ems.is_empty() { em0 } else { ems[(ems.len() * 7 / 10).min(ems.len() - 1)] };
    // An upright letter alone (letters alone are italic; upright ones make words as «lim») that
    // looks almost as much like a digit is the digit: l and 1, O and 0, θ and 0.
    let letter = |s: &Sign| matches!(table[s.class].kind, K::Lower | K::Upper);
    let digits: Vec<(usize, (usize, f32, bool))> = (0..signs.len())
        .filter(|&i| signs[i].upright && (letter(&signs[i]) || table[signs[i].class].kind == K::Greek))
        .filter(|&i| !signs.iter().enumerate().any(|(j, o)| j != i && letter(o) && (o.bx.y1 - signs[i].bx.y1).abs() < 0.12 * em && (o.bx.x0 - signs[i].bx.x1).max(signs[i].bx.x0 - o.bx.x1) < 0.35 * em))
        .filter_map(|i| {
            let margin = if letter(&signs[i]) { 0.12 } else { 0.06 };
            // An upright o alone is an old-style 0.
            let zero = (table[signs[i].class].ch == 'o').then(|| class_of('0')).flatten().map(|z| (i, (z, signs[i].dist, true)));
            signs[i].alts.iter().find(|a| table[a.0].kind == K::Digit && a.1 < signs[i].dist + margin).map(|a| (i, *a)).or(zero)
        })
        .collect();
    for (i, (class, dist, upright)) in digits {
        (signs[i].class, signs[i].dist, signs[i].upright) = (class, dist, upright);
    }
    Some(Page { signs, em })
}

// ---------------------------------------------------------------------------------------------
// The formula's structure

#[derive(Clone, Debug)]
enum Atom {
    Sign(usize),
    Frac(Vec<Item>, Vec<Item>),
    /// A root: index, body, and whether it still has to take the sign after it (a √ drawn
    /// without a roof).
    Root(Vec<Item>, Vec<Item>, bool),
    /// A big operator with its limits (below, above).
    Big(usize, Vec<Item>, Vec<Item>),
    Fence(Option<usize>, Option<usize>, Vec<Item>),
    Matrix(String, Vec<Vec<Vec<Item>>>),
    /// A function name (\sin, \lim…) and its limit below.
    Word(String, Vec<Item>),
    Accent(&'static str, Vec<Item>),
}

#[derive(Clone, Debug)]
struct Item {
    atom: Atom,
    bx: Bx,
    /// Its baseline and type size (pixels) when its shape tells them (letters, digits…).
    line: Option<(f32, f32)>,
    sub: Vec<Item>,
    sup: Vec<Item>,
    /// A dot raised to the math axis (·) rather than on the line (.).
    raised: bool,
}

impl Item {
    fn new(atom: Atom, bx: Bx) -> Item {
        Item { atom, bx, line: None, sub: vec![], sup: vec![], raised: false }
    }
    /// Whether scripts sit by it as by a letter (from the baseline), not by its box.
    fn char_like(&self) -> bool {
        matches!(self.atom, Atom::Sign(_) | Atom::Word(..)) && self.line.is_some()
    }
}

struct Ctx<'a> {
    signs: &'a [Sign],
    tm: &'a Templates,
}

impl Ctx<'_> {
    fn kind(&self, s: usize) -> K {
        classes()[self.signs[s].class].kind
    }
    fn ch(&self, s: usize) -> char {
        classes()[self.signs[s].class].ch
    }
    /// A sign's baseline and size, when its class tells them.
    fn line_of(&self, s: usize) -> Option<(f32, f32)> {
        let sg = &self.signs[s];
        let k = self.kind(s);
        if !matches!(k, K::Digit | K::Lower | K::Upper | K::Greek | K::GreekUp | K::Ord | K::Open | K::Close | K::Fence) && !matches!(self.ch(s), '!' | '?' | ';') {
            return None;
        }
        let (a, b) = self.tm.metrics[sg.class];
        if a + b < 0.3 {
            return None;
        }
        let em = sg.bx.h() / (a + b);
        Some((sg.bx.y1 - b * em, em))
    }
    /// The type size of a region: from its letters and digits (the larger ones: scripts are
    /// smaller).
    fn em_of(&self, ids: &[usize], fallback: f32) -> f32 {
        let mut ems: Vec<f32> = ids
            .iter()
            .filter(|&&s| matches!(self.kind(s), K::Digit | K::Lower | K::Upper | K::Greek | K::GreekUp) && self.signs[s].dist < 0.55)
            .filter_map(|&s| self.line_of(s).map(|l| l.1))
            .collect();
        if ems.is_empty() {
            return fallback;
        }
        ems.sort_by(f32::total_cmp);
        ems[(ems.len() * 7 / 10).min(ems.len() - 1)]
    }
    fn bx_of(&self, ids: &[usize]) -> Bx {
        let mut b = self.signs[ids[0]].bx;
        for &i in &ids[1..] {
            b = b.union(&self.signs[i].bx);
        }
        b
    }
}

/// The rows of a region: compound signs (fences and matrices, fractions, roots, big operators,
/// words, accents) first, then the signs side by side with their scripts.
fn parse(cx: &Ctx, ids: Vec<usize>, em_hint: f32) -> Vec<Item> {
    if ids.is_empty() {
        return vec![];
    }
    let em = cx.em_of(&ids, em_hint);
    let mut free: Vec<usize> = ids;
    let mut items: Vec<Item> = vec![];
    let sg = |s: usize| &cx.signs[s];
    // Fences first: delimiters taller than a line, paired.
    {
        let mut tall: Vec<usize> = free.iter().copied().filter(|&s| matches!(cx.kind(s), K::Open | K::Close | K::Fence) && sg(s).bx.h() > 1.4 * em).collect();
        tall.sort_by(|a, b| sg(*a).bx.x0.total_cmp(&sg(*b).bx.x0));
        let mut stack: Vec<usize> = vec![];
        let mut pairs: Vec<(Option<usize>, Option<usize>)> = vec![];
        for &d in &tall {
            let k = cx.kind(d);
            let alike = |o: usize| (sg(o).bx.h() / sg(d).bx.h() - 1.0).abs() < 0.3 && sg(o).bx.y_overlap(&sg(d).bx) > 0.6 * sg(d).bx.h();
            let closes = match k {
                K::Close => stack.last().is_some_and(|&o| alike(o)),
                K::Fence => stack.last().is_some_and(|&o| cx.kind(o) == K::Fence && cx.ch(o) == cx.ch(d) && alike(o)),
                _ => false,
            };
            if closes {
                let o = stack.pop();
                pairs.push((o, Some(d)));
            } else if k == K::Close {
                pairs.push((None, Some(d)));
            } else {
                stack.push(d);
            }
        }
        for o in stack {
            pairs.push((Some(o), None));
        }
        // Outer fences first (wider), so inner ones go inside them.
        let span = |p: &(Option<usize>, Option<usize>)| p.1.map(|r| sg(r).bx.x1).unwrap_or(1e9) - p.0.map(|l| sg(l).bx.x0).unwrap_or(-1e9);
        pairs.sort_by(|a, b| span(b).total_cmp(&span(a)));
        for (l, r) in pairs {
            if l.is_some_and(|l| !free.contains(&l)) || r.is_some_and(|r| !free.contains(&r)) {
                continue;
            }
            let lb = l.map(|l| sg(l).bx);
            let rb = r.map(|r| sg(r).bx);
            let (top, bottom) = match (lb, rb) {
                (Some(a), Some(b)) => (a.y0.min(b.y0), a.y1.max(b.y1)),
                (Some(a), None) | (None, Some(a)) => (a.y0, a.y1),
                _ => continue,
            };
            let x0 = lb.map(|b| b.x1).unwrap_or(-1e9);
            let x1 = rb.map(|b| b.x0).unwrap_or(1e9);
            let inside: Vec<usize> = free
                .iter()
                .copied()
                .filter(|&s| Some(s) != l && Some(s) != r && sg(s).bx.cx() > x0 && sg(s).bx.cx() < x1 && sg(s).bx.cy() > top && sg(s).bx.cy() < bottom && sg(s).bx.y0 >= top - 0.2 * em && sg(s).bx.y1 <= bottom + 0.2 * em)
                .collect();
            if inside.is_empty() && (l.is_none() || r.is_none()) {
                continue;
            }
            free.retain(|s| Some(*s) != l && Some(*s) != r && !inside.contains(s));
            let mut bx = lb.or(rb).unwrap_or_default();
            if let Some(b) = rb {
                bx = bx.union(&b);
            }
            let it = fence_or_matrix(cx, l, r, inside, em);
            items.push(Item { bx, ..it });
        }
    }
    // Fraction bars: the widest first, with what is above and below them, centred.
    {
        let mut bars: Vec<usize> = free.iter().copied().filter(|&s| cx.kind(s) == K::Minus).collect();
        bars.sort_by(|a, b| sg(*b).bx.w().total_cmp(&sg(*a).bx.w()));
        for b in bars {
            if !free.contains(&b) {
                continue;
            }
            let bb = sg(b).bx;
            let tol = 0.12 * em + 1.0;
            let within = |s: usize| sg(s).bx.x0 >= bb.x0 - tol && sg(s).bx.x1 <= bb.x1 + tol;
            let pick = |above: bool, free: &Vec<usize>| -> Vec<usize> {
                let mut c: Vec<usize> = free.iter().copied().filter(|&s| s != b && within(s) && if above { sg(s).bx.y1 <= bb.cy() } else { sg(s).bx.y0 >= bb.cy() }).collect();
                // Only what is stacked close to the bar.
                c.sort_by(|p, q| if above { sg(*q).bx.y1.total_cmp(&sg(*p).bx.y1) } else { sg(*p).bx.y0.total_cmp(&sg(*q).bx.y0) });
                let mut out = vec![];
                let mut edge = if above { bb.y0 } else { bb.y1 };
                for s in c {
                    let gap = if above { edge - sg(s).bx.y1 } else { sg(s).bx.y0 - edge };
                    if gap > 0.9 * em {
                        break;
                    }
                    edge = if above { edge.min(sg(s).bx.y0) } else { edge.max(sg(s).bx.y1) };
                    out.push(s);
                }
                out
            };
            let (up, down) = (pick(true, &free), pick(false, &free));
            if up.is_empty() || down.is_empty() {
                continue;
            }
            let (ub, db) = (cx.bx_of(&up), cx.bx_of(&down));
            if (ub.cx() - bb.cx()).abs() > 0.3 * bb.w() + 0.15 * em || (db.cx() - bb.cx()).abs() > 0.3 * bb.w() + 0.15 * em {
                continue;
            }
            free.retain(|s| *s != b && !up.contains(s) && !down.contains(s));
            let bx = bb.union(&ub).union(&db);
            let num = parse(cx, up, em);
            let den = parse(cx, down, em);
            items.push(Item::new(Atom::Frac(num, den), bx));
        }
    }
    // Roots: what is under the roof, and the index on the left arm.
    {
        let mut roots: Vec<usize> = free.iter().copied().filter(|&s| cx.kind(s) == K::Root).collect();
        roots.sort_by(|a, b| (sg(*b).bx.w() * sg(*b).bx.h()).total_cmp(&(sg(*a).bx.w() * sg(*a).bx.h())));
        for r in roots {
            if !free.contains(&r) {
                continue;
            }
            let mut rb = sg(r).bx;
            let mut start = sg(r).roof;
            if start.is_none() {
                // A √ glyph with its roof as a separate bar along its top right.
                let bar = free.iter().copied().filter(|&s| cx.kind(s) == K::Minus && (sg(s).bx.x0 - rb.x1).abs() < 0.3 * em && (sg(s).bx.cy() - rb.y0).abs() < 0.2 * em + sg(s).bx.h()).max_by(|a, b| sg(*a).bx.w().total_cmp(&sg(*b).bx.w()));
                if let Some(bar) = bar {
                    start = Some(rb.x1 - 0.15 * rb.w());
                    rb = rb.union(&sg(bar).bx);
                    free.retain(|s| *s != bar);
                }
            }
            let Some(xv) = start else {
                free.retain(|s| *s != r);
                items.push(Item::new(Atom::Root(vec![], vec![], true), rb));
                continue;
            };
            let body: Vec<usize> = free.iter().copied().filter(|&s| s != r && sg(s).bx.cx() > xv - 0.05 * em && sg(s).bx.cx() < rb.x1 && sg(s).bx.x1 <= rb.x1 + 0.2 * em && sg(s).bx.cy() > rb.y0 && sg(s).bx.y0 >= rb.y0 - 0.1 * em && sg(s).bx.y1 <= rb.y1 + 0.25 * em).collect();
            let index: Vec<usize> = free.iter().copied().filter(|&s| s != r && !body.contains(&s) && sg(s).bx.cx() < xv && sg(s).bx.x1 <= xv + 0.1 * em && sg(s).bx.x0 >= rb.x0 - 1.5 * em && sg(s).bx.y1 <= rb.y0 + 0.62 * rb.h() && sg(s).bx.y1 >= rb.y0 - 0.6 * em && sg(s).bx.h() < 0.62 * rb.h()).collect();
            free.retain(|s| *s != r && !body.contains(s) && !index.contains(s));
            let mut bx = rb;
            for &s in index.iter().chain(body.iter()) {
                bx = bx.union(&sg(s).bx);
            }
            let body_items = parse(cx, body, em);
            let index_items = parse(cx, index, em * 0.5);
            items.push(Item::new(Atom::Root(index_items, body_items, false), bx));
        }
    }
    // Big operators and their limits (above and below; integrals' at their right).
    {
        let mut bigs: Vec<usize> = free
            .iter()
            .copied()
            .filter(|&s| {
                let k = cx.kind(s);
                let ch = cx.ch(s);
                (k == K::Big && (sg(s).bx.h() > 0.95 * em || matches!(ch, '∫' | '∬' | '∭' | '∮'))) || (matches!(ch, 'Σ' | 'Π') && sg(s).bx.h() > 1.15 * em) || (ch == 'f' && sg(s).bx.h() > 1.45 * em)
            })
            .collect();
        bigs.sort_by(|a, b| sg(*b).bx.h().total_cmp(&sg(*a).bx.h()));
        for o in bigs {
            if !free.contains(&o) {
                continue;
            }
            let ob = sg(o).bx;
            let integral = matches!(cx.ch(o), '∫' | '∬' | '∭' | '∮' | 'f');
            let grow = |seed: Vec<usize>, free: &Vec<usize>, ok: &dyn Fn(usize) -> bool| -> Vec<usize> {
                let mut set = seed;
                loop {
                    if set.is_empty() {
                        break;
                    }
                    let b = cx.bx_of(&set);
                    let more: Vec<usize> = free.iter().copied().filter(|&s| s != o && !set.contains(&s) && ok(s) && sg(s).bx.y_overlap(&b) > 0.4 * sg(s).bx.h().min(b.h()) && (sg(s).bx.x0 - b.x1).max(b.x0 - sg(s).bx.x1) < 0.45 * em).collect();
                    if more.is_empty() {
                        break;
                    }
                    set.extend(more);
                }
                set
            };
            let (lo, hi) = if integral {
                let side = |s: usize| sg(s).bx.x0 >= ob.x0 + 0.2 * ob.w() && sg(s).bx.x0 <= ob.x1 + 0.5 * em && sg(s).bx.h() < 0.6 * ob.h();
                let up_ok = |s: usize| sg(s).bx.y1 <= ob.cy() - 0.05 * ob.h() && sg(s).bx.y0 >= ob.y0 - 0.6 * em && sg(s).bx.h() < 0.6 * ob.h();
                let down_ok = |s: usize| sg(s).bx.y0 >= ob.cy() + 0.05 * ob.h() && sg(s).bx.y1 <= ob.y1 + 0.6 * em && sg(s).bx.h() < 0.6 * ob.h();
                let hi0: Vec<usize> = free.iter().copied().filter(|&s| s != o && side(s) && up_ok(s)).collect();
                let lo0: Vec<usize> = free.iter().copied().filter(|&s| s != o && side(s) && down_ok(s)).collect();
                (grow(lo0, &free, &down_ok), grow(hi0, &free, &up_ok))
            } else {
                let col = |s: usize| sg(s).bx.cx() >= ob.x0 - 0.3 * ob.w() && sg(s).bx.cx() <= ob.x1 + 0.3 * ob.w();
                let up_ok = |s: usize| sg(s).bx.y1 <= ob.y0 + 0.08 * ob.h() && ob.y0 - sg(s).bx.y1 < 0.9 * em;
                let down_ok = |s: usize| sg(s).bx.y0 >= ob.y1 - 0.08 * ob.h() && sg(s).bx.y0 - ob.y1 < 0.9 * em;
                let hi0: Vec<usize> = free.iter().copied().filter(|&s| s != o && col(s) && up_ok(s)).collect();
                let lo0: Vec<usize> = free.iter().copied().filter(|&s| s != o && col(s) && down_ok(s)).collect();
                (grow(lo0, &free, &|s| sg(s).bx.y0 >= ob.y1 - 0.08 * ob.h()), grow(hi0, &free, &|s| sg(s).bx.y1 <= ob.y0 + 0.08 * ob.h()))
            };
            free.retain(|s| *s != o && !lo.contains(s) && !hi.contains(s));
            let mut bx = ob;
            for &s in lo.iter().chain(hi.iter()) {
                bx = bx.union(&sg(s).bx);
            }
            let lo_items = parse(cx, lo, em * 0.7);
            let hi_items = parse(cx, hi, em * 0.7);
            let mut it = Item::new(Atom::Big(o, lo_items, hi_items), bx);
            // Scripts after it go by the operator's own height.
            it.bx = Bx { y0: ob.y0, y1: ob.y1, ..bx };
            items.push(it);
        }
    }
    // The rest are signs.
    for &s in &free {
        let mut it = Item::new(Atom::Sign(s), sg(s).bx);
        it.line = cx.line_of(s);
        items.push(it);
    }
    words(cx, &mut items, em);
    accents(cx, &mut items, em);
    walk(cx, items, em)
}

/// A fence's content: a matrix when it is rows and columns, else a row.
fn fence_or_matrix(cx: &Ctx, l: Option<usize>, r: Option<usize>, inside: Vec<usize>, em: f32) -> Item {
    let plain = |inside: Vec<usize>| Item::new(Atom::Fence(l, r, parse(cx, inside, em)), Bx::default());
    if inside.is_empty() {
        return plain(inside);
    }
    // Rows: bands of ink across, apart; a band made of bars only (fraction bars) joins the
    // bands around it.
    let mut order = inside.clone();
    order.sort_by(|a, b| cx.signs[*a].bx.y0.total_cmp(&cx.signs[*b].bx.y0));
    let mut bands: Vec<(f32, f32, Vec<usize>)> = vec![];
    for s in order {
        let b = cx.signs[s].bx;
        match bands.last_mut() {
            Some(last) if b.y0 < last.1 - 0.05 * em => {
                last.1 = last.1.max(b.y1);
                last.2.push(s);
            }
            _ => bands.push((b.y0, b.y1, vec![s])),
        }
    }
    let only_bars = |b: &(f32, f32, Vec<usize>)| b.2.iter().all(|&s| cx.kind(s) == K::Minus);
    let mut rows: Vec<(f32, f32, Vec<usize>)> = vec![];
    let mut i = 0;
    while i < bands.len() {
        if only_bars(&bands[i]) && i + 1 < bands.len() && !rows.is_empty() {
            let more: Vec<usize> = bands[i].2.iter().chain(bands[i + 1].2.iter()).copied().collect();
            let end = bands[i + 1].1;
            if let Some(last) = rows.last_mut() {
                last.1 = end;
                last.2.extend(more);
            }
            i += 2;
            continue;
        }
        rows.push(bands[i].clone());
        i += 1;
    }
    if rows.len() < 2 || rows.windows(2).any(|w| w[1].0 - w[0].1 < 0.15 * em) {
        return plain(inside);
    }
    // Columns: gaps across that every row shares.
    let all = cx.bx_of(&inside);
    let width = (all.w().ceil() as usize).max(1);
    let mut used = vec![false; width + 1];
    for &s in &inside {
        let b = cx.signs[s].bx;
        for x in ((b.x0 - all.x0).max(0.0) as usize)..((b.x1 - all.x0).ceil() as usize).min(width) {
            used[x] = true;
        }
    }
    let mut cuts: Vec<f32> = vec![];
    let mut x = 0;
    while x < width {
        if !used[x] {
            let start = x;
            while x < width && !used[x] {
                x += 1;
            }
            if (x - start) as f32 >= 0.7 * em {
                cuts.push(all.x0 + (start + x) as f32 / 2.0);
            }
        } else {
            x += 1;
        }
    }
    let ncols = cuts.len() + 1;
    let mut cells: Vec<Vec<Vec<Item>>> = vec![];
    for row in &rows {
        let mut parts: Vec<Vec<usize>> = vec![vec![]; ncols];
        for &s in &row.2 {
            let c = cuts.iter().filter(|&&cut| cx.signs[s].bx.cx() > cut).count();
            parts[c].push(s);
        }
        cells.push(parts.into_iter().map(|p| parse(cx, p, em)).collect());
    }
    let env = match (l.map(|s| cx.ch(s)), r.map(|s| cx.ch(s))) {
        (Some('('), _) => "pmatrix",
        (Some('['), _) => "bmatrix",
        (Some('|'), _) => "vmatrix",
        (Some('‖'), _) => "Vmatrix",
        (Some('{'), None) => "cases",
        (Some('{'), _) => "Bmatrix",
        _ => "matrix",
    };
    Item::new(Atom::Matrix(env.to_string(), cells), Bx::default())
}

/// Function names written as words (sin, log, lim…), with the limit under lim, max, min.
fn words(cx: &Ctx, items: &mut Vec<Item>, em: f32) {
    const NAMES: [&str; 28] = ["arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "sin", "cos", "tan", "cot", "sec", "csc", "log", "ln", "exp", "lim", "max", "min", "sup", "inf", "det", "gcd", "deg", "dim", "ker", "arg", "lg", "Pr"];
    items.sort_by(|a, b| a.bx.x0.total_cmp(&b.bx.x0));
    let letter = |it: &Item| -> Option<char> {
        match it.atom {
            Atom::Sign(s) if matches!(cx.kind(s), K::Lower | K::Upper) => Some(cx.ch(s)),
            _ => None,
        }
    };
    let mut i = 0;
    while i < items.len() {
        // A run of letters side by side on one line (what is wholly above or below the line
        // between them, as the limit under lim, does not break it).
        let mut run: Vec<usize> = vec![];
        let mut j = i;
        while j < items.len() {
            let Some(&p) = run.last() else {
                if letter(&items[j]).is_none() {
                    break;
                }
                run.push(j);
                j += 1;
                continue;
            };
            let (a, b): (&Item, &Item) = (&items[p], &items[j]);
            let a_em = a.line.map(|l| l.1).unwrap_or(em);
            if b.bx.x0 - a.bx.x1 > 0.3 * a_em {
                break;
            }
            // A small c, o, s… read as a capital seems of a smaller type.
            let twin = |it: &Item| letter(it).is_some_and(|c| "COSVWXZ".contains(c));
            let (lo, hi) = if twin(a) || twin(b) { (0.55, 1.8) } else { (0.7, 1.43) };
            let same = match (a.line, b.line) {
                (Some(la), Some(lb)) => (la.0 - lb.0).abs() < 0.18 * la.1.max(lb.1) && (lb.1 / la.1) > lo && (lb.1 / la.1) < hi,
                _ => false,
            };
            if letter(b).is_some() && same {
                run.push(j);
            } else if !a.line.is_some_and(|la| b.bx.y0 >= la.0 - 0.1 * la.1 || b.bx.y1 <= la.0 - 0.8 * la.1) {
                break;
            }
            j += 1;
        }
        if run.len() < 2 {
            i += 1;
            continue;
        }
        let text: String = run.iter().filter_map(|&k| letter(&items[k])).collect();
        // Upright c, o, s, x… look the same as capitals: names are matched either way.
        let lower = text.to_ascii_lowercase();
        let mut found = None;
        'look: for start in 0..text.len() {
            for name in NAMES {
                if text[start..].starts_with(name) || lower[start..].starts_with(name) {
                    found = Some((start, name));
                    break 'look;
                }
            }
        }
        let Some((start, name)) = found else {
            i += 1;
            continue;
        };
        let members: Vec<usize> = run[start..start + name.len()].to_vec();
        let mut bx = items[members[0]].bx;
        for &k in &members[1..] {
            bx = bx.union(&items[k].bx);
        }
        let ls: Vec<(f32, f32)> = members.iter().filter_map(|&k| items[k].line).collect();
        let word_line = (!ls.is_empty()).then(|| (ls.iter().map(|l| l.0).sum::<f32>() / ls.len() as f32, ls.iter().map(|l| l.1).sum::<f32>() / ls.len() as f32));
        for &k in members.iter().rev() {
            items.remove(k);
        }
        let mut it = Item::new(Atom::Word(format!("\\{name}"), vec![]), bx);
        it.line = word_line;
        // lim, max, min…: what is right under the word is its limit.
        if matches!(name, "lim" | "max" | "min" | "sup" | "inf") {
            let wem = word_line.map(|l| l.1).unwrap_or(em);
            let under: Vec<usize> = (0..items.len()).filter(|&k| items[k].bx.y0 >= bx.y1 - 0.05 * wem && items[k].bx.y0 - bx.y1 < 0.8 * wem && items[k].bx.cx() > bx.x0 - 0.6 * wem && items[k].bx.cx() < bx.x1 + 0.6 * wem).collect();
            if !under.is_empty() {
                let mut lim = vec![];
                for k in under.iter().rev() {
                    lim.push(items.remove(*k));
                }
                lim.reverse();
                it.atom = Atom::Word(format!("\\{name}"), walk(cx, lim, wem * 0.7));
            }
        }
        let at = items.iter().position(|x| x.bx.x0 > bx.x0).unwrap_or(items.len());
        items.insert(at, it);
        i = at + 1;
    }
}

/// Small signs right over another (a bar, an arrow, a hat, a dot, a tilde): accents.
fn accents(cx: &Ctx, items: &mut Vec<Item>, em: f32) {
    let mut k = 0;
    while k < items.len() {
        let Atom::Sign(s) = items[k].atom else {
            k += 1;
            continue;
        };
        let ch = cx.ch(s);
        let a = items[k].bx;
        let accent = match ch {
            '−' => Some("\\bar"),
            '→' => Some("\\vec"),
            '^' => Some("\\hat"),
            '~' | '∼' => Some("\\tilde"),
            '.' => Some("\\dot"),
            _ => None,
        };
        let Some(mut name) = accent else {
            k += 1;
            continue;
        };
        if a.h() > 0.35 * em {
            k += 1;
            continue;
        }
        // What is under it, close: one sign under its middle, or all under a bar.
        let under: Vec<usize> = (0..items.len())
            .filter(|&j| {
                let b = items[j].bx;
                let close = j != k && b.y0 >= a.cy() && b.y0 - a.y1 < 0.4 * em && !matches!(items[j].atom, Atom::Sign(t) if cx.kind(t) == K::Minus);
                if ch == '−' {
                    close && b.cx() > a.x0 && b.cx() < a.x1
                } else {
                    close && a.cx() > b.x0 - 0.05 * em && a.cx() < b.x1 + 0.05 * em
                }
            })
            .collect();
        if under.is_empty() {
            k += 1;
            continue;
        }
        if ch == '.' && (under.len() != 1 || a.y1 > items[under[0]].bx.y0 + 0.05 * em) {
            k += 1;
            continue;
        }
        if ch == '−' && (under.len() > 1 || a.w() > 1.6 * items[under[0]].bx.w()) {
            name = "\\overline";
        }
        let mut body: Vec<Item> = under.iter().map(|&j| items[j].clone()).collect();
        body.sort_by(|p, q| p.bx.x0.total_cmp(&q.bx.x0));
        let mut bx = a;
        for b in &body {
            bx = bx.union(&b.bx);
        }
        let line = body.iter().find_map(|b| b.line);
        let mut remove: Vec<usize> = under.clone();
        remove.push(k);
        remove.sort();
        for j in remove.iter().rev() {
            items.remove(*j);
        }
        let mut it = Item::new(Atom::Accent(name, walk(cx, body, em)), bx);
        it.line = line;
        items.push(it);
        items.sort_by(|p, q| p.bx.x0.total_cmp(&q.bx.x0));
        k = 0;
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Rel {
    Right,
    Sup,
    Sub,
}

/// Where `n` goes from the item before it, `c`, on a line (baseline, size).
fn relation(cx: &Ctx, c: &Item, n: &Item, line: (f32, f32)) -> Rel {
    let (base, em) = line;
    let axis = base - cx.tm.axis * em;
    let n_small = n.line.map_or(n.bx.h() < 0.62 * em, |l| l.1 < 0.86 * em);
    let accent = matches!(c.atom, Atom::Accent(..));
    if !c.char_like() || accent {
        // A fraction, a fence, a root, a big operator: scripts by its box.
        let h = c.bx.h();
        if n_small && n.bx.y1 <= c.bx.cy() + 0.05 * h && n.bx.cy() < c.bx.y0 + 0.42 * h && n.bx.cy() < axis - 0.2 * em {
            return Rel::Sup;
        }
        if n_small && n.bx.y0 >= c.bx.cy() - 0.05 * h && n.bx.cy() > c.bx.y1 - 0.42 * h && n.bx.cy() > base - 0.1 * em {
            return Rel::Sub;
        }
        return Rel::Right;
    }
    if let (Some((b, e)), true) = (n.line, n.char_like()) {
        let dy = (b - base) / em;
        let r = e / em;
        if dy < -0.22 && (r < 0.9 || dy < -0.42) {
            return Rel::Sup;
        }
        if (dy > 0.09 && r < 0.88) || dy > 0.32 {
            return Rel::Sub;
        }
        return Rel::Right;
    }
    // Only its middle tells: operators, bars, dots, primes.
    if let Atom::Sign(s) = n.atom {
        match cx.kind(s) {
            K::Prime => return Rel::Sup,
            K::Punct if matches!(cx.ch(s), ',' | '.') => {
                return if n.bx.y1 < base - 0.45 * em { Rel::Sup } else { Rel::Right };
            }
            _ => {}
        }
    }
    let d = (n.bx.cy() - axis) / em;
    if d < -0.33 && n_small {
        Rel::Sup
    } else if d > 0.3 && n_small {
        Rel::Sub
    } else {
        Rel::Right
    }
}

/// Signs side by side with their scripts: each goes right on the line, or above or below the
/// one before it.
fn walk(cx: &Ctx, mut items: Vec<Item>, em_hint: f32) -> Vec<Item> {
    if items.is_empty() {
        return items;
    }
    items.sort_by(|a, b| a.bx.x0.total_cmp(&b.bx.x0).then(a.bx.y0.total_cmp(&b.bx.y0)));
    // The main line: from the largest letters.
    let ems: Vec<f32> = items.iter().filter(|i| i.char_like()).filter_map(|i| i.line.map(|l| l.1)).collect();
    let big = ems.iter().copied().fold(0.0f32, f32::max);
    // Only small letters beside tall things (a fence or a fraction and its power): they are
    // scripts, the line goes through the middle of the tall ones.
    let tall: Vec<&Item> = items.iter().filter(|i| !i.char_like() && i.bx.h() >= 0.9 * em_hint).collect();
    let scripts_only = big > 0.0 && big < 0.8 * em_hint && !tall.is_empty();
    let em_main = if big > 0.0 && !scripts_only {
        let mut e: Vec<f32> = ems.iter().copied().filter(|e| *e > 0.78 * big).collect();
        e.sort_by(f32::total_cmp);
        e[e.len() / 2]
    } else {
        em_hint
    };
    let start_line = if scripts_only { None } else { items.iter().find(|i| i.char_like() && i.line.is_some_and(|l| l.1 > 0.8 * em_main)).and_then(|i| i.line) };
    let mut line: (f32, f32) = match start_line {
        Some(l) => l,
        None => {
            let mid: Vec<&Item> = if scripts_only { tall } else { items.iter().collect() };
            let cy = mid.iter().map(|i| i.bx.cy()).sum::<f32>() / mid.len() as f32;
            (cy + cx.tm.axis * em_main, em_main)
        }
    };
    let mut out: Vec<Item> = vec![];
    // Which script of the last item was added to last (true: above).
    let mut open: Option<bool> = None;
    for n in items {
        let Some(c) = out.last_mut() else {
            out.push(n);
            continue;
        };
        // A script goes on while the next sign sits on its line rather than on the main one.
        if let Some(up) = open {
            let list = if up { &c.sup } else { &c.sub };
            if let Some(last) = list.last() {
                let s_em = last.line.map(|l| l.1).unwrap_or(line.1 * 0.7);
                if n.bx.x0 - last.bx.x1 < 0.6 * s_em.max(0.5 * line.1) {
                    let s_line = list.iter().rev().find(|i| i.char_like()).and_then(|i| i.line).unwrap_or((last.bx.cy() + cx.tm.axis * s_em, s_em));
                    let fit = |l: (f32, f32)| -> f32 {
                        match (n.line, n.char_like()) {
                            (Some((b, _)), true) => (b - l.0).abs() / l.1,
                            _ => (n.bx.cy() - (l.0 - cx.tm.axis * l.1)).abs() / l.1,
                        }
                    };
                    if fit(s_line) < fit(line) {
                        if up {
                            c.sup.push(n);
                        } else {
                            c.sub.push(n);
                        }
                        continue;
                    }
                }
            }
        }
        match relation(cx, c, &n, line) {
            Rel::Sup => {
                c.sup.push(n);
                open = Some(true);
            }
            Rel::Sub => {
                c.sub.push(n);
                open = Some(false);
            }
            Rel::Right => {
                open = None;
                if n.char_like() {
                    if let Some((b, e)) = n.line {
                        if e > 0.8 * line.1 && e < 1.3 * line.1 {
                            line = (b, 0.75 * line.1 + 0.25 * e);
                        }
                    }
                }
                let mut n = n;
                if let Atom::Sign(s) = n.atom {
                    if cx.ch(s) == '.' {
                        let axis = line.0 - cx.tm.axis * line.1;
                        n.raised = (n.bx.cy() - axis).abs() < (n.bx.cy() - line.0).abs();
                    }
                }
                out.push(n);
            }
        }
    }
    // Scripts get their own structure; a root drawn without a roof takes the sign after it.
    let mut i = 0;
    while i < out.len() {
        let sub = std::mem::take(&mut out[i].sub);
        let sup = std::mem::take(&mut out[i].sup);
        out[i].sub = walk(cx, sub, line.1 * 0.7);
        out[i].sup = walk(cx, sup, line.1 * 0.7);
        if matches!(out[i].atom, Atom::Root(_, _, true)) && i + 1 < out.len() {
            let next = out.remove(i + 1);
            if let Atom::Root(idx, _, _) = &out[i].atom {
                out[i].atom = Atom::Root(idx.clone(), vec![next], false);
            }
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Writing it out

/// Adds `s` to the LaTeX being written, with a space where a command's name would run on.
fn push_tex(out: &mut String, s: &str) {
    if s.is_empty() {
        return;
    }
    let ends_cmd = {
        let t = out.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        t.len() < out.len() && t.ends_with('\\')
    };
    if ends_cmd && s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.push(' ');
    }
    out.push_str(s);
}

/// A script: one letter or digit bare, anything else in braces.
fn script_tex(body: &str) -> String {
    let b = body.trim();
    if b.chars().count() == 1 && b.chars().all(|c| c.is_ascii_alphanumeric()) {
        b.to_string()
    } else {
        format!("{{{b}}}")
    }
}

/// The LaTeX of a row.
fn tex_row(cx: &Ctx, items: &[Item]) -> String {
    let mut out = String::new();
    for (i, it) in items.iter().enumerate() {
        let prev = i.checked_sub(1).map(|p| &items[p]);
        let next = items.get(i + 1);
        // The thin space before the d of a differential (dx), when the picture shows it.
        if let (Some(p), Some(n), Atom::Sign(s), Some((_, em))) = (prev, next, &it.atom, it.line) {
            let right = p.sub.iter().chain(p.sup.iter()).map(|q| q.bx.x1).fold(p.bx.x1, f32::max);
            if cx.ch(*s) == 'd' && matches!(n.atom, Atom::Sign(t) if matches!(cx.kind(t), K::Lower | K::Greek)) && it.bx.x0 - right > 0.15 * em {
                push_tex(&mut out, "\\,");
                out.push(' ');
            }
        }
        push_tex(&mut out, &tex_item(cx, it, prev, next));
    }
    // Spaces once, none at the ends.
    let mut clean = String::new();
    for c in out.trim().chars() {
        if c == ' ' && clean.ends_with(' ') {
            continue;
        }
        clean.push(c);
    }
    clean.replace("( ", "(").replace(" )", ")")
}

fn digit_item(cx: &Ctx, it: Option<&Item>) -> bool {
    matches!(it.map(|i| &i.atom), Some(Atom::Sign(s)) if cx.kind(*s) == K::Digit)
}

/// One item and its scripts.
fn tex_item(cx: &Ctx, it: &Item, prev: Option<&Item>, next: Option<&Item>) -> String {
    let table = classes();
    let mut s = match &it.atom {
        Atom::Sign(k) => {
            let class = &table[cx.signs[*k].class];
            // A minus or a sign at the start (or after another operator) is not set apart.
            let unary = match prev.map(|p| &p.atom) {
                None => true,
                Some(Atom::Sign(p)) => matches!(cx.kind(*p), K::Bin | K::Rel | K::Open | K::Minus | K::Punct) && !matches!(cx.ch(*p), '!' | '?'),
                _ => false,
            };
            match (class.kind, class.ch) {
                (K::Punct, '.') if it.raised => " \\cdot ".to_string(),
                (K::Punct, ',') if digit_item(cx, prev) && digit_item(cx, next) => "{,}".to_string(),
                (K::Punct, ',' | ';') => format!("{} ", class.tex),
                (K::Minus, _) | (K::Bin, _) if unary => class.tex.clone(),
                (K::Minus, _) | (K::Bin, _) | (K::Rel, _) => format!(" {} ", class.tex),
                (K::Prime, _) => "'".to_string(),
                _ => class.tex.clone(),
            }
        }
        Atom::Frac(n, d) => format!("\\frac{{{}}}{{{}}}", tex_row(cx, n), tex_row(cx, d)),
        Atom::Root(i, b, _) => {
            if i.is_empty() {
                format!("\\sqrt{{{}}}", tex_row(cx, b))
            } else {
                format!("\\sqrt[{}]{{{}}}", tex_row(cx, i), tex_row(cx, b))
            }
        }
        Atom::Big(o, lo, hi) => {
            let mut t = table[cx.signs[*o].class].tex.clone();
            // A tall Σ, Π or f read as a letter: the operator.
            match cx.ch(*o) {
                'Σ' => t = "\\sum".into(),
                'Π' => t = "\\prod".into(),
                'f' => t = "\\int".into(),
                _ => {}
            }
            if !lo.is_empty() {
                t.push_str(&format!("_{}", script_tex(&tex_row(cx, lo))));
            }
            if !hi.is_empty() {
                t.push_str(&format!("^{}", script_tex(&tex_row(cx, hi))));
            }
            t.push(' ');
            t
        }
        Atom::Fence(l, r, body) => {
            let d = |s: &Option<usize>| s.map(|s| table[cx.signs[s].class].tex.clone()).unwrap_or_else(|| ".".into());
            format!("\\left{} {} \\right{}", d(l), tex_row(cx, body), d(r))
        }
        Atom::Matrix(env, rows) => {
            let body: Vec<String> = rows.iter().map(|r| r.iter().map(|c| tex_row(cx, c)).collect::<Vec<_>>().join(" & ")).collect();
            format!("\\begin{{{env}}} {} \\end{{{env}}}", body.join(" \\\\ "))
        }
        Atom::Word(name, lim) => {
            if lim.is_empty() {
                format!("{name} ")
            } else {
                format!("{name}_{} ", script_tex(&tex_row(cx, lim)))
            }
        }
        Atom::Accent(name, body) => format!("{name}{{{}}}", tex_row(cx, body)),
    };
    // Scripts: primes right after the sign, a degree sign as ^{\circ}.
    let trailing = s.len() - s.trim_end().len();
    let tail = s[s.len() - trailing..].to_string();
    s.truncate(s.len() - trailing);
    let mut sup: &[Item] = &it.sup;
    while let Some(Atom::Sign(p)) = sup.first().map(|i| &i.atom) {
        if cx.kind(*p) != K::Prime {
            break;
        }
        s.push('\'');
        sup = &sup[1..];
    }
    if !it.sub.is_empty() {
        s.push_str(&format!("_{}", script_tex(&tex_row(cx, &it.sub))));
    }
    if !sup.is_empty() {
        let degree = matches!(sup, [Item { atom: Atom::Sign(d), .. }] if cx.ch(*d) == '°' || cx.ch(*d) == '∘');
        if degree {
            s.push_str("^{\\circ}");
        } else {
            s.push_str(&format!("^{}", script_tex(&tex_row(cx, sup))));
        }
    }
    s.push_str(&tail);
    s
}

/// Reads a picture as a formula.
fn read_formula(pm: &tiny_skia::Pixmap, tm: &Templates) -> Reading {
    let (_, lum) = colours(pm);
    let mut ink = ink_of(&lum);
    // Small type is read larger (its pieces come apart better).
    let mut zoom = 1.0f32;
    if let Some(t) = typical_height(&ink) {
        if t < 16.0 && ink.w * ink.h < 2_000_000 {
            let k = if t < 9.0 { 3 } else { 2 };
            ink = upscale(&ink, k);
            zoom = k as f32;
        }
    }
    let nothing = || Reading::Nothing("No se encontró ninguna fórmula legible en la imagen.".into());
    let Some(page) = signs_of(&ink, tm, zoom > 1.0) else { return nothing() };
    if page.signs.is_empty() {
        return nothing();
    }
    let unsure = page.signs.iter().filter(|s| s.dist > 0.45).count();
    // A picture of something else (a photo, a drawing): most of its pieces look like no sign.
    if page.signs.len() >= 3 && unsure * 10 > page.signs.len() * 7 {
        return nothing();
    }
    let cx = Ctx { signs: &page.signs, tm };
    let items = parse(&cx, (0..page.signs.len()).collect(), page.em);
    let latex = tex_row(&cx, &items);
    if latex.trim().is_empty() {
        return nothing();
    }
    Reading::Formula { latex, em: (page.em / zoom) as f64, signs: page.signs.len(), unsure }
}

/// The usual height of the ink's pieces (pixels), when it has some.
fn typical_height(ink: &Gray) -> Option<f32> {
    let mask: Vec<bool> = ink.v.iter().map(|v| *v >= INK).collect();
    let (comps, _) = components(&mask, ink.w, ink.h);
    let mut hs: Vec<f32> = comps.iter().filter(|c| c.bx.h() >= 3.0 && c.px.len() >= 4).map(|c| c.bx.h()).collect();
    if hs.is_empty() {
        return None;
    }
    hs.sort_by(f32::total_cmp);
    Some(hs[hs.len() / 2])
}

/// The picture `k` times larger (bilinear).
pub(crate) fn upscale(g: &Gray, k: usize) -> Gray {
    let (w, h) = (g.w * k, g.h * k);
    let mut out = Gray::new(w, h);
    for y in 0..h {
        let sy = ((y as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, (g.h - 1) as f32);
        let (y0, fy) = (sy.floor() as usize, sy - sy.floor());
        let y1 = (y0 + 1).min(g.h - 1);
        for x in 0..w {
            let sx = ((x as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, (g.w - 1) as f32);
            let (x0, fx) = (sx.floor() as usize, sx - sx.floor());
            let x1 = (x0 + 1).min(g.w - 1);
            out.v[y * w + x] = g.at(x0, y0) * (1.0 - fx) * (1.0 - fy) + g.at(x1, y0) * fx * (1.0 - fy) + g.at(x0, y1) * (1.0 - fx) * fy + g.at(x1, y1) * fx * fy;
        }
    }
    out
}

/// Pictures of formulas and graphs made here, to check the reader with (the checks, the tests
/// and the screenshots).
pub(crate) mod samples {
    use super::*;
    use crate::text::FontDb;
    use tiny_skia::{Color, FillRule, Paint, Pixmap, Transform};

    pub(crate) fn system_fonts() -> (Vec<FaceInfo>, FontDb) {
        let faces = crate::text::scan_system();
        let mut db = FontDb::new();
        db.set_faces(faces.clone());
        (faces, db)
    }

    /// A small, steady random source.
    pub(crate) struct Rng(u64);
    impl Rng {
        pub(crate) fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    /// What a picture loses as a JPEG photo of a page: a little blur, noise, 8 × 8 blocks a
    /// shade apart, and the shades rounded.
    pub(crate) fn jpeg_like(pm: &mut Pixmap, seed: u64) {
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let mut rng = Rng(seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let src: Vec<[f32; 3]> = pm.pixels().iter().map(|p| [p.red() as f32, p.green() as f32, p.blue() as f32]).collect();
        let blocks: Vec<f32> = (0..(w / 8 + 1) * (h / 8 + 1)).map(|_| (rng.next() - 0.5) * 8.0).collect();
        let data = pm.data_mut();
        for y in 0..h {
            for x in 0..w {
                let mut c = [0.0f32; 3];
                let mut n = 0.0;
                for (dx, dy, k) in [(0i32, 0i32, 4.0f32), (1, 0, 1.0), (-1, 0, 1.0), (0, 1, 1.0), (0, -1, 1.0)] {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                        continue;
                    }
                    let s = src[yy as usize * w + xx as usize];
                    for i in 0..3 {
                        c[i] += s[i] * k;
                    }
                    n += k;
                }
                let b = blocks[(y / 8) * (w / 8 + 1) + x / 8];
                let noise = (rng.next() + rng.next() - 1.0) * 14.0;
                for i in 0..3 {
                    let v = c[i] / n + b + noise;
                    data[(y * w + x) * 4 + i] = ((v / 6.0).round() * 6.0).clamp(0.0, 255.0) as u8;
                }
                data[(y * w + x) * 4 + 3] = 255;
            }
        }
    }

    /// A formula drawn by the Math mode, `px` pixels per point, black on white.
    pub(crate) fn render_formula(db: &FontDb, src: &str, family: Option<&str>, px: f32) -> Option<Pixmap> {
        let mut f = crate::mathobj::Formula::new(src, 24.0, db);
        if let Some(fam) = family {
            f.family = fam.to_string();
        }
        let b = f.build(db);
        if b.error.is_some() {
            return None;
        }
        let path = crate::render::to_skia_path(&b.path)?;
        let m = 10.0;
        let mut pm = Pixmap::new((b.w as f32 * px + 2.0 * m).ceil() as u32, (b.h as f32 * px + 2.0 * m).ceil() as u32)?;
        pm.fill(Color::WHITE);
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8(0, 0, 0, 255);
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::from_row(px, 0.0, 0.0, px, m, m), None);
        Some(pm)
    }

    /// A graph as the Gráfica tab draws it (plot.rs), `px` pixels per point, its numbers in the
    /// interface's family.
    pub(crate) fn graph_picture(db: &FontDb, p: &crate::plot::Plot, px: f32) -> Option<Pixmap> {
        let prims = crate::plot::build(p);
        let mut pm = Pixmap::new((p.w as f32 * px).ceil() as u32, (p.h as f32 * px).ceil() as u32)?;
        pm.fill(Color::WHITE);
        let tr = Transform::from_scale(px, px);
        let paint = |c: [u8; 4]| {
            let mut pt = Paint { anti_alias: true, ..Default::default() };
            pt.set_color_rgba8(c[0], c[1], c[2], c[3]);
            pt
        };
        for (path, col) in &prims.fills {
            if let Some(sp) = crate::render::to_skia_path(path) {
                pm.fill_path(&sp, &paint(*col), FillRule::Winding, tr, None);
            }
        }
        for (path, col, width, dashed) in &prims.lines {
            if let Some(sp) = crate::render::to_skia_path(path) {
                let mut st = tiny_skia::Stroke { width: *width as f32, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
                if *dashed {
                    st.dash = tiny_skia::StrokeDash::new(vec![4.0, 3.0], 0.0);
                }
                pm.stroke_path(&sp, &paint(*col), &st, tr, None);
            }
        }
        let face = db.face(&crate::text::sans_family(db), "Regular")?;
        for t in &prims.texts {
            let glyphs = face.shape(&t.text);
            let width: f64 = glyphs.iter().map(|g| g.adv).sum::<f64>() * t.size;
            let mut x = match t.align {
                crate::plot::Align::Left => t.at.x,
                crate::plot::Align::Center => t.at.x - width / 2.0,
                crate::plot::Align::Right => t.at.x - width,
            };
            for g in glyphs.iter() {
                if let Some(gp) = face.glyph_path(g.gid) {
                    let s = t.size as f32;
                    let at = tr.pre_concat(Transform::from_row(s, 0.0, 0.0, s, (x + g.dx * t.size) as f32, (t.at.y - g.dy * t.size) as f32));
                    pm.fill_path(&gp, &paint(t.color), FillRule::Winding, at, None);
                }
                x += g.adv * t.size;
            }
        }
        Some(pm)
    }

    /// LaTeX compared loosely: no spaces, one-character scripts without braces.
    pub(crate) fn loose(s: &str) -> String {
        let cs: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
        let mut out = String::new();
        let mut i = 0;
        while i < cs.len() {
            if (cs[i] == '^' || cs[i] == '_') && cs.get(i + 1) == Some(&'{') && cs.get(i + 3) == Some(&'}') && cs[i + 2].is_ascii_alphanumeric() {
                out.push(cs[i]);
                out.push(cs[i + 2]);
                i += 4;
                continue;
            }
            out.push(cs[i]);
            i += 1;
        }
        out
    }

    /// How far a function read is from the one drawn, across the view (share of its height).
    pub(crate) fn gap(expr: &str, truth: &str, x: [f64; 2], y: [f64; 2]) -> f64 {
        let (Ok(e), Ok(t)) = (crate::plot::parse(expr), crate::plot::parse(truth)) else { return f64::INFINITY };
        let mut worst: f64 = 0.0;
        for i in 0..=200 {
            let xv = x[0] + (x[1] - x[0]) * i as f64 / 200.0;
            let tv = crate::plot::eval(&t, xv, 0.0, xv);
            if !tv.is_finite() || tv < y[0] || tv > y[1] {
                continue;
            }
            let v = crate::plot::eval(&e, xv, 0.0, xv);
            worst = worst.max(if v.is_finite() { (v - tv).abs() / (y[1] - y[0]) } else { 1.0 });
        }
        worst
    }

    /// The self-test's checks: formulas drawn by the Math mode (one as a noisy photo) and a
    /// graph drawn by the Gráfica tab, read back.
    pub(crate) fn checks() -> Vec<(String, bool)> {
        let (faces, db) = system_fonts();
        let family = crate::mathobj::default_family(&db);
        let mut out = vec![];
        for (src, px, noise) in [("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", 2.0f32, false), ("\\sum_{i=1}^{n} i^2 = \\frac{n(n + 1)(2n + 1)}{6}", 1.2, true), ("\\int_0^{\\pi} \\sin x \\, dx = 2", 1.5, false)] {
            let got = render_formula(&db, src, None, px)
                .map(|mut pm| {
                    if noise {
                        jpeg_like(&mut pm, 3);
                    }
                    match read(&pm, &faces, &family) {
                        Reading::Formula { latex, .. } => latex,
                        other => format!("{other:?}"),
                    }
                })
                .unwrap_or_default();
            out.push((format!("Math: leer la fórmula de una imagen{} («{got}»)", if noise { " fotografiada" } else { "" }), loose(&got) == loose(src)));
        }
        let f = |e: &str, c: usize| crate::plot::PlotFn { expr: e.into(), color: crate::plot::COLORS[c], ..Default::default() };
        let p = crate::plot::Plot { functions: vec![f("x^2 − 2", 0), f("2sin(x)", 1)], x: [-4.0, 4.0], y: [-3.0, 6.0], ..Default::default() };
        let (desc, ok) = match graph_picture(&db, &p, 2.0).map(|pm| read(&pm, &faces, &family)) {
            Some(Reading::Graph { functions, x, y, .. }) => {
                let near = |truth: &str| functions.iter().any(|(e, _)| gap(e, truth, p.x, p.y) < 0.03);
                let view = (x[0] - p.x[0]).abs() < 0.2 && (x[1] - p.x[1]).abs() < 0.2 && (y[0] - p.y[0]).abs() < 0.2 && (y[1] - p.y[1]).abs() < 0.2;
                (functions.iter().map(|f| f.0.clone()).collect::<Vec<_>>().join("; "), functions.len() == 2 && near("x^2 − 2") && near("2sin(x)") && view)
            }
            other => (format!("{other:?}"), false),
        };
        out.push((format!("Math: leer una gráfica de una imagen (escala, funciones: {desc})"), ok));
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::samples::*;
    use super::*;

    pub(crate) const FORMULAS: [&str; 26] = [
        "x^2 + y^2 = r^2",
        "\\frac{a + b}{c}",
        "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}",
        "\\sum_{i=1}^{n} i^2",
        "\\int_0^1 x^2 dx",
        "e^{i\\pi} + 1 = 0",
        "\\alpha + \\beta = \\gamma",
        "\\sqrt{x + 1}",
        "\\sqrt[3]{8} = 2",
        "a_n = a_1 + (n - 1)d",
        "\\sin^2 x + \\cos^2 x = 1",
        "\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1",
        "f(x) = 3x^2 - 2x + 1",
        "\\left( \\frac{a}{b} \\right)^2",
        "\\Delta y = m \\Delta x",
        "\\frac{\\partial f}{\\partial x}",
        "A = \\pi r^2",
        "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}",
        "a \\neq b",
        "\\prod_{k=1}^{n} k = n!",
        "y = mx + b",
        "E = mc^2",
        "\\frac{1}{2} + \\frac{1}{3} = \\frac{5}{6}",
        "x \\leq 2y",
        "\\theta = 2\\pi",
        "\\log_2 8 = 3",
    ];

    /// Reads each test formula at a size (and with noise, in a family); prints what went
    /// wrong; returns how many were read exactly.
    pub(crate) fn formula_round(faces: &[FaceInfo], db: &FontDb, family: &str, render_family: Option<&str>, px: f32, noise: bool, verbose: bool) -> (usize, usize) {
        let mut ok = 0;
        let mut n = 0;
        for (i, src) in FORMULAS.iter().enumerate() {
            let Some(mut pm) = render_formula(db, src, render_family, px) else { continue };
            if noise {
                jpeg_like(&mut pm, i as u64 + 7);
            }
            n += 1;
            let t = std::time::Instant::now();
            let got = match read(&pm, faces, family) {
                Reading::Formula { latex, .. } => latex,
                other => format!("{other:?}"),
            };
            let dt = t.elapsed().as_millis();
            if loose(&got) == loose(src) {
                ok += 1;
            } else if verbose {
                println!("  ✗ [{px} px/pt{}] {src}  →  {got}   ({dt} ms)", if noise { ", ruido" } else { "" });
            }
        }
        (ok, n)
    }

    #[test]
    #[ignore]
    fn formulas_report() {
        let (faces, db) = system_fonts();
        let family = crate::mathobj::default_family(&db);
        let t = std::time::Instant::now();
        let tm = templates(&faces, &family);
        println!("familia: {family}; {} dibujos de signos en {} ms", tm.list.len(), t.elapsed().as_millis());
        for (px, noise) in [(1.0f32, false), (2.0, false), (0.6, false), (1.5, true), (0.8, true)] {
            let (ok, n) = formula_round(&faces, &db, &family, None, px, noise, true);
            println!("{px} px/pt{}: {ok}/{n}", if noise { " ruido" } else { "" });
        }
        for other in ["Georgia", "Palatino", "Helvetica Neue", "Baskerville", "Charter"] {
            if db.has_family(other) {
                let (ok, n) = formula_round(&faces, &db, &family, Some(other), 1.5, false, true);
                println!("{other} 1.5 px/pt: {ok}/{n}");
            }
        }
    }

    /// The signs found in formulas (FORMULA: sources apart by «;;», each «@px» and «!» for
    /// noise at its end).
    #[test]
    #[ignore]
    fn formula_signs() {
        let (faces, db) = system_fonts();
        let family = crate::mathobj::default_family(&db);
        let tm = templates(&faces, &family);
        let all = std::env::var("FORMULA").unwrap_or_else(|_| "y = mx + b@1".into());
        for (n, one) in all.split(";;").enumerate() {
            let (one, fam) = match one.split_once('#') {
                Some((a, b)) => (a, Some(b.trim())),
                None => (one, None),
            };
            let noise = one.ends_with('!');
            let one = one.trim_end_matches('!');
            let (src, px) = one.rsplit_once('@').map(|(s, p)| (s.trim(), p.parse().unwrap_or(1.0))).unwrap_or((one.trim(), 1.0f32));
            let Some(mut pm) = render_formula(&db, src, fam, px) else { continue };
            if noise {
                jpeg_like(&mut pm, 7);
            }
            let _ = pm.save_png(format!("/tmp/mathocr-signs-{n}.png"));
            let (_, lum) = colours(&pm);
            let mut ink = ink_of(&lum);
            let t = typical_height(&ink).unwrap_or(0.0);
            if t < 16.0 {
                ink = upscale(&ink, if t < 9.0 { 3 } else { 2 });
            }
            let page = signs_of(&ink, &tm, t < 16.0).unwrap();
            println!("— {src} @{px}{}: altura típica {t}, em {}", if noise { " ruido" } else { "" }, page.em);
            for s in &page.signs {
                let alts: Vec<String> = s.alts.iter().take(4).map(|a| format!("{}{} {:.2}", classes()[a.0].ch, if a.2 { "" } else { "ᵢ" }, a.1)).collect();
                println!("{:>6.1} {:>6.1} {:>5.1}×{:<5.1} {}  {}", s.bx.x0, s.bx.y0, s.bx.w(), s.bx.h(), classes()[s.class].ch, alts.join(" | "));
            }
            println!("  →  {:?}", read(&pm, &faces, &family));
        }
    }
}

#[cfg(test)]
mod graph_tests {
    use super::samples::*;
    use super::*;
    use crate::plot::{Plot, PlotFn, COLORS};

    /// (functions drawn, x, y, grid, in black, pixels per point)
    pub(crate) fn cases() -> Vec<(Vec<&'static str>, [f64; 2], [f64; 2], bool, bool, f32)> {
        vec![
            (vec!["x^2 − 2"], [-4.0, 4.0], [-3.0, 6.0], true, false, 2.0),
            (vec!["2sin(x)"], [-6.0, 6.0], [-3.0, 3.0], false, true, 2.0),
            (vec!["0,5x + 1"], [-6.0, 6.0], [-4.0, 4.0], true, false, 1.5),
            (vec!["e^(0,5x)"], [-4.0, 4.0], [-1.0, 8.0], true, false, 2.0),
            (vec!["ln(x)"], [0.0, 8.0], [-3.0, 3.0], false, false, 2.0),
            (vec!["√x"], [-1.0, 9.0], [-1.0, 4.0], true, true, 2.0),
            (vec!["x^3 − 3x"], [-3.0, 3.0], [-4.0, 4.0], false, true, 1.0),
            (vec!["3/x"], [-6.0, 6.0], [-6.0, 6.0], true, false, 2.0),
            (vec!["cos(2x) + 1"], [-4.0, 4.0], [-1.0, 3.0], true, false, 2.0),
            (vec!["x^2", "2x + 1"], [-4.0, 4.0], [-2.0, 10.0], true, false, 2.0),
            (vec!["−0,5x^2 + 3"], [-5.0, 5.0], [-6.0, 4.0], false, true, 1.5),
        ]
    }

    #[test]
    #[ignore]
    fn graphs_report() {
        let (faces, db) = system_fonts();
        let family = crate::mathobj::default_family(&db);
        let mut good = 0;
        let all = cases();
        for (k, (fns, x, y, grid, black, px)) in all.iter().enumerate() {
            let functions = fns.iter().enumerate().map(|(i, e)| PlotFn { expr: e.to_string(), color: if *black { [0x1D, 0x1D, 0x1F, 255] } else { COLORS[i % 6] }, ..Default::default() }).collect();
            let p = Plot { functions, x: *x, y: *y, grid: *grid, ..Default::default() };
            let Some(mut pm) = graph_picture(&db, &p, *px) else { continue };
            if k % 3 == 2 {
                jpeg_like(&mut pm, k as u64 + 3);
            }
            if std::env::var("PLOTREAD_DEBUG").is_ok() {
                let _ = pm.save_png(format!("/tmp/plotread-{k}.png"));
            }
            let t = std::time::Instant::now();
            let r = read(&pm, &faces, &family);
            let dt = t.elapsed().as_millis();
            match r {
                Reading::Graph { functions, x: rx, y: ry, grid: g, note, .. } => {
                    let mut ok = functions.len() == fns.len() && g == *grid;
                    let mut gaps = vec![];
                    for f in fns {
                        let best = functions.iter().map(|(e, _)| gap(e, f, *x, *y)).fold(f64::INFINITY, f64::min);
                        gaps.push(format!("{:.3}", best));
                        ok &= best < 0.03;
                    }
                    let view = (rx[0] - x[0]).abs().max((rx[1] - x[1]).abs()) / (x[1] - x[0]) + (ry[0] - y[0]).abs().max((ry[1] - y[1]).abs()) / (y[1] - y[0]);
                    ok &= view < 0.05;
                    if ok {
                        good += 1;
                    }
                    println!("{} {fns:?} → {:?}  vista x {rx:.2?} y {ry:.2?} rejilla {g}  huecos {gaps:?} {note:?} ({dt} ms)", if ok { "✓" } else { "✗" }, functions.iter().map(|f| f.0.clone()).collect::<Vec<_>>());
                }
                other => println!("✗ {fns:?} → {other:?} ({dt} ms)"),
            }
        }
        println!("gráficas: {good}/{}", all.len());
    }
}
