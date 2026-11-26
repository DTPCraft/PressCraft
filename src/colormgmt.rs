//! How a document's colours look, through its colour mode and profile (icc.rs), with moxcms (a
//! colour-management engine in pure Rust):
//! - on screen and in the pictures it exports, a CMYK document shows its colours as they will
//!   print with its printing condition (RGB → CMYK → RGB: a soft proof), a grey document as its
//!   grey profile gives them, and an RGB document in another space (Display P3, Adobe RGB...) as
//!   that space's colours look on an sRGB screen;
//! - the colour editor turns CMYK values into colours (and back) through the document's CMYK
//!   profile, and works out CIE L*a*b* exactly;
//! - an HDR document's colours may be brighter than white: the view's exposure brings them in.
//!
//! The app sets the active document's view every frame (`set_active`); the canvas, the exports,
//! the colour chips and the editor read it from here.

use crate::model::{ColorMode, Document, Rgba};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// A 3-D table from sRGB to the colours a document shows (33 steps a side, linear between).
pub struct Lut3 {
    n: usize,
    data: Vec<[f32; 3]>,
}

impl Lut3 {
    /// The table of `f`, which turns a run of sRGB colours (16 bits, 3 channels each) into the
    /// colours to show (the same).
    fn build(f: impl Fn(&[u16], &mut [u16]) -> bool) -> Option<Lut3> {
        let n = 33usize;
        let mut src = Vec::with_capacity(n * n * n * 3);
        for r in 0..n {
            for g in 0..n {
                for b in 0..n {
                    let q = |i: usize| ((i as f64 / (n - 1) as f64) * 65535.0).round() as u16;
                    src.extend([q(r), q(g), q(b)]);
                }
            }
        }
        let mut dst = vec![0u16; src.len()];
        if !f(&src, &mut dst) {
            return None;
        }
        let data = dst.chunks_exact(3).map(|c| [c[0] as f32 / 65535.0, c[1] as f32 / 65535.0, c[2] as f32 / 65535.0]).collect();
        Some(Lut3 { n, data })
    }

    /// Black point compensation: the darkest colour the table gives is taken back to black (and
    /// everything above it in proportion), so shadows keep their detail instead of greying.
    fn compensate_black(&mut self) {
        let k = self.data[0];
        let b = k[0].min(k[1]).min(k[2]);
        if !(0.0..0.6).contains(&b) || b < 1e-4 {
            return;
        }
        for c in &mut self.data {
            for v in c.iter_mut() {
                *v = ((*v - b) / (1.0 - b)).clamp(0.0, 1.0);
            }
        }
    }

    /// The colour shown for an sRGB colour (0..1 each).
    pub fn map(&self, rgb: [f32; 3]) -> [f32; 3] {
        let m = (self.n - 1) as f32;
        let idx = |v: f32| {
            let x = v.clamp(0.0, 1.0) * m;
            let i = (x.floor() as usize).min(self.n - 2);
            (i, x - i as f32)
        };
        let ((r0, fr), (g0, fg), (b0, fb)) = (idx(rgb[0]), idx(rgb[1]), idx(rgb[2]));
        let at = |r: usize, g: usize, b: usize| self.data[(r * self.n + g) * self.n + b];
        let mut out = [0.0f32; 3];
        for (dr, wr) in [(0, 1.0 - fr), (1, fr)] {
            for (dg, wg) in [(0, 1.0 - fg), (1, fg)] {
                for (db, wb) in [(0, 1.0 - fb), (1, fb)] {
                    let w = wr * wg * wb;
                    if w == 0.0 {
                        continue;
                    }
                    let c = at(r0 + dr, g0 + dg, b0 + db);
                    out[0] += c[0] * w;
                    out[1] += c[1] * w;
                    out[2] += c[2] * w;
                }
            }
        }
        out
    }

    /// Every pixel of a picture shown through the table.
    pub fn map_pixmap(&self, pm: &mut tiny_skia::Pixmap) {
        // Each 8-bit value's place in the table, worked out once.
        let m = (self.n - 1) as f32;
        let steps: Vec<(usize, f32)> = (0..256)
            .map(|v| {
                let x = v as f32 / 255.0 * m;
                let i = (x.floor() as usize).min(self.n - 2);
                (i, x - i as f32)
            })
            .collect();
        let n = self.n;
        let data = &self.data;
        for px in pm.pixels_mut() {
            let a = px.alpha();
            if a == 0 {
                continue;
            }
            let (r, g, b) = if a == 255 {
                (px.red(), px.green(), px.blue())
            } else {
                let un = |c: u8| ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
                (un(px.red()), un(px.green()), un(px.blue()))
            };
            let ((r0, fr), (g0, fg), (b0, fb)) = (steps[r as usize], steps[g as usize], steps[b as usize]);
            let mut o = [0.0f32; 3];
            for (dr, wr) in [(0, 1.0 - fr), (1, fr)] {
                for (dg, wg) in [(0, 1.0 - fg), (1, fg)] {
                    let base = ((r0 + dr) * n + g0 + dg) * n + b0;
                    let (c0, c1) = (data[base], data[base + 1]);
                    let (w0, w1) = (wr * wg * (1.0 - fb), wr * wg * fb);
                    o[0] += c0[0] * w0 + c1[0] * w1;
                    o[1] += c0[1] * w0 + c1[1] * w1;
                    o[2] += c0[2] * w0 + c1[2] * w1;
                }
            }
            let af = a as f32 / 255.0;
            let q = |v: f32| (v.clamp(0.0, 1.0) * af * 255.0 + 0.5) as u8;
            if let Some(c) = tiny_skia::PremultipliedColorU8::from_rgba(q(o[0]), q(o[1]), q(o[2]), a) {
                *px = c;
            }
        }
    }
}

/// How the active document's colours reach the screen.
#[derive(Clone, Default)]
pub struct View {
    /// The soft proof or the conversion to the screen, when the document needs one.
    pub lut: Option<Arc<Lut3>>,
    /// HDR: stops of exposure (colours above white come in below 0).
    pub exposure: f32,
    pub hdr: bool,
    /// The CMYK profile CMYK values go through (a CMYK document's own, else its CMYK working
    /// space).
    pub cmyk: Option<String>,
    /// How colours are converted (the document's colour settings).
    pub intent: crate::model::RenderIntent,
}

type LutKey = (ColorMode, String, crate::model::RenderIntent, bool);
type CmykX = (Arc<moxcms::Transform16BitExecutor>, Arc<moxcms::Transform16BitExecutor>);

thread_local! {
    static LUTS: RefCell<HashMap<LutKey, Option<Arc<Lut3>>>> = RefCell::new(HashMap::new());
    static ACTIVE: RefCell<View> = RefCell::new(View::default());
    static EXPOSE: Cell<Option<f32>> = const { Cell::new(None) };
    static CMYK_X: RefCell<HashMap<(String, crate::model::RenderIntent), Option<CmykX>>> = RefCell::new(HashMap::new());
}

fn opts(intent: moxcms::RenderingIntent) -> moxcms::TransformOptions {
    moxcms::TransformOptions { rendering_intent: intent, ..Default::default() }
}

/// The document's rendering intent as moxcms names it.
fn mox(i: crate::model::RenderIntent) -> moxcms::RenderingIntent {
    use crate::model::RenderIntent as R;
    match i {
        R::RelativeColorimetric => moxcms::RenderingIntent::RelativeColorimetric,
        R::AbsoluteColorimetric => moxcms::RenderingIntent::AbsoluteColorimetric,
        R::Perceptual => moxcms::RenderingIntent::Perceptual,
        R::Saturation => moxcms::RenderingIntent::Saturation,
    }
}

/// The table a document of `mode` with `profile` shows its colours through (none when its
/// colours show as they are: sRGB, CIE L*a*b*, HDR), with the default colour settings.
pub fn lut_for(mode: ColorMode, profile: &str) -> Option<Arc<Lut3>> {
    lut_with(mode, profile, crate::model::RenderIntent::RelativeColorimetric, true)
}

/// The same with a rendering intent and black point compensation.
pub fn lut_with(mode: ColorMode, profile: &str, intent: crate::model::RenderIntent, bpc: bool) -> Option<Arc<Lut3>> {
    if matches!(mode, ColorMode::Lab | ColorMode::Hdr) || profile == crate::icc::SRGB {
        return None;
    }
    let key = (mode, profile.to_string(), intent, bpc);
    if let Some(l) = LUTS.with(|m| m.borrow().get(&key).cloned()) {
        return l;
    }
    let built = (|| {
        use moxcms::{ColorProfile, Layout, RenderingIntent};
        let doc = crate::icc::load(profile)?;
        let srgb = ColorProfile::new_srgb();
        // Absolute colorimetric also shows the paper's tone on the screen; the others show it
        // white.
        let back_intent = if intent == crate::model::RenderIntent::AbsoluteColorimetric { RenderingIntent::AbsoluteColorimetric } else { RenderingIntent::RelativeColorimetric };
        match mode {
            // RGB in another space: its numbers are that space's colours, shown on an sRGB screen.
            ColorMode::Rgb => {
                let to = doc.create_transform_16bit(Layout::Rgb, &srgb, Layout::Rgb, opts(back_intent)).ok()?;
                Lut3::build(|s, d| to.transform(s, d).is_ok())
            }
            // CMYK and grey: what printing (or grey) makes of each colour, back on the screen.
            ColorMode::Cmyk | ColorMode::Gray => {
                let lay = if mode == ColorMode::Cmyk { Layout::Rgba } else { Layout::Gray };
                let ch = if mode == ColorMode::Cmyk { 4 } else { 1 };
                let there = srgb.create_transform_16bit(Layout::Rgb, &doc, lay, opts(mox(intent))).or_else(|_| srgb.create_transform_16bit(Layout::Rgb, &doc, lay, opts(RenderingIntent::Perceptual))).ok()?;
                let back = doc.create_transform_16bit(lay, &srgb, Layout::Rgb, opts(back_intent)).ok()?;
                let mut lut = Lut3::build(|s, d| {
                    let mut mid = vec![0u16; s.len() / 3 * ch];
                    there.transform(s, &mut mid).is_ok() && back.transform(&mid, d).is_ok()
                })?;
                if bpc {
                    lut.compensate_black();
                }
                Some(lut)
            }
            _ => None,
        }
    })()
    .map(Arc::new);
    LUTS.with(|m| m.borrow_mut().insert(key, built.clone()));
    built
}

/// How `doc` shows its colours, with the view's HDR exposure.
pub fn view_for(doc: &Document, exposure: f32) -> View {
    let profile = doc.profile.clone().or_else(|| crate::icc::default_for(doc.color_mode));
    let cm = &doc.color_mgmt;
    View {
        lut: profile.as_deref().and_then(|p| lut_with(doc.color_mode, p, cm.intent, cm.black_point)),
        exposure,
        hdr: doc.color_mode == ColorMode::Hdr,
        // CMYK values go through the document's own CMYK profile, or its CMYK working space.
        cmyk: if doc.color_mode == ColorMode::Cmyk { profile } else { cm.cmyk.clone() },
        intent: cm.intent,
    }
}

/// Makes `v` the active document's view (the app does it every frame).
pub fn set_active(v: View) {
    ACTIVE.with(|a| *a.borrow_mut() = v);
}

/// The active document's view.
pub fn active() -> View {
    ACTIVE.with(|a| a.borrow().clone())
}

/// Runs `f` (a drawing) with an HDR exposure applied to every colour drawn (none: as they are).
pub fn with_exposure<R>(exposure: Option<f32>, f: impl FnOnce() -> R) -> R {
    let was = EXPOSE.with(|e| e.replace(exposure));
    let r = f();
    EXPOSE.with(|e| e.set(was));
    r
}

/// Sets the HDR exposure colours are drawn with from now on; returns the one there was.
pub fn swap_exposure(exposure: Option<f32>) -> Option<f32> {
    EXPOSE.with(|e| e.replace(exposure))
}

/// A colour as it is drawn: brightened or darkened by the HDR exposure being drawn with.
#[inline]
pub fn exposed(c: Rgba) -> Rgba {
    match EXPOSE.with(|e| e.get()) {
        Some(ev) if ev != 0.0 => {
            let k = 2f32.powf(ev);
            Rgba { r: c.r * k, g: c.g * k, b: c.b * k, a: c.a }
        }
        _ => c,
    }
}

/// A colour as the active document shows it on screen (the colour chips and the editor's tracks).
pub fn screen(c: Rgba) -> Rgba {
    ACTIVE.with(|a| {
        let v = a.borrow();
        let mut c = c;
        if v.hdr && v.exposure != 0.0 {
            let k = 2f32.powf(v.exposure);
            c = Rgba { r: c.r * k, g: c.g * k, b: c.b * k, a: c.a };
        }
        if let Some(l) = &v.lut {
            let m = l.map([c.r, c.g, c.b]);
            c = Rgba { r: m[0], g: m[1], b: m[2], a: c.a };
        }
        c
    })
}

/// A picture of the active document (the canvas, an export) shown through its view.
pub fn proof_pixmap(v: &View, pm: &mut tiny_skia::Pixmap) {
    if let Some(l) = &v.lut {
        l.map_pixmap(pm);
    }
}

fn cmyk_transforms(profile: &str) -> Option<CmykX> {
    let intent = ACTIVE.with(|a| a.borrow().intent);
    let key = (profile.to_string(), intent);
    if let Some(t) = CMYK_X.with(|m| m.borrow().get(&key).cloned()) {
        return t;
    }
    let t = (|| {
        use moxcms::{ColorProfile, Layout, RenderingIntent};
        let doc = crate::icc::load(profile)?;
        let srgb = ColorProfile::new_srgb();
        let to_rgb = doc.create_transform_16bit(Layout::Rgba, &srgb, Layout::Rgb, opts(RenderingIntent::RelativeColorimetric)).ok()?;
        // RGB → CMYK with the document's rendering intent (Perceptual when the profile has none
        // for it).
        let to_cmyk = srgb.create_transform_16bit(Layout::Rgb, &doc, Layout::Rgba, opts(mox(intent))).or_else(|_| srgb.create_transform_16bit(Layout::Rgb, &doc, Layout::Rgba, opts(RenderingIntent::Perceptual))).ok()?;
        Some((to_rgb, to_cmyk))
    })();
    CMYK_X.with(|m| m.borrow_mut().insert(key, t.clone()));
    t
}

/// The colour CMYK values (0..1) make with the active document's CMYK profile (or the simple
/// formula without one).
pub fn cmyk_to_rgb(v: [f32; 4]) -> Rgba {
    let profile = ACTIVE.with(|a| a.borrow().cmyk.clone());
    if let Some((to_rgb, _)) = profile.as_deref().and_then(cmyk_transforms) {
        let src: Vec<u16> = v.iter().map(|x| (x.clamp(0.0, 1.0) * 65535.0).round() as u16).collect();
        let mut dst = [0u16; 3];
        if to_rgb.transform(&src, &mut dst).is_ok() {
            return Rgba { r: dst[0] as f32 / 65535.0, g: dst[1] as f32 / 65535.0, b: dst[2] as f32 / 65535.0, a: 1.0 };
        }
    }
    Rgba::from_cmyk(v)
}

thread_local! {
    /// Colours with the values they were defined with (the document in front's, and those typed
    /// since), by their RGB.
    static DEFS: RefCell<HashMap<[u32; 3], crate::model::ColorDef>> = RefCell::new(HashMap::new());
    /// Colours defined since the app last took them into the document.
    static NEW_DEFS: RefCell<Vec<crate::model::ColorDef>> = const { RefCell::new(vec![]) };
}

fn def_key(c: Rgba) -> [u32; 3] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()]
}

/// The values a colour was defined with, when it was (CMYK typed stays exactly what was typed).
pub fn defined(c: Rgba) -> Option<crate::model::ColorDef> {
    DEFS.with(|d| d.borrow().get(&def_key(c)).copied())
}

/// Remembers how a colour was defined (and hands it to the document in front).
pub fn define(d: crate::model::ColorDef) {
    DEFS.with(|m| m.borrow_mut().insert(def_key(d.rgba), d));
    NEW_DEFS.with(|n| n.borrow_mut().push(d));
}

/// The colours defined since the last call (the app keeps them in the document).
pub fn take_new_defs() -> Vec<crate::model::ColorDef> {
    NEW_DEFS.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

/// Makes a document's defined colours known (those already known stay).
pub fn load_defs(defs: &[crate::model::ColorDef]) {
    DEFS.with(|m| {
        let mut m = m.borrow_mut();
        for d in defs {
            m.entry(def_key(d.rgba)).or_insert(*d);
        }
    });
}

/// The CMYK values (0..1) of a colour: those it was defined with, else worked out with the active
/// document's CMYK profile (or the simple formula without one).
pub fn rgb_to_cmyk(c: Rgba) -> [f32; 4] {
    if let Some(d) = defined(c) {
        return d.cmyk;
    }
    let profile = ACTIVE.with(|a| a.borrow().cmyk.clone());
    if let Some((_, to_cmyk)) = profile.as_deref().and_then(cmyk_transforms) {
        let src = [c.r, c.g, c.b].map(|x| (x.clamp(0.0, 1.0) * 65535.0).round() as u16);
        let mut dst = [0u16; 4];
        if to_cmyk.transform(&src, &mut dst).is_ok() {
            return dst.map(|x| x as f32 / 65535.0);
        }
    }
    c.to_cmyk()
}

// ---------------------------------------------------------------------------------------------
// CIE L*a*b* (D50, as ICC profiles use it)

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_gamma(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB's primaries to XYZ, adapted to D50 (Bradford).
const RGB_TO_XYZ50: [[f32; 3]; 3] = [[0.436_074_7, 0.385_064_9, 0.143_080_4], [0.222_504_5, 0.716_878_6, 0.060_616_9], [0.013_932_2, 0.097_104_5, 0.714_173_3]];
const XYZ50_TO_RGB: [[f32; 3]; 3] = [[3.134_051_3, -1.617_385, -0.490_620_6], [-0.978_795_6, 1.916_254_2, 0.033_442_4], [0.071_976_6, -0.228_991_3, 1.405_386_1]];
const WHITE50: [f32; 3] = [0.964_22, 1.0, 0.825_21];

/// L* (0..100), a* and b* (about -128..127) of a colour.
pub fn rgb_to_lab(c: Rgba) -> [f32; 3] {
    let l = [to_linear(c.r.clamp(0.0, 1.0)), to_linear(c.g.clamp(0.0, 1.0)), to_linear(c.b.clamp(0.0, 1.0))];
    let xyz: Vec<f32> = (0..3).map(|i| RGB_TO_XYZ50[i][0] * l[0] + RGB_TO_XYZ50[i][1] * l[1] + RGB_TO_XYZ50[i][2] * l[2]).collect();
    let f = |t: f32| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let (fx, fy, fz) = (f(xyz[0] / WHITE50[0]), f(xyz[1] / WHITE50[1]), f(xyz[2] / WHITE50[2]));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// The colour of L*, a*, b* (out-of-gamut colours come back clipped to sRGB).
pub fn lab_to_rgb(lab: [f32; 3]) -> Rgba {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let inv = |f: f32| if f.powi(3) > 216.0 / 24389.0 { f.powi(3) } else { (116.0 * f - 16.0) / (24389.0 / 27.0) };
    let xyz = [inv(fx) * WHITE50[0], if lab[0] > 8.0 { fy.powi(3) } else { lab[0] / (24389.0 / 27.0) } * WHITE50[1], inv(fz) * WHITE50[2]];
    let lin: Vec<f32> = (0..3).map(|i| XYZ50_TO_RGB[i][0] * xyz[0] + XYZ50_TO_RGB[i][1] * xyz[1] + XYZ50_TO_RGB[i][2] * xyz[2]).collect();
    Rgba { r: to_gamma(lin[0].clamp(0.0, 1.0)), g: to_gamma(lin[1].clamp(0.0, 1.0)), b: to_gamma(lin[2].clamp(0.0, 1.0)), a: 1.0 }
}
