//! Spot colours (tintas planas): inks of their own, kept in the document's Muestras, printed each
//! on its own plate when the document is separated (Imprimir ▸ Salida ▸ Tintas planas), with its
//! own lineature, angle and dot.
//!
//! The renderer draws colours through `filter`: while a plate is being printed, an object painted
//! with a spot ink becomes that ink's coverage on its plate (black, with its opacity) and white
//! everywhere else — so whatever lies over it knocks it out — and the process plates leave the
//! spot inks out (white, knocking out the process colours under them). Outside printing nothing
//! changes.

use crate::model::{Document, Kind, Paint, Rgba, Swatch};
use std::cell::{Cell, RefCell};

/// What the renderer draws while a plate of a separation is printed.
#[derive(Clone, Debug, PartialEq)]
pub enum Plate {
    /// The process plates (cyan, magenta, yellow, black): the spot inks left out.
    Process(Vec<Rgba>),
    /// One spot ink's plate: where it goes (black), knocked out by everything else.
    Spot(Rgba),
}

thread_local! {
    static PLATE: RefCell<Option<Plate>> = const { RefCell::new(None) };
    static ON: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` with `plate` drawn (none: as usual).
pub fn with_plate<R>(plate: Option<Plate>, f: impl FnOnce() -> R) -> R {
    let on = plate.is_some();
    PLATE.with(|p| *p.borrow_mut() = plate);
    ON.set(on);
    let r = f();
    ON.set(false);
    PLATE.with(|p| *p.borrow_mut() = None);
    r
}

/// Whether colour `c` is spot ink `ink` (the same colour; opacity apart).
pub fn is_ink(c: Rgba, ink: Rgba) -> bool {
    (c.r - ink.r).abs() < 0.0015 && (c.g - ink.g).abs() < 0.0015 && (c.b - ink.b).abs() < 0.0015
}

/// An ink at a tint (0..1: how much of it, the paper's white making up the rest).
pub fn tint(ink: Rgba, k: f32) -> Rgba {
    let k = k.clamp(0.0, 1.0);
    Rgba { r: 1.0 - (1.0 - ink.r) * k, g: 1.0 - (1.0 - ink.g) * k, b: 1.0 - (1.0 - ink.b) * k, a: ink.a }
}

/// How much of ink `ink` colour `c` is, when it's a tint of it (1: the ink itself).
pub fn tint_of(c: Rgba, ink: Rgba) -> Option<f32> {
    // The channel the ink darkens most tells how much of it there is.
    let d = [1.0 - ink.r, 1.0 - ink.g, 1.0 - ink.b];
    let (i, most) = d.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if most < 0.02 {
        return is_ink(c, ink).then_some(1.0);
    }
    let ch = [c.r, c.g, c.b][i];
    let k = (1.0 - ch) / most;
    if !(0.004..=1.0015).contains(&k) {
        return None;
    }
    let t = tint(ink, k);
    ((t.r - c.r).abs() < 0.004 && (t.g - c.g).abs() < 0.004 && (t.b - c.b).abs() < 0.004).then_some(k.min(1.0))
}

/// A colour as the plate being printed shows it (unchanged when no plate is).
#[inline]
pub fn filter(c: Rgba) -> Rgba {
    if !ON.get() {
        return c;
    }
    PLATE.with(|p| match &*p.borrow() {
        None => c,
        Some(Plate::Process(spots)) => {
            if spots.iter().any(|s| is_ink(c, *s) || tint_of(c, *s).is_some()) {
                Rgba { r: 1.0, g: 1.0, b: 1.0, a: c.a }
            } else {
                c
            }
        }
        Some(Plate::Spot(ink)) => {
            if is_ink(c, *ink) {
                Rgba { r: 0.0, g: 0.0, b: 0.0, a: c.a }
            } else if let Some(k) = tint_of(c, *ink) {
                Rgba { r: 1.0 - k, g: 1.0 - k, b: 1.0 - k, a: c.a }
            } else {
                Rgba { r: 1.0, g: 1.0, b: 1.0, a: c.a }
            }
        }
    })
}

/// A spot ink's plate is being printed (pictures knock it out: they are drawn white).
pub fn spot_plate() -> bool {
    ON.get() && PLATE.with(|p| matches!(&*p.borrow(), Some(Plate::Spot(_))))
}

/// The document's spot inks: name and colour.
pub fn inks(doc: &Document) -> Vec<(String, Rgba)> {
    doc.swatches.iter().filter(|s| s.spot).map(|s| (s.name.clone(), s.color)).collect()
}

fn fix(c: &mut Rgba, old: Rgba, new: Rgba, n: &mut usize) {
    if is_ink(*c, old) {
        *c = Rgba { a: c.a, ..new };
        *n += 1;
    }
}

fn fix_paint(p: &mut Paint, old: Rgba, new: Rgba, n: &mut usize) {
    match p {
        Paint::None => {}
        Paint::Solid(c) => fix(c, old, new, n),
        Paint::Linear(g) | Paint::Radial(g) | Paint::Conical(g) | Paint::Square(g) | Paint::Shaped(g) => {
            for s in &mut g.stops {
                fix(&mut s.1, old, new, n);
            }
        }
        Paint::Mesh(m) => {
            for c in &mut m.colors {
                fix(c, old, new, n);
            }
        }
        Paint::Pattern(f) => {
            fix(&mut f.fg, old, new, n);
            fix(&mut f.bg, old, new, n);
        }
        Paint::Texture(f) => {
            fix(&mut f.a, old, new, n);
            fix(&mut f.b, old, new, n);
        }
        Paint::Dots(f) => {
            fix(&mut f.fg, old, new, n);
            fix(&mut f.bg, old, new, n);
        }
        Paint::Procedural(f) => {
            for s in &mut f.colors.stops {
                fix(&mut s.1, old, new, n);
            }
        }
    }
}

/// Every use of colour `old` in the document (fills, strokes, gradient stops, pattern colours,
/// text) becomes `new`, each keeping its opacity: a spot ink whose colour is edited in Muestras
/// takes the objects painted with it along, as InDesign's swatches do. How many places changed.
pub fn recolor(doc: &mut Document, old: Rgba, new: Rgba) -> usize {
    let mut n = 0;
    for master in [false, true] {
        for page in doc.page_list_mut(master).iter_mut() {
            for layer in &mut page.layers {
                layer.walk_mut(&mut |node| match &mut node.kind {
                    Kind::Shape(s) => {
                        fix_paint(&mut s.fill, old, new, &mut n);
                        fix_paint(&mut s.stroke.paint, old, new, &mut n);
                    }
                    Kind::Text(t) => {
                        fix_paint(&mut t.fill, old, new, &mut n);
                        fix_paint(&mut t.stroke.paint, old, new, &mut n);
                    }
                    _ => {}
                });
            }
        }
    }
    for story in &mut doc.stories {
        for para in &mut story.paras {
            for run in &mut para.runs {
                fix(&mut run.fmt.color, old, new, &mut n);
            }
        }
    }
    n
}

impl crate::app::App {
    /// PRESSCRAFT_TEST=printspots: a spot ink in Muestras, painted on the page's rectangle (its
    /// fill) and circle (its stroke), before Imprimir opens.
    pub(crate) fn test_spot_ink(&mut self) {
        let ink = Rgba::hex(0xE4572E);
        let Some(tab) = self.tab_mut() else { return };
        tab.doc.swatches.push(Swatch { name: "Naranja corporativo".into(), color: ink, cmyk: true, spot: true });
        let page = tab.page;
        if let Some(p) = tab.doc.pages.get_mut(page) {
            for layer in &mut p.layers {
                layer.walk_mut(&mut |node| {
                    let name = node.name.clone();
                    if let Kind::Shape(s) = &mut node.kind {
                        if name == "Rectángulo" {
                            s.fill = Paint::Solid(ink);
                        } else if name == "Círculo" {
                            s.stroke.paint = Paint::Solid(ink);
                            s.stroke.width = s.stroke.width.max(6.0);
                        }
                    }
                });
            }
        }
        tab.touch();
    }
}
