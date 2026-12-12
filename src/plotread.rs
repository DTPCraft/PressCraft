//! Reading a graph in a picture (Math mode, «Leer una imagen»), on this computer: the long
//! straight lines are its axes, its grid and its frame; the numbers by the axes (read like a
//! formula's signs) give its scale; what else is drawn across it, by colour, are its curves,
//! followed column by column and fitted with the usual functions (polynomials, sines,
//! exponentials, logarithms, roots, 1/x): the simplest that fits, its numbers rounded where that
//! changes nothing that shows.

use crate::mathocr::{classes, colours, components, cut_out, features, ink_of, is_bar, Bx, Comp, Gray, Reading, Templates, K};
use std::f64::consts::PI;

/// A long straight line of the picture: an axis, a grid line or the frame.
#[derive(Clone, Debug)]
struct Line {
    /// Its middle across (y of a horizontal line, x of a vertical one) and the band it covers.
    at: f32,
    lo: usize,
    hi: usize,
    /// Where it starts and ends along it (pixels, inclusive).
    from: usize,
    to: usize,
    /// How dark it is (0 … 1) and its colour.
    ink: f32,
    rgb: [f32; 3],
    /// The stretch between its first and last inked pixels (pixels) and the share of it that
    /// is inked: a drawn line is solid, a row of type blurred into a line is not.
    core: f32,
    solid: f32,
}

impl Line {
    fn len(&self) -> f32 {
        (self.to + 1 - self.from) as f32
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The long straight lines one way: rows (or columns) with a long stretch of ink, gaps of a
/// few pixels allowed (dashed lines), a few pixels thick at most.
fn find_lines(drawn: &[bool], ink: &Gray, rgb: &[[f32; 3]], horizontal: bool) -> Vec<Line> {
    let (w, h) = (ink.w, ink.h);
    let (n_out, n_in) = if horizontal { (h, w) } else { (w, h) };
    let idx = |o: usize, i: usize| if horizontal { o * w + i } else { i * w + o };
    let min_len = ((n_in as f32 * 0.3) as usize).max(12);
    let mut runs: Vec<Option<(usize, usize)>> = vec![None; n_out];
    for (o, run) in runs.iter_mut().enumerate() {
        let mut best: Option<(usize, usize)> = None;
        let mut cur: Option<(usize, usize, usize)> = None;
        let close = |c: Option<(usize, usize, usize)>, best: &mut Option<(usize, usize)>| {
            if let Some((s, e, n)) = c {
                let len = e + 1 - s;
                if len >= min_len && n * 2 >= len && best.is_none_or(|b| b.1 - b.0 < e - s) {
                    *best = Some((s, e));
                }
            }
        };
        for i in 0..n_in {
            if !drawn[idx(o, i)] {
                continue;
            }
            cur = match cur {
                Some((s, e, n)) if i - e <= 5 => Some((s, i, n + 1)),
                c => {
                    close(c, &mut best);
                    Some((i, i, 1))
                }
            };
        }
        close(cur, &mut best);
        *run = best;
    }
    let thick = (n_out / 50).max(6);
    let mut out = vec![];
    let mut o = 0;
    while o < n_out {
        let Some(first) = runs[o] else {
            o += 1;
            continue;
        };
        let (lo, mut hi) = (o, o);
        let (mut from, mut to) = first;
        while hi + 1 < n_out {
            match runs[hi + 1] {
                Some((s, e)) if s <= to && e >= from => {
                    hi += 1;
                    from = from.min(s);
                    to = to.max(e);
                }
                _ => break,
            }
        }
        o = hi + 1;
        if hi + 1 - lo > thick {
            continue;
        }
        let (mut sw, mut sat) = (0.0f32, 0.0f32);
        // Its colour and darkness: those of its darkest row along it, the middle value (type or
        // curves drawn across it change nothing).
        let mut rows: Vec<(f32, Vec<f32>, [Vec<f32>; 3])> = vec![];
        for oo in lo..=hi {
            let (mut v, mut c) = (vec![], [vec![], vec![], vec![]]);
            for i in from..=to {
                let p = idx(oo, i);
                if drawn[p] {
                    sw += ink.v[p];
                    sat += ink.v[p] * oo as f32;
                    v.push(ink.v[p]);
                    for k in 0..3 {
                        c[k].push(rgb[p][k]);
                    }
                }
            }
            if !v.is_empty() {
                let sum: f32 = v.iter().sum();
                rows.push((sum, v, c));
            }
        }
        let Some((_, mut v, mut c)) = rows.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
        let mid = |s: &mut Vec<f32>| {
            s.sort_by(f32::total_cmp);
            s[s.len() / 2]
        };
        let rgbm = [mid(&mut c[0]), mid(&mut c[1]), mid(&mut c[2])];
        let across: Vec<f32> = (from..=to).map(|i| (lo..=hi).map(|oo| ink.v[idx(oo, i)]).fold(0.0, f32::max)).collect();
        let mut sorted = across.clone();
        sorted.sort_by(f32::total_cmp);
        let peak = sorted[sorted.len() * 4 / 5].max(0.02);
        let on: Vec<usize> = (0..across.len()).filter(|&i| across[i] >= 0.5 * peak).collect();
        let (core, solid) = match (on.first(), on.last()) {
            (Some(a), Some(b)) => ((b + 1 - a) as f32, on.len() as f32 / (b + 1 - a) as f32),
            _ => (0.0, 0.0),
        };
        out.push(Line { at: if sw > 0.0 { sat / sw + 0.5 } else { (lo + hi) as f32 / 2.0 + 0.5 }, lo, hi, from, to, ink: mid(&mut v), rgb: rgbm, core, solid });
    }
    out
}

/// The numbers of a picture's labels (value, box), read from pieces that look like type.
fn numbers(ink: &Gray, label: &[u32], comps: &[Comp], text: &[usize], tm: &Templates) -> Vec<(f64, Bx)> {
    let table = classes();
    let keep = |c: usize| table[c].kind == K::Digit || matches!(table[c].ch, 'π' | '/');
    let mut order: Vec<usize> = text.to_vec();
    order.sort_by(|a, b| comps[*a].bx.x0.total_cmp(&comps[*b].bx.x0));
    // Words: pieces side by side on one line.
    let mut words: Vec<Vec<usize>> = vec![];
    for &c in &order {
        let b = comps[c].bx;
        let joined = words.iter_mut().rev().take(6).find(|wd| {
            let wb = wd.iter().fold(comps[wd[0]].bx, |a, &k| a.union(&comps[k].bx));
            let hh = wb.h().max(b.h());
            let tiny = b.h() <= 0.45 * wb.h() || wb.h() <= 0.45 * b.h();
            let along = b.x0 - wb.x1 <= 0.55 * hh + 1.0 && b.x0 >= wb.x0;
            let across = if tiny { b.cy() >= wb.y0 - 0.25 * hh && b.cy() <= wb.y1 + 0.25 * hh } else { b.y_overlap(&wb) >= 0.5 * b.h().min(wb.h()) };
            along && across
        });
        match joined {
            Some(wd) => wd.push(c),
            None => words.push(vec![c]),
        }
    }
    let mut out = vec![];
    for wd in words {
        let wb = wd.iter().fold(comps[wd[0]].bx, |a, &k| a.union(&comps[k].bx));
        let tall = wd.iter().map(|&k| comps[k].bx.h()).fold(0.0f32, f32::max);
        if tall < 4.0 {
            continue;
        }
        let mut s = String::new();
        let mut ok = true;
        for &k in &wd {
            let b = comps[k].bx;
            // A point or a comma: narrow, from below the digits' middle down.
            if b.w() <= 0.4 * tall && b.h() <= 0.6 * tall && b.y0 >= wb.y0 + 0.5 * tall {
                s.push('.');
                continue;
            }
            // A minus: a short bar at mid-height.
            if b.w().max(b.h()) <= 0.32 * tall || (is_bar(&comps[k]) && b.h() <= 0.3 * tall) {
                if b.w() >= 1.5 * b.h() {
                    s.push('-');
                } else {
                    ok = false;
                }
                continue;
            }
            let (g, gb) = cut_out(ink, label, comps, &[k]);
            let c = tm.classify(&features(&g, gb), 1, &keep);
            match c.first() {
                Some(&(class, d, _)) if d < 0.55 => s.push(table[class].ch),
                _ => ok = false,
            }
        }
        if !ok {
            continue;
        }
        if let Some(v) = number_of(&s) {
            out.push((v, wb));
        }
    }
    out
}

/// A label's value: −2, 0.5, π, 2π, π/2, 3π/2.
fn number_of(s: &str) -> Option<f64> {
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    if s.is_empty() || s.matches('.').count() > 1 || s.starts_with('.') && s.len() == 1 {
        return None;
    }
    let (top, den) = match s.split_once('/') {
        Some((a, b)) => (a, Some(b.parse::<f64>().ok().filter(|d| *d > 0.0)?)),
        None => (s, None),
    };
    let v = if let Some(k) = top.strip_suffix('π') {
        if k.contains('π') {
            return None;
        }
        (if k.is_empty() { 1.0 } else { k.parse::<f64>().ok()? }) * PI
    } else {
        if top.contains('π') || top.ends_with('.') {
            return None;
        }
        top.parse::<f64>().ok()?
    };
    let v = v / den.unwrap_or(1.0);
    Some(if neg { -v } else { v })
}

/// How a picture's pixels map to a graph's values along one axis: value = a + b · pixel.
#[derive(Clone, Copy, Debug)]
struct Scale {
    a: f64,
    b: f64,
    /// How many labels agree with it.
    n: usize,
}

/// The scale the labels in a row (`across`: their x) or a column give: the one most of them
/// agree with (values grow right, or up).
fn scale_of(nums: &[(f64, Bx)], across: bool) -> Option<Scale> {
    let pos = |b: &Bx| if across { b.cx() as f64 } else { b.cy() as f64 };
    let mut best: Option<(Scale, f64)> = None;
    // Labels in one row (or one column) only.
    let line = |b: &Bx| if across { b.cy() } else { b.x1 };
    for i in 0..nums.len() {
        for j in i + 1..nums.len() {
            let (vi, bi) = nums[i];
            let (vj, bj) = nums[j];
            let hh = bi.h().max(bj.h());
            if (line(&bi) - line(&bj)).abs() > 0.6 * hh + 1.0 || (vi - vj).abs() < 1e-12 {
                continue;
            }
            let (pi, pj) = (pos(&bi), pos(&bj));
            if (pi - pj).abs() < 3.0 {
                continue;
            }
            let b = (vj - vi) / (pj - pi);
            if (across && b <= 0.0) || (!across && b >= 0.0) {
                continue;
            }
            let a = vi - b * pi;
            let tol = 0.35 * hh as f64 + 2.0;
            let mut n = 0;
            let mut err = 0.0;
            let mut fit: Vec<(f64, f64)> = vec![];
            for (v, bx) in nums {
                if (line(bx) - line(&bi)).abs() > 0.6 * hh + 1.0 {
                    continue;
                }
                let at = (v - a) / b;
                let e = (at - pos(bx)).abs();
                if e <= tol {
                    n += 1;
                    err += e;
                    fit.push((pos(bx), *v));
                }
            }
            if n < 2 {
                continue;
            }
            // Least squares over the labels that agree.
            let m = fit.len() as f64;
            let (sx, sy) = (fit.iter().map(|p| p.0).sum::<f64>() / m, fit.iter().map(|p| p.1).sum::<f64>() / m);
            let sxx: f64 = fit.iter().map(|p| (p.0 - sx).powi(2)).sum();
            let sxy: f64 = fit.iter().map(|p| (p.0 - sx) * (p.1 - sy)).sum();
            let (a2, b2) = if sxx > 1e-9 { let b2 = sxy / sxx; (sy - b2 * sx, b2) } else { (a, b) };
            let better = match &best {
                None => true,
                Some((s, e)) => n > s.n || (n == s.n && err < *e),
            };
            if better {
                best = Some((Scale { a: a2, b: b2, n }, err));
            }
        }
    }
    best.map(|b| b.0)
}

/// Reads a picture as a graph; None when it has no axes (or nothing drawn along them).
/// A graph read in a picture, and whether its scale came from numbers read by its axes.
pub(crate) fn read_graph(pm: &tiny_skia::Pixmap, tm: &Templates) -> Option<(Reading, bool)> {
    let (rgb, lum) = colours(pm);
    let ink = ink_of(&lum);
    let (w, h) = (ink.w, ink.h);
    if w < 40 || h < 40 {
        return None;
    }
    // The paper's colour, and how colourful each pixel is.
    let paper = {
        let step = (w * h / 5000).max(1);
        let mut s: Vec<[f32; 3]> = rgb.iter().step_by(step).copied().collect();
        let mut m = [0.0f32; 3];
        for c in 0..3 {
            s.sort_by(|a, b| a[c].total_cmp(&b[c]));
            m[c] = s[s.len() / 2][c];
        }
        m
    };
    let chroma: Vec<f32> = rgb.iter().map(|c| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])).collect();
    let coloured = |i: usize, c: f32, d: f32| chroma[i] >= c && dist3(rgb[i], paper) >= d;
    // What is drawn along each way: the ink over a few pixels that way, above what the paper
    // itself shows (the grain of a photo or a JPEG evens out, a faint grid line does not).
    let along = |horizontal: bool| -> Vec<bool> {
        let (n_out, n_in) = if horizontal { (h, w) } else { (w, h) };
        let idx = |o: usize, i: usize| if horizontal { o * w + i } else { i * w + o };
        let mut m = vec![0.0f32; w * h];
        let mut pre = vec![0.0f32; n_in + 1];
        for o in 0..n_out {
            for i in 0..n_in {
                pre[i + 1] = pre[i] + ink.v[idx(o, i)];
            }
            for i in 0..n_in {
                let (a, b) = (i.saturating_sub(3), (i + 4).min(n_in));
                m[idx(o, i)] = (pre[b] - pre[a]) / (b - a) as f32;
            }
        }
        let step = (w * h / 20000).max(1);
        let mut s: Vec<f32> = m.iter().step_by(step).copied().filter(|v| *v < 0.3).collect();
        s.sort_by(f32::total_cmp);
        let grain = s.get(s.len() * 9 / 10).copied().unwrap_or(0.0);
        let level = 0.045f32.max(grain + 0.03);
        (0..w * h).map(|i| m[i] >= level || coloured(i, 0.08, 0.08)).collect()
    };
    let hl: Vec<Line> = find_lines(&along(true), &ink, &rgb, true).into_iter().filter(|l| l.solid >= 0.4).collect();
    let vl: Vec<Line> = find_lines(&along(false), &ink, &rgb, false).into_iter().filter(|l| l.solid >= 0.4).collect();
    // The axes: the darkest long lines one each way that meet.
    let mut axes: Option<(usize, usize, f32)> = None;
    for (i, a) in hl.iter().enumerate() {
        for (j, b) in vl.iter().enumerate() {
            let meet = b.at >= a.from as f32 - 4.0 && b.at <= a.to as f32 + 5.0 && a.at >= b.from as f32 - 4.0 && a.at <= b.to as f32 + 5.0;
            if !meet || a.core < 0.35 * w as f32 || b.core < 0.35 * h as f32 || a.solid < 0.8 || b.solid < 0.8 {
                continue;
            }
            // Curves in colour are not axes.
            if chroma_of(a.rgb) > 0.3 || chroma_of(b.rgb) > 0.3 {
                continue;
            }
            let score = a.ink * a.len() / w as f32 + b.ink * b.len() / h as f32;
            if axes.is_none_or(|x| score > x.2) {
                axes = Some((i, j, score));
            }
        }
    }
    let (ah, av, _) = axes?;
    let (xa, ya) = (hl[ah].clone(), vl[av].clone());
    let dark = xa.ink.max(ya.ink);
    // The other lines: the frame (as dark as the axes) or the grid (lighter, or many).
    let others = hl.len() + vl.len() - 2;
    let light = hl.iter().chain(vl.iter()).filter(|l| l.ink < 0.6 * dark).count();
    let grid = light >= 2 || others >= 4;
    // The graph's box: what its lines span.
    let long_h: Vec<&Line> = hl.iter().filter(|l| l.len() >= 0.6 * xa.len()).collect();
    let long_v: Vec<&Line> = vl.iter().filter(|l| l.len() >= 0.6 * ya.len()).collect();
    let left = long_h.iter().map(|l| l.from).min().unwrap_or(xa.from).min(long_v.iter().map(|l| l.lo).min().unwrap_or(w));
    let right = long_h.iter().map(|l| l.to).max().unwrap_or(xa.to).max(long_v.iter().map(|l| l.hi).max().unwrap_or(0));
    let top = long_v.iter().map(|l| l.from).min().unwrap_or(ya.from).min(long_h.iter().map(|l| l.lo).min().unwrap_or(h));
    let bottom = long_v.iter().map(|l| l.to).max().unwrap_or(ya.to).max(long_h.iter().map(|l| l.hi).max().unwrap_or(0));
    if right <= left + 20 || bottom <= top + 20 {
        return None;
    }
    // What is drawn firmly: the curves, the type and the axes; the lines are taken out (where
    // a curve of another colour crosses one, the curve stays).
    let mut strong: Vec<bool> = (0..w * h).map(|i| ink.v[i] >= 0.3 || coloured(i, 0.18, 0.2)).collect();
    let mut on_line = vec![false; w * h];
    for (horizontal, list) in [(true, &hl), (false, &vl)] {
        for l in list.iter() {
            for o in l.lo.saturating_sub(1)..=(l.hi + 1).min(if horizontal { h - 1 } else { w - 1 }) {
                for i in l.from..=l.to {
                    let p = if horizontal { o * w + i } else { i * w + o };
                    // Its soft edges too (a grey no darker than it).
                    if dist3(rgb[p], l.rgb) < 0.3 || (ink.v[p] <= l.ink + 0.1 && chroma[p] < 0.25) {
                        // Ticks sit on the dark lines (axes, frame), not on a light grid.
                        if strong[p] && l.ink >= 0.6 * dark {
                            on_line[p] = true;
                        }
                        strong[p] = false;
                    }
                }
            }
        }
    }
    let (comps, label) = components(&strong, w, h);
    // Ticks and arrowheads: small pieces touching an axis.
    let tick_max = (0.04 * w.max(h) as f32).max(10.0);
    let touches = |c: &Comp| -> bool {
        c.px.iter().any(|&p| {
            let (x, y) = (p as usize % w, p as usize / w);
            (y.saturating_sub(1)..=(y + 1).min(h - 1)).any(|yy| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|xx| on_line[yy * w + xx]))
        })
    };
    let mut tick = vec![false; comps.len()];
    let mut text: Vec<usize> = vec![];
    let mut curve: Vec<usize> = vec![];
    let big_text = (0.09 * h.max(w) as f32).max(10.0).min(60.0);
    for (i, c) in comps.iter().enumerate() {
        let (cw, ch) = (c.bx.w(), c.bx.h());
        if c.px.len() < 2 {
            continue;
        }
        if cw.max(ch) <= tick_max && touches(c) {
            tick[i] = true;
            continue;
        }
        let compact = ch <= big_text && cw <= big_text * 1.2 && (cw <= 2.2 * ch + 2.0 || ch <= 3.0 && cw <= big_text * 0.6);
        let colourful = {
            let n = c.px.len().min(400);
            c.px.iter().take(n).filter(|&&p| chroma[p as usize] >= 0.25).count() * 3 > n
        };
        if compact && !colourful {
            text.push(i);
        } else if cw.max(ch) >= 4.0 {
            curve.push(i);
        }
    }
    // Axes are long beside the type (a tall stroke of a formula is not).
    let mut heights: Vec<f32> = text.iter().map(|&i| comps[i].bx.h()).filter(|v| *v >= 4.0).collect();
    heights.sort_by(f32::total_cmp);
    if let Some(&th) = heights.get(heights.len() / 2) {
        if xa.core < 3.5 * th || ya.core < 3.5 * th {
            return None;
        }
    }
    // The scale, from the labels.
    let nums = numbers(&ink, &label, &comps, &text, tm);
    let mut note: Vec<String> = vec![];
    let sx = scale_of(&nums, true);
    let sy = scale_of(&nums, false);
    let scaled = sx.is_some() || sy.is_some();
    // The step between the ticks along each axis (pixels), for an exact scale or when its
    // numbers can't be read.
    let tick_step = |horizontal: bool| -> Option<f64> {
        let mut at: Vec<f32> = comps.iter().enumerate().filter(|(i, c)| tick[*i] && if horizontal { (c.bx.cy() - xa.at).abs() < 8.0 && c.bx.w() <= c.bx.h() + 1.0 } else { (c.bx.cx() - ya.at).abs() < 8.0 && c.bx.h() <= c.bx.w() + 1.0 }).map(|(_, c)| if horizontal { c.bx.cx() } else { c.bx.cy() }).collect();
        at.sort_by(f32::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 3.0);
        if at.len() < 3 {
            return None;
        }
        let mut d: Vec<f32> = at.windows(2).map(|p| p[1] - p[0]).collect();
        d.sort_by(f32::total_cmp);
        let m = d[d.len() / 2];
        if !(m > 4.0 && d.iter().filter(|v| (*v - m).abs() < 0.15 * m).count() * 2 >= d.len()) {
            return None;
        }
        // The step over all of them (each a whole number of steps from the first), finer than
        // one gap.
        let m = m as f64;
        let on = |p0: f64| -> Vec<(f64, f64)> { at.iter().map(|&p| (((p as f64 - p0) / m).round(), p as f64)).filter(|(k, p)| (p0 + k * m - p).abs() < 0.04 * m + 1.0).collect() };
        let pts = at.iter().map(|&p| on(p as f64)).max_by_key(|v| v.len()).unwrap_or_default();
        if pts.len() < 3 {
            return Some(m);
        }
        let n = pts.len() as f64;
        let (mk, mp) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
        let kk: f64 = pts.iter().map(|p| (p.0 - mk).powi(2)).sum();
        let kp: f64 = pts.iter().map(|p| (p.0 - mk) * (p.1 - mp)).sum();
        Some(if kk > 0.5 { kp / kk } else { m })
    };
    // A graph shows its scale somehow: numbers, ticks or a grid both ways (a formula's fraction
    // bar and a stroke that meet it are no axes).
    let light_ways = [&hl, &vl].map(|l| l.iter().filter(|l| l.ink < 0.6 * dark).count());
    if sx.is_none() && sy.is_none() && tick_step(true).is_none() && tick_step(false).is_none() && light_ways.iter().any(|n| *n < 2) {
        return None;
    }
    let (ox, oy) = (ya.at as f64, xa.at as f64);
    let guess = |step: Option<f64>, other: Option<f64>, span: f64| step.or(other).unwrap_or(span / 12.0);
    let (sx, sy) = match (sx, sy) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => {
            note.push("No se leyeron los números del eje vertical: su escala se supuso igual a la del horizontal.".into());
            let b = -a.b;
            (a, Scale { a: -b * oy, b, n: 0 })
        }
        (None, Some(b)) => {
            note.push("No se leyeron los números del eje horizontal: su escala se supuso igual a la del vertical.".into());
            let a = -b.b;
            (Scale { a: -a * ox, b: a, n: 0 }, b)
        }
        (None, None) => {
            note.push("No se leyeron los números de los ejes: la escala es aproximada.".into());
            let px = guess(tick_step(true), tick_step(false), (right - left) as f64);
            let py = guess(tick_step(false), tick_step(true), (right - left) as f64);
            (Scale { a: -ox / px, b: 1.0 / px, n: 0 }, Scale { a: oy / py, b: -1.0 / py, n: 0 })
        }
    };
    // Exact where the drawing allows: the ticks a round number of units apart, and 0 where the
    // other axis crosses (the labels' own middles are a pixel off now and then).
    let refine = |mut s: Scale, horizontal: bool, other: f64, mid: f64| -> Scale {
        if s.n == 0 {
            return s;
        }
        if let Some(m) = tick_step(horizontal) {
            let step = s.b.abs() * m;
            let e = 10f64.powf(step.log10().floor());
            if let Some(nice) = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|k| k * e).find(|v| (v / step - 1.0).abs() < 0.03) {
                let b = nice / m * s.b.signum();
                s.a += (s.b - b) * mid;
                s.b = b;
            }
        }
        let zero = s.a + s.b * other;
        if (zero / s.b).abs() < 4.0 {
            s.a = -s.b * other;
        }
        s
    };
    let sx = refine(sx, true, ox, (left + right) as f64 / 2.0);
    let sy = refine(sy, false, oy, (top + bottom) as f64 / 2.0);
    let to_x = |px: f64| sx.a + sx.b * px;
    let to_y = |py: f64| sy.a + sy.b * py;
    let view_x = [to_x(left as f64), to_x(right as f64 + 1.0)];
    let view_y = [to_y(bottom as f64 + 1.0), to_y(top as f64)];
    if !(view_x[1] > view_x[0] && view_y[1] > view_y[0]) || !view_x.iter().chain(view_y.iter()).all(|v| v.is_finite()) {
        return None;
    }
    // The curves: their pieces by colour, followed column by column.
    let mut groups: Vec<([f32; 3], Vec<usize>)> = vec![];
    let mut by_size = curve.clone();
    by_size.sort_by(|a, b| comps[*b].px.len().cmp(&comps[*a].px.len()));
    for c in by_size {
        let col = core_colour(&comps[c], &ink, &rgb);
        let darkish = chroma_of(col) < 0.15 && lum_of(col) < 0.45;
        match groups.iter_mut().find(|g| if darkish { chroma_of(g.0) < 0.15 && lum_of(g.0) < 0.45 } else { dist3(g.0, col) < 0.22 }) {
            Some(g) => g.1.push(c),
            None => groups.push((col, vec![c])),
        }
    }
    let plot_h = (bottom + 1 - top) as f64;
    let px_y = plot_h / (view_y[1] - view_y[0]);
    let mut found: Vec<(Vec<(f64, f64)>, [f32; 3])> = vec![];
    let mut mine = vec![u32::MAX; w * h];
    for (gi, g) in groups.iter().enumerate() {
        for &c in &g.1 {
            for &p in &comps[c].px {
                mine[p as usize] = gi as u32;
            }
        }
    }
    for (gi, g) in groups.iter().enumerate() {
        let tracks = follow(&mine, gi as u32, &ink, (left, right, top, bottom), w);
        for t in tracks {
            let pts: Vec<(f64, f64)> = t.iter().map(|&(x, y)| (to_x(x as f64), to_y(y as f64))).collect();
            // Its own colour, along it (curves of two colours that cross make one piece).
            let mut along: [Vec<f32>; 3] = [vec![], vec![], vec![]];
            for &(x, y) in &t {
                let (xi, yi) = (x.round() as usize, y.round() as usize);
                if xi < w && yi < h {
                    for k in 0..3 {
                        along[k].push(rgb[yi * w + xi][k]);
                    }
                }
            }
            let col = if along[0].len() >= 5 {
                along.map(|mut v| {
                    v.sort_by(f32::total_cmp);
                    v[v.len() / 2]
                })
            } else {
                g.0
            };
            found.push((pts, col));
        }
    }
    // Pieces of one curve (broken where a line or a label crossed it, or the branches of
    // 1/x): joined when one function fits them together.
    let mut fits: Vec<(Fit, Vec<(f64, f64)>, [f32; 3])> = found.into_iter().filter_map(|(pts, col)| best_fit(&pts, px_y).map(|f| (f, pts, col))).collect();
    let mut i = 0;
    while i < fits.len() {
        let mut j = i + 1;
        let mut joined = false;
        while j < fits.len() {
            if dist3(fits[i].2, fits[j].2) < 0.22 && x_overlap(&fits[i].1, &fits[j].1) < 0.15 {
                let mut all = fits[i].1.clone();
                all.extend(fits[j].1.iter().copied());
                all.sort_by(|a, b| a.0.total_cmp(&b.0));
                if let Some(f) = best_fit(&all, px_y) {
                    if f.rms_px <= (fits[i].0.rms_px.max(fits[j].0.rms_px) * 1.5).max(1.2) {
                        let col = fits[i].2;
                        fits[i] = (f, all, col);
                        fits.remove(j);
                        joined = true;
                        continue;
                    }
                }
            }
            j += 1;
        }
        if !joined {
            i += 1;
        }
    }
    // Long ones first; the same function twice once.
    fits.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    let mut functions: Vec<(String, [u8; 4])> = vec![];
    let mut loose = false;
    for (f, pts, col) in &fits {
        let span = pts.last().map(|p| p.0).unwrap_or(0.0) - pts.first().map(|p| p.0).unwrap_or(0.0);
        if pts.len() < 8 || span < 0.06 * (view_x[1] - view_x[0]) {
            continue;
        }
        let expr = f.model.expr();
        if functions.iter().any(|(e, _)| *e == expr) {
            continue;
        }
        if f.rms_px > 2.5 {
            loose = true;
        }
        let c = if chroma_of(*col) < 0.15 && lum_of(*col) < 0.45 { [0x1D, 0x1D, 0x1F, 255] } else { [(col[0] * 255.0).round() as u8, (col[1] * 255.0).round() as u8, (col[2] * 255.0).round() as u8, 255] };
        functions.push((expr, c));
        if functions.len() >= 6 {
            break;
        }
    }
    if functions.is_empty() {
        return None;
    }
    if loose {
        note.push("Alguna curva no se ajusta bien a ninguna función conocida: se puso la más parecida.".into());
    }
    Some((Reading::Graph { functions, x: view_x, y: view_y, grid, size: ((right + 1 - left) as f64, (bottom + 1 - top) as f64), note: (!note.is_empty()).then(|| note.join(" ")) }, scaled))
}

fn chroma_of(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn lum_of(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// A piece's colour: that of its most inked pixels.
fn core_colour(c: &Comp, ink: &Gray, rgb: &[[f32; 3]]) -> [f32; 3] {
    let mut s = [0.0f32; 3];
    let mut n = 0.0f32;
    for &p in &c.px {
        let k = ink.v[p as usize].max(0.05).powi(2) + chroma_of(rgb[p as usize]).powi(2);
        for i in 0..3 {
            s[i] += rgb[p as usize][i] * k;
        }
        n += k;
    }
    if n > 0.0 {
        s.map(|v| v / n)
    } else {
        [0.0; 3]
    }
}

/// How much two runs of points share across (0 … 1 of the shorter).
fn x_overlap(a: &[(f64, f64)], b: &[(f64, f64)]) -> f64 {
    let (a0, a1) = (a.first().map(|p| p.0).unwrap_or(0.0), a.last().map(|p| p.0).unwrap_or(0.0));
    let (b0, b1) = (b.first().map(|p| p.0).unwrap_or(0.0), b.last().map(|p| p.0).unwrap_or(0.0));
    let ov = a1.min(b1) - a0.max(b0);
    let short = (a1 - a0).min(b1 - b0).max(1e-9);
    (ov / short).max(0.0)
}

/// A colour's curves followed column by column through the box (left, right, top, bottom):
/// each column's runs of its pixels, linked to the run they continue; the points (x, y in
/// pixels, the middle of each run).
fn follow(mine: &[u32], g: u32, ink: &Gray, area: (usize, usize, usize, usize), w: usize) -> Vec<Vec<(f32, f32)>> {
    let (left, right, top, bottom) = area;
    struct Track {
        pts: Vec<(f32, f32)>,
        last_h: f32,
    }
    let mut tracks: Vec<Track> = vec![];
    for x in left..=right {
        // This column's runs (a gap of one pixel allowed).
        let mut runs: Vec<(f32, f32, bool)> = vec![];
        let mut y = top;
        while y <= bottom {
            if mine[y * w + x] != g {
                y += 1;
                continue;
            }
            let s = y;
            let mut e = y;
            let (mut sw, mut sy) = (0.0f32, 0.0f32);
            while y <= bottom && (mine[y * w + x] == g || (y < bottom && mine[(y + 1) * w + x] == g)) {
                if mine[y * w + x] == g {
                    let v = ink.v[y * w + x].max(0.05);
                    sw += v;
                    sy += v * (y as f32 + 0.5);
                    e = y;
                }
                y += 1;
            }
            // Runs at the box's edge are where a curve was cut off.
            let edge = s <= top + 1 || e + 1 >= bottom;
            runs.push((sy / sw, (e + 1 - s) as f32, edge));
        }
        let mut used = vec![false; tracks.len()];
        for (cy, rh, edge) in runs {
            let xc = x as f32 + 0.5;
            let mut best: Option<(usize, f32)> = None;
            for (ti, t) in tracks.iter().enumerate() {
                if used[ti] {
                    continue;
                }
                let Some(&(lx, ly)) = t.pts.last() else { continue };
                let dx = xc - lx;
                if dx <= 0.0 || dx > 12.0 {
                    continue;
                }
                let k = t.pts.len().saturating_sub(6);
                let (fx, fy) = t.pts[k];
                let slope = if lx - fx > 0.5 { (ly - fy) / (lx - fx) } else { 0.0 };
                let pred = ly + slope * dx;
                let tol = 3.0 + 0.5 * (rh + t.last_h) + 0.35 * slope.abs() * dx;
                let d = (cy - pred).abs();
                if d <= tol && best.is_none_or(|b| d < b.1) {
                    best = Some((ti, d));
                }
            }
            match best {
                Some((ti, _)) => {
                    used[ti] = true;
                    if !edge {
                        tracks[ti].pts.push((xc, cy));
                    }
                    tracks[ti].last_h = rh;
                }
                None => {
                    if !edge {
                        tracks.push(Track { pts: vec![(xc, cy)], last_h: rh });
                        used.push(true);
                    }
                }
            }
        }
    }
    let min_span = ((right - left) as f32 * 0.05).max(10.0);
    tracks.into_iter().filter(|t| t.pts.len() >= 8 && t.pts.last().map(|p| p.0).unwrap_or(0.0) - t.pts[0].0 >= min_span).map(|t| t.pts).collect()
}

// ---------------------------------------------------------------------------------------------
// Fitting

/// The kinds of function tried.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fam {
    /// A polynomial of this degree.
    Poly(usize),
    /// a·sin(bx + c) + d.
    Sin,
    /// a·e^(bx) + c.
    Exp,
    /// a·ln(x) + b.
    Ln,
    /// a·√x + b.
    Sqrt,
    /// a/x + b.
    Recip,
}

/// A function: its kind, its shape (b, and c for a sine) and the coefficients of its terms.
#[derive(Clone, Debug)]
struct Model {
    fam: Fam,
    theta: Vec<f64>,
    coef: Vec<f64>,
}

/// The terms of a kind of function at x (its shape set): a sine with its phase free has three
/// (sin bx, cos bx, 1), with it set two (sin(bx + c), 1).
fn terms(fam: Fam, theta: &[f64], x: f64, out: &mut Vec<f64>) {
    out.clear();
    match fam {
        Fam::Poly(n) => {
            let mut p = 1.0;
            for _ in 0..=n {
                out.push(p);
                p *= x;
            }
        }
        Fam::Sin => {
            if theta.len() >= 2 {
                out.push((theta[0] * x + theta[1]).sin());
            } else {
                out.push((theta[0] * x).sin());
                out.push((theta[0] * x).cos());
            }
            out.push(1.0);
        }
        Fam::Exp => {
            out.push((theta[0] * x).exp());
            out.push(1.0);
        }
        Fam::Ln => {
            out.push(x.ln());
            out.push(1.0);
        }
        Fam::Sqrt => {
            out.push(x.sqrt());
            out.push(1.0);
        }
        Fam::Recip => {
            out.push(1.0 / x);
            out.push(1.0);
        }
    }
}

impl Model {
    fn eval(&self, x: f64) -> f64 {
        let mut t = vec![];
        terms(self.fam, &self.theta, x, &mut t);
        t.iter().zip(&self.coef).map(|(a, b)| a * b).sum()
    }
    fn params(&self) -> usize {
        match self.fam {
            Fam::Poly(n) => n + 1,
            Fam::Sin => 4,
            Fam::Exp => 3,
            _ => 2,
        }
    }
}

/// The coefficients (those not `fixed`) that fit the points best, and the error left (root
/// mean square).
fn fit_terms(pts: &[(f64, f64)], fam: Fam, theta: &[f64], fixed: &[Option<f64>]) -> Option<(Vec<f64>, f64)> {
    let mut t = vec![];
    terms(fam, theta, pts.first()?.0, &mut t);
    let k = t.len();
    let free: Vec<usize> = (0..k).filter(|i| fixed.get(*i).copied().flatten().is_none()).collect();
    let m = free.len();
    let mut rows: Vec<(Vec<f64>, f64)> = Vec::with_capacity(pts.len());
    for &(x, y) in pts {
        terms(fam, theta, x, &mut t);
        if t.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let mut rest = y;
        for i in 0..k {
            if let Some(v) = fixed.get(i).copied().flatten() {
                rest -= v * t[i];
            }
        }
        rows.push((free.iter().map(|&i| t[i]).collect(), rest));
    }
    let mut sol = vec![0.0; m];
    if m > 0 {
        // Normal equations, each term scaled to its size first.
        let mut sc = vec![0.0f64; m];
        for (r, _) in &rows {
            for i in 0..m {
                sc[i] += r[i] * r[i];
            }
        }
        for s in sc.iter_mut() {
            *s = s.sqrt().max(1e-300);
        }
        let mut a = vec![0.0f64; m * m];
        let mut b = vec![0.0f64; m];
        for (r, y) in &rows {
            for i in 0..m {
                let ri = r[i] / sc[i];
                b[i] += ri * y;
                for j in 0..m {
                    a[i * m + j] += ri * r[j] / sc[j];
                }
            }
        }
        let x = solve(a, b, m)?;
        for i in 0..m {
            sol[i] = x[i] / sc[i];
        }
    }
    let mut coef = vec![0.0; k];
    let mut fi = 0;
    for (i, c) in coef.iter_mut().enumerate() {
        match fixed.get(i).copied().flatten() {
            Some(v) => *c = v,
            None => {
                *c = sol[fi];
                fi += 1;
            }
        }
    }
    let mut rss = 0.0;
    for &(x, y) in pts {
        terms(fam, theta, x, &mut t);
        let p: f64 = t.iter().zip(&coef).map(|(a, b)| a * b).sum();
        rss += (y - p).powi(2);
    }
    let rms = (rss / pts.len() as f64).sqrt();
    rms.is_finite().then_some((coef, rms))
}

/// Gaussian elimination with the largest pivot.
fn solve(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for c in 0..n {
        let p = (c..n).max_by(|i, j| a[i * n + c].abs().total_cmp(&a[j * n + c].abs()))?;
        if a[p * n + c].abs() < 1e-12 {
            return None;
        }
        if p != c {
            for j in 0..n {
                a.swap(c * n + j, p * n + j);
            }
            b.swap(c, p);
        }
        for r in c + 1..n {
            let f = a[r * n + c] / a[c * n + c];
            for j in c..n {
                a[r * n + j] -= f * a[c * n + j];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|j| a[c * n + j] * x[j]).sum();
        x[c] = (b[c] - s) / a[c * n + c];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// The best shape (b) of a sine or an exponential: tried across a range, then narrowed.
fn best_theta(pts: &[(f64, f64)], fam: Fam, lo: f64, hi: f64, log: bool) -> Option<(f64, Vec<f64>, f64)> {
    let n = 240;
    let at = |i: f64| if log { lo * (hi / lo).powf(i / n as f64) } else { lo + (hi - lo) * i / n as f64 };
    let mut best: Option<(f64, Vec<f64>, f64, usize)> = None;
    for i in 0..=n {
        let b = at(i as f64);
        if let Some((c, r)) = fit_terms(pts, fam, &[b], &[]) {
            if best.as_ref().is_none_or(|x| r < x.2) {
                best = Some((b, c, r, i));
            }
        }
    }
    let (_, _, _, i) = best.clone()?;
    // Golden section between the neighbours.
    let (mut a, mut c) = (at(i.saturating_sub(1) as f64), at((i + 1).min(n) as f64));
    let g = 0.618_033_988_75;
    let f = |b: f64| fit_terms(pts, fam, &[b], &[]).map(|r| r.1).unwrap_or(f64::INFINITY);
    for _ in 0..40 {
        let (p, q) = (c - g * (c - a), a + g * (c - a));
        if f(p) < f(q) {
            c = q;
        } else {
            a = p;
        }
    }
    let b = (a + c) / 2.0;
    let (coef, r) = fit_terms(pts, fam, &[b], &[])?;
    let bb = best?;
    Some(if r <= bb.2 { (b, coef, r) } else { (bb.0, bb.1, bb.2) })
}

/// A fitted function and how far the points are from it (pixels).
#[derive(Clone, Debug)]
struct Fit {
    model: Model,
    rms_px: f64,
}

/// Each kind of function fitted to the points; the simplest that fits best (in pixels, a
/// little error left under half a pixel is the drawing's own), its numbers made round.
fn best_fit(pts: &[(f64, f64)], px_y: f64) -> Option<Fit> {
    if pts.len() < 5 {
        return None;
    }
    let mut cands = fit_all(pts, px_y);
    cands.sort_by(|a, b| score(a, px_y).total_cmp(&score(b, px_y)));
    let (m, r) = cands.first()?.clone();
    // Points far off (a label or another curve crossing): left out, then fitted again.
    let res: Vec<f64> = pts.iter().map(|p| (p.1 - m.eval(p.0)).abs() * px_y).collect();
    let mut sorted = res.clone();
    sorted.sort_by(f64::total_cmp);
    let med = sorted[sorted.len() / 2];
    let cut = (4.0 * 1.4826 * med).max(2.0);
    let kept: Vec<(f64, f64)> = pts.iter().zip(&res).filter(|(_, r)| **r <= cut).map(|(p, _)| *p).collect();
    let (m, r, pts) = if kept.len() + 2 < pts.len() && kept.len() >= 5 {
        let mut c2 = fit_all(&kept, px_y);
        c2.sort_by(|a, b| score(a, px_y).total_cmp(&score(b, px_y)));
        match c2.first() {
            Some((m2, r2)) => (m2.clone(), *r2, kept),
            None => (m, r, pts.to_vec()),
        }
    } else {
        (m, r, pts.to_vec())
    };
    let m = tidy(&pts, m, r, px_y);
    let rms = (pts.iter().map(|p| (p.1 - m.eval(p.0)).powi(2)).sum::<f64>() / pts.len() as f64).sqrt();
    Some(Fit { model: m, rms_px: rms * px_y })
}

fn score(c: &(Model, f64), px_y: f64) -> f64 {
    (c.1 * px_y).max(0.6) + 0.25 * c.0.params() as f64
}

fn fit_all(pts: &[(f64, f64)], px_y: f64) -> Vec<(Model, f64)> {
    let _ = px_y;
    let mut out: Vec<(Model, f64)> = vec![];
    let (x0, x1) = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max));
    let span = (x1 - x0).max(1e-9);
    for n in 1..=4 {
        if pts.len() > n + 2 {
            if let Some((c, r)) = fit_terms(pts, Fam::Poly(n), &[], &[]) {
                out.push((Model { fam: Fam::Poly(n), theta: vec![], coef: c }, r));
            }
        }
    }
    // Sines: from a quarter of a wave to forty across the points.
    if let Some((b, c, r)) = best_theta(pts, Fam::Sin, PI / (2.0 * span), 80.0 * PI / span, true) {
        out.push((Model { fam: Fam::Sin, theta: vec![b], coef: c }, r));
    }
    // Exponentials growing or shrinking, up to e^±30 across the points.
    let xm = x0.abs().max(x1.abs()).max(span);
    let (lo, hi) = (0.05 / span, 30.0 / xm);
    if let Some((b, c, r)) = best_theta(pts, Fam::Exp, lo, hi, true) {
        out.push((Model { fam: Fam::Exp, theta: vec![b], coef: c }, r));
    }
    // Shrinking ones: the same, the other way across.
    let neg: Vec<(f64, f64)> = pts.iter().map(|p| (-p.0, p.1)).collect();
    if let Some((b, c, r)) = best_theta(&neg, Fam::Exp, lo, hi, true) {
        out.push((Model { fam: Fam::Exp, theta: vec![-b], coef: c }, r));
    }
    if x0 > 0.0 {
        for fam in [Fam::Ln, Fam::Sqrt] {
            if let Some((c, r)) = fit_terms(pts, fam, &[], &[]) {
                out.push((Model { fam, theta: vec![], coef: c }, r));
            }
        }
    } else if x0 >= -1e-9 {
        if let Some((c, r)) = fit_terms(pts, Fam::Sqrt, &[], &[]) {
            out.push((Model { fam: Fam::Sqrt, theta: vec![], coef: c }, r));
        }
    }
    if pts.iter().all(|p| p.0.abs() > 1e-3 * span) {
        if let Some((c, r)) = fit_terms(pts, Fam::Recip, &[], &[]) {
            out.push((Model { fam: Fam::Recip, theta: vec![], coef: c }, r));
        }
    }
    out
}

/// Round numbers near `v`, the roundest first.
fn round_values(v: f64) -> Vec<f64> {
    let mut out = vec![0.0];
    for k in [1.0, 2.0, 4.0, 10.0, 20.0, 100.0] {
        out.push((v * k).round() / k);
    }
    // Three significant figures.
    if v != 0.0 {
        let p = 10f64.powf(2.0 - v.abs().log10().floor());
        out.push((v * p).round() / p);
    }
    out.push(v);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    out
}

/// Multiples of π (kπ/n) near `v`, the roundest first.
fn pi_values(v: f64) -> Vec<f64> {
    let mut out = vec![];
    for n in [1.0, 2.0, 4.0, 3.0, 6.0] {
        let k = (v / PI * n).round();
        if k != 0.0 {
            out.push(k * PI / n);
        }
    }
    out
}

/// The function with round numbers where the drawing can't tell them apart from the fitted
/// ones (each one set in turn, the rest fitted again).
fn tidy(pts: &[(f64, f64)], m: Model, rms: f64, px_y: f64) -> Model {
    let limit = (rms * px_y * 1.2).max(rms * px_y + 0.6) / px_y;
    let mut m = m;
    // The shape first (a sine's frequency, then its phase; an exponential's rate).
    match m.fam {
        Fam::Sin => {
            let b0 = m.theta[0];
            let mut opts = round_values(b0);
            opts.retain(|v| *v > 0.0);
            let pis = pi_values(b0);
            opts.splice(opts.len().min(3)..opts.len().min(3), pis);
            for b in opts {
                if let Some((c, r)) = fit_terms(pts, Fam::Sin, &[b], &[]) {
                    if r <= limit {
                        m.theta = vec![b];
                        m.coef = c;
                        break;
                    }
                }
            }
            // From A sin + B cos to a sin(bx + c).
            let (a, bq, d) = (m.coef[0], m.coef[1], m.coef[2]);
            let amp = a.hypot(bq);
            let ph = bq.atan2(a);
            let b = m.theta[0];
            m.theta = vec![b, ph];
            m.coef = vec![amp, d];
            let mut opts: Vec<f64> = vec![0.0];
            for v in [PI / 2.0, PI, -PI / 2.0, PI / 4.0, -PI / 4.0, 3.0 * PI / 4.0, -3.0 * PI / 4.0, PI / 3.0, -PI / 3.0, PI / 6.0, -PI / 6.0, 2.0 * PI / 3.0, -2.0 * PI / 3.0] {
                opts.push(v);
            }
            opts.extend(round_values(ph).into_iter().skip(1));
            for c in opts {
                if let Some((cf, r)) = fit_terms(pts, Fam::Sin, &[b, c], &[]) {
                    if r <= limit {
                        m.theta = vec![b, c];
                        m.coef = cf;
                        break;
                    }
                }
            }
        }
        Fam::Exp => {
            let b0 = m.theta[0];
            for b in round_values(b0).into_iter().filter(|v| *v != 0.0) {
                if let Some((c, r)) = fit_terms(pts, Fam::Exp, &[b], &[]) {
                    if r <= limit {
                        m.theta = vec![b];
                        m.coef = c;
                        break;
                    }
                }
            }
        }
        _ => {}
    }
    // Then the coefficients, the highest term first.
    let k = m.coef.len();
    let mut fixed: Vec<Option<f64>> = vec![None; k];
    for i in (0..k).rev() {
        let mut done = false;
        for v in round_values(m.coef[i]) {
            let mut f = fixed.clone();
            f[i] = Some(v);
            if let Some((c, r)) = fit_terms(pts, m.fam, &m.theta, &f) {
                if r <= limit {
                    fixed[i] = Some(v);
                    m.coef = c;
                    done = true;
                    break;
                }
            }
        }
        if !done {
            fixed[i] = Some(m.coef[i]);
        }
    }
    // A polynomial whose highest terms went to nothing is of a lower degree.
    if let Fam::Poly(mut n) = m.fam {
        while n > 0 && m.coef[n] == 0.0 {
            m.coef.pop();
            n -= 1;
        }
        m.fam = Fam::Poly(n);
    }
    m
}

// ---------------------------------------------------------------------------------------------
// Writing a function as the Gráfica tab does

/// A number as Spanish writes it (decimal comma, a true minus), as a multiple of π when it is one.
fn num(v: f64) -> String {
    for n in [1.0f64, 2.0, 3.0, 4.0, 6.0] {
        let k = v / PI * n;
        if v != 0.0 && (k - k.round()).abs() < 1e-9 && k.round().abs() <= 12.0 && ((v - v.round()).abs() > 1e-9) {
            let k = k.round() as i64;
            let top = match k.abs() {
                1 => "π".to_string(),
                a => format!("{a}π"),
            };
            let s = if n == 1.0 { top } else { format!("{top}/{}", n as i64) };
            return if k < 0 { format!("−{s}") } else { s };
        }
    }
    let r = (v * 1000.0).round() / 1000.0;
    let mut s = if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        // Up to four significant figures.
        let dec = (3 - v.abs().log10().floor() as i32).clamp(1, 6) as usize;
        let t = format!("{:.*}", dec, v);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if s == "-0" {
        s = "0".into();
    }
    s.replace('.', ",").replace('-', "−")
}

/// A coefficient before a term: nothing for 1, a minus for −1.
fn coef_str(c: f64, term: &str) -> String {
    if term.is_empty() {
        return num(c);
    }
    if (c - 1.0).abs() < 1e-12 {
        term.to_string()
    } else if (c + 1.0).abs() < 1e-12 {
        format!("−{term}")
    } else {
        format!("{}{term}", num(c))
    }
}

/// `a` then `+ b` or `− b`.
fn join_terms(parts: &[String]) -> String {
    let mut s = String::new();
    for p in parts {
        if s.is_empty() {
            s = p.clone();
        } else if let Some(r) = p.strip_prefix('−') {
            s.push_str(&format!(" − {r}"));
        } else {
            s.push_str(&format!(" + {p}"));
        }
    }
    if s.is_empty() {
        "0".into()
    } else {
        s
    }
}

/// bx as written: x, 2x, πx/2, −x.
fn times_x(b: f64) -> String {
    let s = coef_str(b, "x");
    // 2π/3x reads wrong: πx/3 instead.
    if let Some((top, den)) = s.strip_suffix('x').and_then(|t| t.split_once('/')) {
        return format!("{top}x/{den}");
    }
    s
}

impl Model {
    /// The function as the Gráfica tab writes it: x^2 − 2x + 1, 2sin(3x), e^(0,5x)…
    fn expr(&self) -> String {
        let c = &self.coef;
        match self.fam {
            Fam::Poly(n) => {
                let mut parts = vec![];
                for k in (0..=n).rev() {
                    if c[k] == 0.0 && n > 0 {
                        continue;
                    }
                    let term = match k {
                        0 => String::new(),
                        1 => "x".into(),
                        _ => format!("x^{k}"),
                    };
                    parts.push(coef_str(c[k], &term));
                }
                join_terms(&parts)
            }
            Fam::Sin => {
                let (mut a, b, mut ph, d) = (c[0], self.theta[0], self.theta.get(1).copied().unwrap_or(0.0), c[1]);
                if a < 0.0 {
                    a = -a;
                    ph += PI;
                }
                ph = (ph + PI).rem_euclid(2.0 * PI) - PI;
                if (ph + PI).abs() < 1e-9 {
                    ph = PI;
                }
                let bx = times_x(b);
                let near = |v: f64| (ph - v).abs() < 1e-9;
                let wave = if near(0.0) {
                    coef_str(a, &format!("sin({bx})"))
                } else if near(PI) || near(-PI) {
                    coef_str(-a, &format!("sin({bx})"))
                } else if near(PI / 2.0) {
                    coef_str(a, &format!("cos({bx})"))
                } else if near(-PI / 2.0) {
                    coef_str(-a, &format!("cos({bx})"))
                } else {
                    let inner = join_terms(&[bx, num(ph)]);
                    coef_str(a, &format!("sin({inner})"))
                };
                let mut parts = vec![wave];
                if d != 0.0 {
                    parts.push(num(d));
                }
                join_terms(&parts)
            }
            Fam::Exp => {
                let b = self.theta[0];
                let e = if (b - 1.0).abs() < 1e-12 { "e^x".to_string() } else { format!("e^({})", times_x(b)) };
                let mut parts = vec![coef_str(c[0], &e)];
                if c[1] != 0.0 {
                    parts.push(num(c[1]));
                }
                join_terms(&parts)
            }
            Fam::Ln | Fam::Sqrt | Fam::Recip => {
                let first = match self.fam {
                    Fam::Ln => coef_str(c[0], "ln(x)"),
                    Fam::Sqrt => coef_str(c[0], "√x"),
                    _ => format!("{}/x", num(c[0])),
                };
                let mut parts = vec![first];
                if c[1] != 0.0 {
                    parts.push(num(c[1]));
                }
                join_terms(&parts)
            }
        }
    }
}
