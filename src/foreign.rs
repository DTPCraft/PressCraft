//! Opening other programs' files as editable PressCraft documents: PDF and Adobe Illustrator
//! (`.ai`, PDF inside) through pdfread.rs — paths with their fills, strokes and gradients,
//! pictures, text as editable artistic text, layers (optional content), opacity and blend
//! modes, clipping — and VectorCraft (`.vectorcraft`) and TraceDraw (`.tdraw`) drawings, their
//! layers, groups, paths, fills, strokes, gradients, opacity and pictures.

use crate::model::*;
use crate::pdfread as pr;
use kurbo::{Affine, BezPath, Point, Rect, Shape as _};

/// A blend mode by its PDF (and SVG/CSS) name.
pub fn blend_named(n: &str) -> Blend {
    match n.to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
        "multiply" => Blend::Multiply,
        "screen" => Blend::Screen,
        "overlay" => Blend::Overlay,
        "darken" => Blend::Darken,
        "lighten" => Blend::Lighten,
        "colordodge" => Blend::ColorDodge,
        "colorburn" => Blend::ColorBurn,
        "hardlight" => Blend::HardLight,
        "softlight" => Blend::SoftLight,
        "difference" => Blend::Difference,
        "exclusion" => Blend::Exclusion,
        "hue" => Blend::Hue,
        "saturation" => Blend::Saturation,
        "color" => Blend::Color,
        "luminosity" => Blend::Luminosity,
        _ => Blend::Normal,
    }
}

fn rgba(c: [f32; 4], alpha: f32) -> Rgba {
    Rgba { r: c[0], g: c[1], b: c[2], a: (c[3] * alpha).clamp(0.0, 1.0) }
}

/// A PDF paint as a PressCraft one, gradients placed in the shape's own box `bb`.
fn paint_of(p: &pr::Paint, alpha: f32, bb: Rect) -> Paint {
    let unit = |q: Point| [(q.x - bb.x0) / bb.width().max(1e-6), (q.y - bb.y0) / bb.height().max(1e-6)];
    let stops = |s: &[(f32, [f32; 4])]| -> Vec<(f32, Rgba)> { s.iter().map(|(t, c)| (*t, rgba(*c, alpha))).collect() };
    match p {
        pr::Paint::Color(c) => Paint::Solid(rgba(*c, alpha)),
        pr::Paint::Axial { from, to, stops: s } if s.len() >= 2 => Paint::Linear(Gradient { stops: stops(s), start: unit(*from), end: unit(*to), mids: vec![] }),
        pr::Paint::Radial { c1, r1, stops: s, .. } if s.len() >= 2 => Paint::Radial(Gradient { stops: stops(s), start: unit(*c1), end: unit(*c1 + kurbo::Vec2::new(r1.max(0.01), 0.0)), mids: vec![] }),
        pr::Paint::Axial { stops: s, .. } | pr::Paint::Radial { stops: s, .. } => Paint::Solid(rgba(s.first().map(|x| x.1).unwrap_or([0.5, 0.5, 0.5, 1.0]), alpha)),
    }
}

/// Whether a clip is the whole page (or more): nothing to keep.
fn whole_page(clip: &BezPath, w: f64, h: f64) -> bool {
    let b = clip.bounding_box();
    b.x0 <= 0.5 && b.y0 <= 0.5 && b.x1 >= w - 0.5 && b.y1 >= h - 0.5 && clip.elements().len() <= 6
}

/// One page item as a node (`next` gives ids).
fn item_node(it: &pr::Item, next: &mut u64) -> Option<Node> {
    *next += 1;
    let id = *next;
    match it {
        pr::Item::Path(p) => {
            let bb = p.path.bounding_box();
            if !bb.is_finite() {
                return None;
            }
            // One opacity for the object when its fill and stroke agree; else each in its paint.
            let same = (p.fill_alpha - p.stroke_alpha).abs() < 0.002 || p.fill.is_none() || p.stroke.is_none();
            let node_alpha = if same { if p.fill.is_some() { p.fill_alpha } else { p.stroke_alpha } } else { 1.0 };
            let (fa, sa) = if same { (1.0, 1.0) } else { (p.fill_alpha, p.stroke_alpha) };
            let fill = p.fill.as_ref().map(|f| paint_of(f, fa, bb)).unwrap_or(Paint::None);
            let stroke = match &p.stroke {
                Some(s) => {
                    let w = s.width.max(0.01);
                    StrokeStyle {
                        paint: paint_of(&s.paint, sa, bb),
                        width: s.width,
                        cap: match s.cap {
                            1 => Cap::Round,
                            2 => Cap::Square,
                            _ => Cap::Butt,
                        },
                        join: match s.join {
                            1 => Join::Round,
                            2 => Join::Bevel,
                            _ => Join::Miter,
                        },
                        miter: s.miter.clamp(1.0, 50.0),
                        dash: if s.dash.iter().any(|d| *d > 0.0) { s.dash.iter().map(|d| d / w).collect() } else { vec![] },
                        ..Default::default()
                    }
                }
                None => StrokeStyle::default(),
            };
            let mut n = Node::new(id, "Trazado", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&p.path)), fill, stroke, xf: Xf::default(), frame: false }));
            n.opacity = node_alpha;
            n.blend = blend_named(&p.blend);
            Some(n)
        }
        pr::Item::Image(im) => {
            let pm = crate::fileio::pixmap_from_rgba(im.w, im.h, &im.rgba)?;
            let xf = im.xf * Affine::scale_non_uniform(1.0 / im.w.max(1) as f64, 1.0 / im.h.max(1) as f64);
            let mut n = Node::new(id, "Imagen", Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::from(xf), source: None }));
            n.opacity = im.alpha;
            n.blend = blend_named(&im.blend);
            Some(n)
        }
        pr::Item::Text(_) => None,
    }
}

/// A text run as editable artistic text (its story added to `doc`).
fn text_node(doc: &mut Document, t: &pr::TextItem) -> Option<Node> {
    let text = t.text.trim_end().to_string();
    if text.is_empty() {
        return None;
    }
    let color = match &t.fill {
        pr::Paint::Color(c) => rgba(*c, 1.0),
        pr::Paint::Axial { stops, .. } | pr::Paint::Radial { stops, .. } => rgba(stops.first().map(|s| s.1).unwrap_or([0.0, 0.0, 0.0, 1.0]), 1.0),
    };
    let style = match (t.bold, t.italic) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        _ => "Regular",
    };
    let family = if t.family.trim().is_empty() || t.family == "Type3" { crate::text::DEFAULT_FAMILY.to_string() } else { t.family.clone() };
    let fmt = CharFmt { family, style: style.into(), size: t.size.clamp(0.5, 2000.0), color, ..CharFmt::default() };
    let sid = doc.new_id();
    let id = doc.new_id();
    doc.stories.push(Story { id: sid, paras: vec![Para::new(&text, "[Párrafo básico]", fmt.clone(), ParaFmt::default())], frames: vec![id] });
    let xf = t.xf * Affine::translate((0.0, -fmt.size * 0.9));
    let td = TextData { kind: TextKind::Artistic, w: t.advance.max(fmt.size), h: fmt.size * 1.2, xf: Xf::from(xf), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
    let short: String = text.chars().take(32).collect();
    let mut n = Node::new(id, &format!("Texto: {short}"), Kind::Text(td));
    n.opacity = t.alpha;
    n.blend = blend_named(&t.blend);
    Some(n)
}

/// A PDF or Illustrator file as a document: each page with its layers.
pub fn import_pdf(bytes: &[u8], title: &str) -> Result<Document, String> {
    let pdf = pr::parse(bytes)?;
    let first = pdf.pages.first().ok_or("el PDF no tiene páginas")?;
    let many = pdf.pages.len() > 1;
    let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
        title: title.into(),
        kind: if many { DocKind::Layout } else { DocKind::Vector },
        w: first.width.max(1.0),
        h: first.height.max(1.0),
        pages: pdf.pages.len().clamp(1, 2000),
        facing: false,
        margins: 0.0,
        columns: 1,
        gutter: 0.0,
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Mm,
        color: ColorMode::Rgb,
        profile: None,
        transparent: false,
    });
    let mut next = doc.next_id.max(1) + 1_000;
    for (pi, page) in pdf.pages.iter().enumerate().take(2000) {
        // Layers: the PDF's own (optional content), the rest in the first layer.
        let mut layers: Vec<Node> = vec![];
        let mut base_layer: Node = doc.pages.get(pi).and_then(|p| p.layers.first().cloned()).unwrap_or_else(|| Node::new(0, "Capa 1", Kind::Group));
        base_layer.children.clear();
        for (i, name) in page.layers.iter().enumerate() {
            next += 1;
            let mut l = Node::new(next, name, Kind::Group);
            l.visible = page.layer_visible.get(i).copied().unwrap_or(true);
            layers.push(l);
        }
        // Items in order, those with the same clip gathered in one clipping frame.
        let mut current: Option<(Option<usize>, BezPath, Vec<Node>)> = None;
        let flush = |cur: &mut Option<(Option<usize>, BezPath, Vec<Node>)>, layers: &mut Vec<Node>, base: &mut Node, next: &mut u64| {
            if let Some((layer, clip, kids)) = cur.take() {
                if kids.is_empty() {
                    return;
                }
                *next += 1;
                let mut frame = Node::new(*next, "Máscara de recorte", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&clip)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: false }));
                frame.children = kids;
                match layer.and_then(|l| layers.get_mut(l)) {
                    Some(l) => l.children.push(frame),
                    None => base.children.push(frame),
                }
            }
        };
        for it in &page.items {
            let (layer, clip) = match it {
                pr::Item::Path(p) => (p.layer, p.clip.clone()),
                pr::Item::Image(i) => (i.layer, i.clip.clone()),
                pr::Item::Text(t) => (t.layer, t.clip.clone()),
            };
            let node = match it {
                pr::Item::Text(t) => text_node(&mut doc, t),
                other => item_node(other, &mut next),
            };
            let Some(node) = node else { continue };
            let clip = clip.filter(|c| !whole_page(c, page.width, page.height) && c.elements().len() >= 2);
            match clip {
                Some(c) => {
                    let same = current.as_ref().is_some_and(|(l, cc, _)| *l == layer && cc.elements() == c.elements());
                    if !same {
                        flush(&mut current, &mut layers, &mut base_layer, &mut next);
                        current = Some((layer, c, vec![]));
                    }
                    if let Some((_, _, kids)) = current.as_mut() {
                        kids.push(node);
                    }
                }
                None => {
                    flush(&mut current, &mut layers, &mut base_layer, &mut next);
                    match layer.and_then(|l| layers.get_mut(l)) {
                        Some(l) => l.children.push(node),
                        None => base_layer.children.push(node),
                    }
                }
            }
        }
        flush(&mut current, &mut layers, &mut base_layer, &mut next);
        if let Some(pg) = doc.pages.get_mut(pi) {
            pg.w = page.width.max(1.0);
            pg.h = page.height.max(1.0);
            pg.keep_own_setup();
            let mut all = vec![];
            if !base_layer.children.is_empty() || layers.is_empty() {
                all.push(base_layer);
            }
            all.extend(layers);
            pg.layers = all;
        }
    }
    doc.next_id = next + 1;
    Ok(doc)
}

// ---------------------------------------------------------------------------------------------
// VectorCraft and TraceDraw (JSON drawings)

fn num(v: &serde_json::Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

/// A colour written as «#rrggbb», «#rrggbbaa», {r,g,b,a} (0..1 or 0..255) or [r,g,b,(a)].
fn json_color(v: &serde_json::Value) -> Option<Rgba> {
    if let Some(s) = v.as_str() {
        return Rgba::parse_hex(s.trim_start_matches('#'));
    }
    if let Some(a) = v.as_array() {
        let f: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
        if f.len() >= 3 {
            let k = if f.iter().take(3).any(|x| *x > 1.0) { 255.0 } else { 1.0 };
            return Some(Rgba { r: (f[0] / k) as f32, g: (f[1] / k) as f32, b: (f[2] / k) as f32, a: f.get(3).map(|x| if *x > 1.0 { x / 255.0 } else { *x }).unwrap_or(1.0) as f32 });
        }
    }
    if v.is_object() {
        if let Some(c) = v.get("cmyk").and_then(|c| c.as_array()) {
            let f: Vec<f32> = c.iter().filter_map(|x| x.as_f64().map(|x| if x > 1.0 { x / 100.0 } else { x } as f32)).collect();
            if f.len() == 4 {
                return Some(Rgba::from_cmyk([f[0], f[1], f[2], f[3]]));
            }
        }
        for key in ["rgb", "rgba", "color", "hex", "value"] {
            if let Some(c) = v.get(key).and_then(json_color) {
                let a = num(v, "alpha").or_else(|| num(v, "opacity")).map(|a| a as f32).unwrap_or(c.a);
                return Some(c.with_a(a));
            }
        }
        if let (Some(r), Some(g), Some(b)) = (num(v, "r"), num(v, "g"), num(v, "b")) {
            let k = if r > 1.0 || g > 1.0 || b > 1.0 { 255.0 } else { 1.0 };
            let a = num(v, "a").or_else(|| num(v, "alpha")).map(|a| if a > 1.0 { a / 255.0 } else { a }).unwrap_or(1.0);
            return Some(Rgba { r: (r / k) as f32, g: (g / k) as f32, b: (b / k) as f32, a: a as f32 });
        }
    }
    None
}

/// A paint written as a colour or a gradient («type»/«kind» linear or radial with stops).
fn json_paint(v: &serde_json::Value) -> Paint {
    if v.is_null() || v.as_bool() == Some(false) {
        return Paint::None;
    }
    let kind = v.get("type").or_else(|| v.get("kind")).and_then(|k| k.as_str()).unwrap_or("").to_ascii_lowercase();
    if kind == "none" {
        return Paint::None;
    }
    if let Some(stops) = v.get("stops").and_then(|s| s.as_array()) {
        let st: Vec<(f32, Rgba)> = stops
            .iter()
            .filter_map(|s| {
                let c = s.get("color").and_then(json_color).or_else(|| json_color(s))?;
                let t = num(s, "offset").or_else(|| num(s, "position")).or_else(|| num(s, "t")).unwrap_or(0.0);
                Some(((if t > 1.0 { t / 100.0 } else { t }) as f32, c))
            })
            .collect();
        if st.len() >= 2 {
            let pt = |k: &str, d: [f64; 2]| v.get(k).and_then(|p| p.as_array()).and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])).unwrap_or(d);
            let radial = kind.contains("radial");
            let g = Gradient { stops: st, start: pt("start", if radial { [0.5, 0.5] } else { [0.0, 0.5] }), end: pt("end", [1.0, 0.5]), mids: vec![] };
            return if radial { Paint::Radial(g) } else { Paint::Linear(g) };
        }
    }
    json_color(v).or_else(|| v.get("color").and_then(json_color)).map(Paint::Solid).unwrap_or(Paint::None)
}

/// A path's subpaths written as anchors with handles: «subpaths»/«paths» of {«anchors»|«points»|
/// «nodes»: [{p|point:[x,y], in, out}], «closed»}, or an SVG path string («d»).
fn json_path(v: &serde_json::Value) -> Option<BezPath> {
    if let Some(d) = v.get("d").and_then(|d| d.as_str()) {
        return BezPath::from_svg(d).ok();
    }
    let subs = v.get("subpaths").or_else(|| v.get("paths")).or_else(|| v.get("contours")).and_then(|s| s.as_array());
    let single;
    let subs: Vec<&serde_json::Value> = match subs {
        Some(s) => s.iter().collect(),
        None => {
            single = v.clone();
            vec![&single]
        }
    };
    let pt = |x: &serde_json::Value| -> Option<Point> {
        if let Some(a) = x.as_array() {
            return Some(Point::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?));
        }
        Some(Point::new(num(x, "x")?, num(x, "y")?))
    };
    let mut b = BezPath::new();
    for s in subs {
        let Some(anchors) = s.get("anchors").or_else(|| s.get("points")).or_else(|| s.get("nodes")).and_then(|a| a.as_array()) else { continue };
        let closed = s.get("closed").and_then(|c| c.as_bool()).unwrap_or(false);
        let nodes: Vec<(Point, Point, Point)> = anchors
            .iter()
            .filter_map(|a| {
                let p = a.get("p").or_else(|| a.get("point")).or_else(|| a.get("pos")).and_then(pt).or_else(|| pt(a))?;
                let i = a.get("in").or_else(|| a.get("handleIn")).or_else(|| a.get("cin")).and_then(pt).unwrap_or(p);
                let o = a.get("out").or_else(|| a.get("handleOut")).or_else(|| a.get("cout")).and_then(pt).unwrap_or(p);
                Some((p, i, o))
            })
            .collect();
        let Some(first) = nodes.first() else { continue };
        b.move_to(first.0);
        let seg = |b: &mut BezPath, a: &(Point, Point, Point), z: &(Point, Point, Point)| {
            if a.2 == a.0 && z.1 == z.0 {
                b.line_to(z.0);
            } else {
                b.curve_to(a.2, z.1, z.0);
            }
        };
        for w in nodes.windows(2) {
            seg(&mut b, &w[0], &w[1]);
        }
        if closed && nodes.len() > 1 {
            seg(&mut b, &nodes[nodes.len() - 1], &nodes[0]);
            b.close_path();
        }
    }
    (!b.elements().is_empty()).then_some(b)
}

/// A transform written as six numbers, or {a,b,c,d,e,f} / {x,y,rotation,scaleX,scaleY}.
fn json_xf(v: Option<&serde_json::Value>) -> Affine {
    let Some(v) = v else { return Affine::IDENTITY };
    if let Some(a) = v.as_array() {
        let f: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
        if f.len() >= 6 {
            return Affine::new([f[0], f[1], f[2], f[3], f[4], f[5]]);
        }
    }
    if let (Some(a), Some(d)) = (num(v, "a"), num(v, "d")) {
        return Affine::new([a, num(v, "b").unwrap_or(0.0), num(v, "c").unwrap_or(0.0), d, num(v, "e").or_else(|| num(v, "tx")).unwrap_or(0.0), num(v, "f").or_else(|| num(v, "ty")).unwrap_or(0.0)]);
    }
    let (x, y) = (num(v, "x").unwrap_or(0.0), num(v, "y").unwrap_or(0.0));
    let r = num(v, "rotation").or_else(|| num(v, "rotate")).unwrap_or(0.0).to_radians();
    let (sx, sy) = (num(v, "scaleX").or_else(|| num(v, "sx")).unwrap_or(1.0), num(v, "scaleY").or_else(|| num(v, "sy")).unwrap_or(1.0));
    Affine::translate((x, y)) * Affine::rotate(r) * Affine::scale_non_uniform(sx, sy)
}

/// One element of a JSON drawing (and what it holds) as nodes.
fn json_node(v: &serde_json::Value, parent: Affine, images: &dyn Fn(&str) -> Option<tiny_skia::Pixmap>, next: &mut u64, depth: usize, out: &mut Vec<Node>) {
    if depth > 64 || out.len() > 200_000 {
        return;
    }
    let xf = parent * json_xf(v.get("transform").or_else(|| v.get("xf")).or_else(|| v.get("matrix")));
    let kind = v.get("type").or_else(|| v.get("kind")).and_then(|k| k.as_str()).unwrap_or("").to_ascii_lowercase();
    let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
    let opacity = num(v, "opacity").map(|o| if o > 1.0 { o / 100.0 } else { o } as f32).unwrap_or(1.0);
    let visible = v.get("visible").and_then(|b| b.as_bool()).unwrap_or(!v.get("hidden").and_then(|b| b.as_bool()).unwrap_or(false));
    let blend = v.get("blend").or_else(|| v.get("blendMode")).and_then(|b| b.as_str()).map(blend_named).unwrap_or(Blend::Normal);
    let kids = v.get("children").or_else(|| v.get("layers")).or_else(|| v.get("items")).or_else(|| v.get("shapes")).and_then(|c| c.as_array());
    let finish = |mut n: Node| -> Node {
        n.opacity = opacity.clamp(0.0, 1.0);
        n.visible = visible;
        n.blend = blend;
        n
    };
    // Groups and layers: what they hold.
    if kind.contains("group") || kind == "layer" || (kids.is_some() && json_path(v).is_none()) {
        let mut inner = vec![];
        for c in kids.into_iter().flatten() {
            json_node(c, xf, images, next, depth + 1, &mut inner);
        }
        if inner.is_empty() {
            return;
        }
        *next += 1;
        let mut g = Node::new(*next, if name.is_empty() { "Grupo" } else { &name }, Kind::Group);
        g.children = inner;
        out.push(finish(g));
        return;
    }
    // Pictures: by key into the file's pictures, or written inline as data.
    if kind.contains("image") || kind.contains("bitmap") || kind.contains("picture") {
        let key = v.get("key").or_else(|| v.get("image")).or_else(|| v.get("src")).or_else(|| v.get("ref")).and_then(|k| k.as_str()).unwrap_or("");
        if let Some(pm) = images(key) {
            let (w, h) = (num(v, "width").unwrap_or(pm.width() as f64), num(v, "height").unwrap_or(pm.height() as f64));
            let a = xf * Affine::scale_non_uniform(w / pm.width().max(1) as f64, h / pm.height().max(1) as f64);
            *next += 1;
            let n = Node::new(*next, if name.is_empty() { "Imagen" } else { &name }, Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::from(a), source: None }));
            out.push(finish(n));
        }
        return;
    }
    // Shapes: a path, or a rectangle or ellipse given by its box.
    let mut path = json_path(v.get("path").unwrap_or(v)).or_else(|| json_path(v));
    if path.is_none() {
        let (x, y, w, h) = (num(v, "x").unwrap_or(0.0), num(v, "y").unwrap_or(0.0), num(v, "width").or_else(|| num(v, "w")), num(v, "height").or_else(|| num(v, "h")));
        if let (Some(w), Some(h)) = (w, h) {
            let r = Rect::new(x, y, x + w, y + h);
            path = Some(if kind.contains("ellipse") || kind.contains("circle") {
                kurbo::Ellipse::from_rect(r).to_path(0.05)
            } else {
                let rad = num(v, "radius").or_else(|| num(v, "cornerRadius")).unwrap_or(0.0);
                kurbo::RoundedRect::from_rect(r, rad).to_path(0.05)
            });
        }
    }
    let Some(mut p) = path else {
        for c in kids.into_iter().flatten() {
            json_node(c, xf, images, next, depth + 1, out);
        }
        return;
    };
    p.apply_affine(xf);
    // Fills and strokes: one each, or a list («appearance»), the first of each kind.
    let mut fill = v.get("fill").map(json_paint).unwrap_or(Paint::None);
    let mut stroke = StrokeStyle::default();
    let read_stroke = |s: &serde_json::Value| -> StrokeStyle {
        let paint = s.get("paint").or_else(|| s.get("color")).map(json_paint).unwrap_or_else(|| json_paint(s));
        let w = num(s, "width").or_else(|| num(s, "weight")).unwrap_or(1.0) * xf.determinant().abs().sqrt();
        StrokeStyle {
            paint,
            width: w,
            cap: match s.get("cap").and_then(|c| c.as_str()).unwrap_or("") {
                "round" => Cap::Round,
                "square" => Cap::Square,
                _ => Cap::Butt,
            },
            join: match s.get("join").and_then(|c| c.as_str()).unwrap_or("") {
                "round" => Join::Round,
                "bevel" => Join::Bevel,
                _ => Join::Miter,
            },
            dash: s.get("dash").or_else(|| s.get("dashes")).and_then(|d| d.as_array()).map(|d| d.iter().filter_map(|x| x.as_f64()).map(|x| x / w.max(0.01)).collect()).unwrap_or_default(),
            ..Default::default()
        }
    };
    if let Some(s) = v.get("stroke").filter(|s| !s.is_null()) {
        stroke = read_stroke(s);
    }
    let mut extra = vec![];
    if let Some(app) = v.get("appearance").and_then(|a| a.as_array()) {
        let (mut got_fill, mut got_stroke) = (!fill.is_none(), stroke.visible());
        for item in app {
            let k = item.get("type").or_else(|| item.get("kind")).and_then(|k| k.as_str()).unwrap_or("").to_ascii_lowercase();
            if k.contains("stroke") {
                let st = read_stroke(item.get("paint").map(|_| item).unwrap_or(item));
                if got_stroke {
                    extra.push(Appearance::Stroke(st));
                } else {
                    stroke = st;
                    got_stroke = true;
                }
            } else {
                let f = json_paint(item.get("paint").unwrap_or(item));
                if got_fill {
                    extra.push(Appearance::Fill(f));
                } else {
                    fill = f;
                    got_fill = true;
                }
            }
        }
    }
    // Gradients in the box the shape fills (their points are in its units already, 0..1).
    *next += 1;
    let mut n = Node::new(*next, if name.is_empty() { "Trazado" } else { &name }, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&p)), fill, stroke, xf: Xf::default(), frame: false }));
    n.appearance = extra;
    out.push(finish(n));
}

/// A VectorCraft drawing (JSON, its pictures as PNG data after it) or a TraceDraw drawing
/// (gzipped JSON) as a document: its artboards or pages, layers, groups and shapes.
pub fn import_json_drawing(bytes: &[u8], title: &str) -> Result<Document, String> {
    // TraceDraw: gzip.
    let data: Vec<u8> = if bytes.starts_with(&[0x1F, 0x8B]) {
        let mut d = flate2_gunzip(bytes).ok_or("el dibujo comprimido está dañado")?;
        d.truncate(512 << 20);
        d
    } else {
        bytes.to_vec()
    };
    // VectorCraft keeps its pictures after the JSON: the JSON is the first complete value.
    let mut de = serde_json::Deserializer::from_slice(&data).into_iter::<serde_json::Value>();
    let root = de.next().ok_or("el archivo está vacío")?.map_err(|e| format!("no es un dibujo legible: {e}"))?;
    let json_end = de.byte_offset();
    let tail = &data[json_end.min(data.len())..];
    // Pictures: PNG files one after another in the tail, matched by key in order of their table.
    let mut pngs: Vec<&[u8]> = vec![];
    let mut i = 0;
    while let Some(p) = find(tail, b"\x89PNG\r\n\x1a\n", i) {
        let end = find(tail, b"IEND", p).map(|e| (e + 8).min(tail.len())).unwrap_or(tail.len());
        pngs.push(&tail[p..end]);
        i = end;
    }
    let keys: Vec<String> = root
        .get("images")
        .or_else(|| root.pointer("/document/images"))
        .map(|im| match im {
            serde_json::Value::Object(m) => m.keys().cloned().collect(),
            serde_json::Value::Array(a) => a.iter().filter_map(|x| x.get("key").or_else(|| x.get("id")).and_then(|k| k.as_str()).map(str::to_string)).collect(),
            _ => vec![],
        })
        .unwrap_or_default();
    let inline_images = root.get("images").or_else(|| root.pointer("/document/images")).cloned();
    let images = move |key: &str| -> Option<tiny_skia::Pixmap> {
        // Written inline as base64 data.
        if let Some(src) = inline_images.as_ref().and_then(|m| m.get(key)).and_then(|v| v.as_str().or_else(|| v.get("data").and_then(|d| d.as_str()))) {
            use base64::Engine;
            let b64 = src.rsplit(',').next().unwrap_or(src);
            if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64) {
                if let Ok(img) = image::load_from_memory(&raw) {
                    let i = img.to_rgba8();
                    return crate::fileio::pixmap_from_rgba(i.width(), i.height(), i.as_raw());
                }
            }
        }
        let k = keys.iter().position(|x| x == key).or_else(|| key.parse::<usize>().ok())?;
        let img = image::load_from_memory(pngs.get(k)?).ok()?.to_rgba8();
        crate::fileio::pixmap_from_rgba(img.width(), img.height(), img.as_raw())
    };
    let doc_v = root.get("document").unwrap_or(&root);
    // Pages: TraceDraw's «pages», VectorCraft's «artboards», or the drawing itself.
    let boards: Vec<serde_json::Value> = doc_v.get("pages").or_else(|| doc_v.get("artboards")).and_then(|p| p.as_array()).cloned().unwrap_or_else(|| vec![doc_v.clone()]);
    let mm = |v: &serde_json::Value, k: &str| -> Option<f64> {
        let x = num(v, k)?;
        // TraceDraw measures pages in millimetres.
        let unit = v.get("unit").or_else(|| doc_v.get("unit")).and_then(|u| u.as_str()).unwrap_or("");
        Some(if unit == "mm" || (bytes.starts_with(&[0x1F, 0x8B]) && unit.is_empty()) { x * 72.0 / 25.4 } else { x })
    };
    let size = |b: &serde_json::Value| -> (f64, f64) {
        let w = mm(b, "width").or_else(|| mm(b, "w")).or_else(|| b.get("size").and_then(|s| mm(s, "width"))).unwrap_or(595.0);
        let h = mm(b, "height").or_else(|| mm(b, "h")).or_else(|| b.get("size").and_then(|s| mm(s, "height"))).unwrap_or(842.0);
        (w.max(1.0), h.max(1.0))
    };
    let (w0, h0) = size(&boards[0]);
    let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
        title: title.into(),
        kind: DocKind::Vector,
        w: w0,
        h: h0,
        pages: boards.len().clamp(1, 500),
        facing: false,
        margins: 0.0,
        columns: 1,
        gutter: 0.0,
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Mm,
        color: ColorMode::Rgb,
        profile: None,
        transparent: false,
    });
    let mut next = doc.next_id.max(1) + 1_000;
    // Layers shared by every artboard (VectorCraft) or each page's own (TraceDraw).
    let shared = doc_v.get("layers").and_then(|l| l.as_array()).cloned();
    for (pi, b) in boards.iter().enumerate().take(500) {
        let (w, h) = size(b);
        // An artboard placed on a larger canvas: its content moves to the page's corner.
        let origin = Affine::translate((-(num(b, "x").unwrap_or(0.0)), -(num(b, "y").unwrap_or(0.0))));
        let list = b.get("layers").and_then(|l| l.as_array()).cloned().or_else(|| if pi == 0 { shared.clone() } else { None }).unwrap_or_default();
        let mut layers: Vec<Node> = vec![];
        for (li, l) in list.iter().enumerate() {
            let mut inner = vec![];
            let kids = l.get("children").or_else(|| l.get("items")).or_else(|| l.get("shapes")).and_then(|c| c.as_array());
            match kids {
                Some(kids) => {
                    for c in kids {
                        json_node(c, origin, &images, &mut next, 1, &mut inner);
                    }
                }
                None => json_node(l, origin, &images, &mut next, 1, &mut inner),
            }
            next += 1;
            let name = l.get("name").and_then(|n| n.as_str()).map(str::to_string).unwrap_or_else(|| format!("Capa {}", li + 1));
            let mut layer = Node::new(next, &name, Kind::Group);
            layer.visible = l.get("visible").and_then(|v| v.as_bool()).unwrap_or(true);
            layer.locked = l.get("locked").and_then(|v| v.as_bool()).unwrap_or(false);
            layer.opacity = num(l, "opacity").map(|o| if o > 1.0 { o / 100.0 } else { o } as f32).unwrap_or(1.0);
            layer.children = inner;
            layers.push(layer);
        }
        if let Some(pg) = doc.pages.get_mut(pi) {
            pg.w = w;
            pg.h = h;
            pg.keep_own_setup();
            if !layers.is_empty() {
                pg.layers = layers;
            }
        }
    }
    doc.next_id = next + 1;
    Ok(doc)
}

/// Gzip's members joined (TraceDraw's file).
fn flate2_gunzip(d: &[u8]) -> Option<Vec<u8>> {
    // Header: magic, method, flags, mtime, xfl, os; then the optional parts flags name.
    if d.len() < 18 || d[0] != 0x1F || d[1] != 0x8B || d[2] != 8 {
        return None;
    }
    let flags = d[3];
    let mut i = 10;
    if flags & 4 != 0 {
        let n = *d.get(i)? as usize | (*d.get(i + 1)? as usize) << 8;
        i += 2 + n;
    }
    for bit in [8u8, 16] {
        if flags & bit != 0 {
            while *d.get(i)? != 0 {
                i += 1;
            }
            i += 1;
        }
    }
    if flags & 2 != 0 {
        i += 2;
    }
    miniz_oxide::inflate::decompress_to_vec_with_limit(d.get(i..)?, 512 << 20).ok()
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if n.is_empty() || from >= h.len() {
        return None;
    }
    h[from..].windows(n.len()).position(|w| w == n).map(|p| p + from)
}

/// Opens a file of another program by what it holds: PDF and Illustrator, VectorCraft and
/// TraceDraw. CorelDRAW's own format is closed: it says how to bring the drawing in.
pub fn open_foreign(path: &std::path::Path, bytes: &[u8], title: &str) -> Result<Document, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "cdr" || ext == "cdt" || ext == "cmx" {
        return Err("Los archivos de CorelDRAW usan un formato cerrado. En CorelDRAW (o TraceDraw) guárdalo como PDF, SVG o AI y ábrelo aquí: se conservan capas, trazados, degradados y transparencias.".into());
    }
    if bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return import_pdf(bytes, title);
    }
    if ext == "ai" {
        return Err("Este archivo de Illustrator se guardó sin contenido PDF; en Illustrator, guárdalo con «Crear archivo compatible con PDF».".into());
    }
    import_json_drawing(bytes, title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_drawings_open() {
        let vc = br##"{"format":"vectorcraft","version":4,"document":{"artboards":[{"name":"A","x":0,"y":0,"width":200,"height":100}],"layers":[{"name":"Fondo","children":[{"type":"path","name":"Caja","subpaths":[{"closed":true,"anchors":[{"p":[0,0]},{"p":[100,0]},{"p":[100,50]},{"p":[0,50]}]}],"appearance":[{"type":"fill","paint":{"type":"linear","stops":[{"offset":0,"color":"#ff0000"},{"offset":1,"color":"#0000ff"}]}},{"type":"stroke","paint":{"type":"solid","color":"#000000"},"width":2}],"opacity":0.5}]}]}}"##;
        let d = import_json_drawing(vc, "vc").unwrap();
        let shape = d.pages[0].layers[0].children.first().unwrap();
        assert_eq!(d.pages[0].layers[0].name, "Fondo");
        assert!((shape.opacity - 0.5).abs() < 1e-6);
        match &shape.kind {
            Kind::Shape(s) => {
                assert!(matches!(s.fill, Paint::Linear(_)));
                assert!((s.stroke.width - 2.0).abs() < 1e-9);
            }
            _ => panic!("no es una forma"),
        }
        assert!(open_foreign(std::path::Path::new("x.cdr"), b"RIFF", "x").is_err());
    }
}
