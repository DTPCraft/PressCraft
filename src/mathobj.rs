//! Formulas (the Math mode): a formula written in a LaTeX-like source, laid out by
//! mathlayout.rs and kept in the document as a live object (made again whenever its source or
//! size changes), drawn as one outline in the object's fill. Any mode can hold one.

use crate::mathlayout::{GlyphStyle, MathFont, MathItem};
use crate::text::{FontData, FontDb};
use kurbo::{Affine, BezPath, Rect, Shape as _};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Serif families that set formulas well, in order of preference.
const FAMILIES: [&str; 11] = ["STIX Two Text", "Times New Roman", "Cambria", "Georgia", "Liberation Serif", "DejaVu Serif", "Noto Serif", "Times", "Droid Serif", "Roboto Serif", "Source Serif 4"];

/// The first of the formula families this computer has.
pub fn default_family(fonts: &FontDb) -> String {
    FAMILIES.iter().find(|f| fonts.has_family(f)).map(|f| f.to_string()).unwrap_or_else(|| crate::text::DEFAULT_FAMILY.to_string())
}

/// A formula in the document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Formula {
    /// Its source (\frac{a}{b}, x^2, \sqrt{…}…).
    pub src: String,
    /// Its type size (points).
    pub size: f64,
    /// The family its letters are set in.
    pub family: String,
    #[serde(skip)]
    pub built: Option<Arc<FormulaBuilt>>,
    /// While it's edited on the Lienzo: its source with the editing marks (mathedit.rs), drawn
    /// instead of `src`.
    #[serde(skip)]
    pub edit_src: Option<String>,
}

impl Default for Formula {
    fn default() -> Self {
        Formula { src: "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}".into(), size: 24.0, family: String::new(), built: None, edit_src: None }
    }
}

/// A formula's outline as made: its own units, (0, 0) at the top left, its baseline `baseline`
/// down.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaBuilt {
    pub path: BezPath,
    pub w: f64,
    pub h: f64,
    pub baseline: f64,
    /// Why the source can't be set (the outline then shows the last part that could).
    pub error: Option<String>,
}

/// The fonts a formula's glyphs come from: its family's styles, or a font that has the glyph.
struct Faces<'a> {
    db: &'a FontDb,
    family: &'a str,
    cache: RefCell<HashMap<(char, u8), Option<(Arc<FontData>, u16, f64, (f64, f64))>>>,
}

impl Faces<'_> {
    fn style_name(s: GlyphStyle) -> &'static str {
        match s {
            GlyphStyle::Italic => "Italic",
            GlyphStyle::Upright => "Regular",
            GlyphStyle::Bold => "Bold",
            GlyphStyle::BoldItalic => "Bold Italic",
        }
    }
    /// The face, glyph, advance and ink extent (em) of `ch` in `style`.
    fn glyph(&self, ch: char, style: GlyphStyle) -> Option<(Arc<FontData>, u16, f64, (f64, f64))> {
        let key = (ch, style as u8);
        if let Some(hit) = self.cache.borrow().get(&key) {
            return hit.clone();
        }
        let own = self.db.face(self.family, Self::style_name(style));
        let face = match own {
            Some(f) if f.has_char(ch) => Some(f),
            other => self.db.fallback_for(ch).or(other),
        };
        let out = face.and_then(|f| {
            let s = ch.to_string();
            let shaped = f.shape(&s);
            let g = shaped.first()?;
            let (gid, adv) = (g.gid, shaped.iter().map(|g| g.adv).sum::<f64>());
            let ext = f
                .glyph_path(gid)
                .map(|p| {
                    let b = p.bounds();
                    ((-b.top() as f64).max(0.0), (b.bottom() as f64).max(0.0))
                })
                .unwrap_or((0.0, 0.0));
            Some((f.clone(), gid, adv, ext))
        });
        self.cache.borrow_mut().insert(key, out.clone());
        out
    }
}

impl MathFont for Faces<'_> {
    fn advance(&self, ch: char, style: GlyphStyle) -> f64 {
        self.glyph(ch, style).map(|g| g.2).unwrap_or(0.5)
    }
    fn extent(&self, ch: char, style: GlyphStyle) -> (f64, f64) {
        self.glyph(ch, style).map(|g| g.3).unwrap_or((0.7, 0.0))
    }
}

impl Formula {
    pub fn new(src: &str, size: f64, fonts: &FontDb) -> Formula {
        Formula { src: src.to_string(), size, family: default_family(fonts), built: None, edit_src: None }
    }

    /// Makes its outline again when it changed (returns whether it did).
    pub fn rebuild(&mut self, fonts: &FontDb) -> bool {
        if self.built.is_some() {
            return false;
        }
        self.built = Some(Arc::new(self.build(fonts)));
        true
    }

    /// Its outline as it is now (made now when it changed).
    pub fn outline(&self, fonts: &FontDb) -> Arc<FormulaBuilt> {
        match &self.built {
            Some(b) => b.clone(),
            None => Arc::new(self.build(fonts)),
        }
    }

    /// Where each caret stop of `edit_src` is, in the formula's own units: (x, baseline y, size).
    pub fn stop_places(&self, fonts: &FontDb) -> Vec<(f64, f64, f64)> {
        let Some(src) = &self.edit_src else { return vec![] };
        let family = if self.family.is_empty() { default_family(fonts) } else { self.family.clone() };
        let faces = Faces { db: fonts, family: &family, cache: RefCell::new(HashMap::new()) };
        let size = if self.size.is_finite() && self.size > 0.0 { self.size } else { 24.0 };
        let Ok(bx) = crate::mathlayout::layout(src, size, &faces) else { return vec![] };
        let down = bx.ascent.max(0.0);
        let mut out: Vec<Option<(f64, f64, f64)>> = vec![];
        for it in &bx.items {
            if let MathItem::Glyph { ch, x, y, size, .. } = it {
                if let Some(k) = crate::mathedit::stop_of(*ch) {
                    if out.len() <= k {
                        out.resize(k + 1, None);
                    }
                    out[k] = Some((*x, *y + down, *size));
                }
            }
        }
        // The stops without a mark (right before a power or an index): where the next one is
        // across, on the line of the one before.
        let n = crate::mathedit::stops(&crate::mathedit::parse(&self.src)).len().max(out.len());
        out.resize(n, None);
        for i in 0..out.len() {
            if out[i].is_none() {
                let next = out[i + 1..].iter().flatten().next().copied();
                let prev = out[..i].iter().rev().flatten().next().copied();
                out[i] = match (prev, next) {
                    (Some(p), Some(q)) => Some((q.0, p.1, p.2)),
                    (Some(p), None) => Some(p),
                    (None, Some(q)) => Some(q),
                    (None, None) => Some((0.0, down, size)),
                };
            }
        }
        out.into_iter().flatten().collect()
    }

    /// Its box (its own units).
    pub fn bounds(&self) -> Rect {
        match &self.built {
            Some(b) => Rect::new(0.0, 0.0, b.w.max(1.0), b.h.max(1.0)),
            None => Rect::new(0.0, 0.0, self.size * 4.0, self.size * 1.4),
        }
    }

    pub fn build(&self, fonts: &FontDb) -> FormulaBuilt {
        let family = if self.family.is_empty() { default_family(fonts) } else { self.family.clone() };
        let faces = Faces { db: fonts, family: &family, cache: RefCell::new(HashMap::new()) };
        let size = if self.size.is_finite() && self.size > 0.0 { self.size } else { 24.0 };
        let src = self.edit_src.as_deref().unwrap_or(&self.src);
        let (bx, error) = match crate::mathlayout::layout(src, size, &faces) {
            Ok(b) => (b, None),
            Err(e) => {
                // What comes before the mistake, so the formula doesn't vanish while it's typed.
                let mut cut = src.to_string();
                let mut best = None;
                while !cut.is_empty() && best.is_none() {
                    cut.pop();
                    best = crate::mathlayout::layout(&cut, size, &faces).ok().filter(|b| !b.items.is_empty());
                }
                (best.unwrap_or_default(), Some(e))
            }
        };
        let down = bx.ascent.max(0.0);
        let to = Affine::translate((0.0, down));
        let mut path = BezPath::new();
        for it in &bx.items {
            match it {
                // An empty slot, while editing: a small box.
                MathItem::Glyph { ch, x, y, size, .. } if *ch == crate::mathedit::SLOT => {
                    let (x0, y0) = (*x + size * 0.06, *y - size * 0.66);
                    let (x1, y1) = (*x + size * 0.56, *y + size * 0.04);
                    let t = size * 0.05;
                    let outer = Rect::new(x0, y0, x1, y1).to_path(0.1);
                    let inner = Rect::new(x0 + t, y0 + t, x1 - t, y1 - t);
                    let mut ring = to * outer;
                    // The hole, drawn the other way round.
                    ring.move_to(to * kurbo::Point::new(inner.x0, inner.y0));
                    ring.line_to(to * kurbo::Point::new(inner.x0, inner.y1));
                    ring.line_to(to * kurbo::Point::new(inner.x1, inner.y1));
                    ring.line_to(to * kurbo::Point::new(inner.x1, inner.y0));
                    ring.close_path();
                    path.extend(ring);
                }
                MathItem::Glyph { ch, .. } if crate::mathedit::stop_of(*ch).is_some() => {}
                MathItem::Glyph { ch, x, y, size, style } => {
                    if let Some((face, gid, _, _)) = faces.glyph(*ch, *style) {
                        if let Some(gp) = face.glyph_path(gid) {
                            let mut b = crate::strokes::skia_to_bez(&gp);
                            b.apply_affine(to * Affine::translate((*x, *y)) * Affine::scale(*size));
                            path.extend(b);
                        }
                    }
                }
                MathItem::Rule { rect } => path.extend(to.transform_rect_bbox(*rect).to_path(0.1)),
                MathItem::Fill { path: p } => {
                    let mut q = p.clone();
                    q.apply_affine(to);
                    path.extend(q);
                }
            }
        }
        let w = bx.width.max(size * 0.3);
        let h = (bx.ascent + bx.descent).max(size * 0.5);
        FormulaBuilt { path, w, h, baseline: down, error }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_set() {
        let fonts = FontDb::quick();
        for (_, src, _) in crate::mathlayout::templates() {
            let f = Formula::new(src, 24.0, &fonts);
            let b = f.build(&fonts);
            assert!(b.w > 0.0 && b.h > 0.0, "{src}");
        }
        let f = Formula::new("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", 24.0, &fonts);
        let b = f.build(&fonts);
        assert!(b.error.is_none() && !b.path.elements().is_empty());
        let bad = Formula::new("\\frac{a}{", 24.0, &fonts).build(&fonts);
        assert!(bad.error.is_some());
    }
}

#[cfg(test)]
mod look {
    use super::*;

    /// Pictures of formulas and codes in target/code_look (run by hand: --ignored).
    #[test]
    #[ignore]
    fn pictures() {
        let mut fonts = FontDb::new();
        fonts.set_faces(crate::text::scan_system());
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/code_look");
        let _ = std::fs::create_dir_all(&dir);
        let save = |name: &str, path: &BezPath, w: f64, h: f64, bg: bool| {
            let k = 3.0;
            let (pw, ph) = (((w + 20.0) * k) as u32, ((h + 20.0) * k) as u32);
            let mut pm = tiny_skia::Pixmap::new(pw.max(4), ph.max(4)).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(235, 235, 235, 255));
            let a = Affine::scale(k) * Affine::translate((10.0, 10.0));
            if bg {
                let r = crate::render::to_skia_path(&Rect::new(0.0, 0.0, w, h).to_path(0.1)).unwrap();
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(tiny_skia::Color::WHITE);
                pm.fill_path(&r, &paint, tiny_skia::FillRule::Winding, crate::render::skia_xf(a), None);
            }
            if let Some(sp) = crate::render::to_skia_path(path) {
                let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                paint.set_color(tiny_skia::Color::BLACK);
                pm.fill_path(&sp, &paint, tiny_skia::FillRule::EvenOdd, crate::render::skia_xf(a), None);
            }
            pm.save_png(dir.join(format!("{name}.png"))).unwrap();
        };
        for (i, src) in ["x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", "\\sum_{i=1}^{n} i^2 = \\frac{n(n+1)(2n+1)}{6}", "\\int_{a}^{b} f(x) \\, dx = F(b) - F(a)", "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix} \\vec{v} = \\lambda \\vec{v}", "e^{i\\pi} + 1 = 0", "\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1", "f(x) = \\begin{cases} x^2 & \\text{si } x \\geq 0 \\\\ -x & \\text{si } x < 0 \\end{cases}", "\\left( \\frac{a}{b} \\right)^{2} + \\sqrt[3]{\\alpha \\beta \\gamma}"].iter().enumerate() {
            let f = Formula::new(src, 24.0, &fonts);
            let b = f.build(&fonts);
            assert!(b.error.is_none(), "{src}: {:?}", b.error);
            save(&format!("formula-{i}"), &b.path, b.w, b.h, false);
        }
        for k in [crate::codes::CodeKind::Qr, crate::codes::CodeKind::Ean13, crate::codes::CodeKind::UpcA, crate::codes::CodeKind::Code128, crate::codes::CodeKind::Pdf417, crate::codes::CodeKind::MaxiCode, crate::codes::CodeKind::Postnet, crate::codes::CodeKind::Aztec, crate::codes::CodeKind::DataMatrix] {
            let mut c = crate::codes::Code::new(k);
            if k == crate::codes::CodeKind::Qr {
                c.dots = 1;
                c.eyes = 1;
            }
            let b = c.build(&fonts);
            save(&format!("code-{}", k.name().replace(' ', "_")), &b.path, b.w, b.h, true);
        }
    }
}
