//! Files: PressCraft documents — a PDF any viewer opens that carries the editable document (a zip
//! holding document.json) as an attachment; older .presscraft files are that zip alone — opening
//! and placing pictures (PNG, JPEG) and SVG drawings, file pickers, and pictures on the clipboard.
//! Exports (and writing the PDF) are in `export.rs`.

use crate::model::*;
use kurbo::Affine;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub use crate::export::{export, package};

/// The document's own corner kinds its rectangles use that its library doesn't hold (pasted from
/// another document, or kept no more): they go into the file too, so it opens as it was.
fn corners_missing(doc: &Document) -> Vec<CustomCorner> {
    let mut out: Vec<CustomCorner> = vec![];
    let mut look = |n: &Node| {
        n.walk(&mut |c| {
            if let Kind::Shape(ShapeData { geom: Geom::Rect { ck: Some(kinds), .. }, .. }) = &c.kind {
                for k in kinds {
                    if let CornerKind::Custom(id, _) = k {
                        if !doc.library.corners.iter().chain(out.iter()).any(|x| x.id() == *id) {
                            if let Some(known) = crate::model_ext::custom_corner(*id) {
                                let mut cc = known.corner.clone();
                                cc.name = known.name.to_string();
                                out.push(cc);
                            }
                        }
                    }
                }
            }
        })
    };
    doc.all_nodes(&mut look);
    for s in &doc.symbols {
        for n in &s.nodes {
            look(n);
        }
    }
    out
}

/// The editable document as a zip (mimetype first, then document.json).
pub fn document_bytes(doc: &Document) -> Result<Vec<u8>, String> {
    let missing = corners_missing(doc);
    let json = if missing.is_empty() {
        serde_json::to_vec(doc)
    } else {
        let mut d = doc.clone();
        d.library.corners.extend(missing);
        serde_json::to_vec(&d)
    }
    .map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("mimetype", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).map_err(|e| e.to_string())?;
    zip.write_all(b"application/x-presscraft").map_err(|e| e.to_string())?;
    zip.start_file("document.json", opts).map_err(|e| e.to_string())?;
    zip.write_all(&json).map_err(|e| e.to_string())?;
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

pub fn document_from_bytes(bytes: &[u8]) -> Result<Document, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut f = zip.by_name("document.json").map_err(|e| e.to_string())?;
    let mut s = Vec::new();
    f.read_to_end(&mut s).map_err(|e| e.to_string())?;
    let mut v: serde_json::Value = serde_json::from_slice(&s).map_err(|e| format!("documento dañado: {e}"))?;
    upgrade_legacy(&mut v);
    let mut doc: Document = serde_json::from_value(v).map_err(|e| format!("documento dañado: {e}"))?;
    // A font's glyphs have their guides once (older versions could leave copies).
    crate::fontmode::sync_guides(&mut doc, None);
    // Its own corner kinds, known to every drawing.
    crate::model_ext::register_corners(&doc.library.corners);
    // Lienzos maestros made before 2026-12-08 were named «A-Maestra»: they're «A-Maestro» now.
    for m in &mut doc.masters {
        if let Some(letter) = m.name.strip_suffix("-Maestra") {
            if letter.chars().count() <= 2 {
                m.name = format!("{letter}-Maestro");
            }
        }
    }
    Ok(doc)
}

/// What older documents hold that PressCraft no longer has: connector lines (from the connector
/// tool, now gone) become ordinary lines along the same route.
pub fn upgrade_legacy(v: &mut serde_json::Value) {
    use serde_json::Value;
    let replacement = match &*v {
        Value::Object(map) if map.len() == 1 => map.get("Connector").and_then(|c| {
            let pt = |k: &str| c.get(k).and_then(|p| Some(kurbo::Point::new(p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)));
            let (a, b) = (pt("a")?, pt("b")?);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let mut path = kurbo::BezPath::new();
            path.move_to(a);
            match c.get("style").and_then(|s| s.as_str()).unwrap_or("Straight") {
                "Elbow" if dx.abs() >= dy.abs() => {
                    path.line_to((a.x + dx / 2.0, a.y));
                    path.line_to((a.x + dx / 2.0, b.y));
                    path.line_to(b);
                }
                "Elbow" => {
                    path.line_to((a.x, a.y + dy / 2.0));
                    path.line_to((b.x, a.y + dy / 2.0));
                    path.line_to(b);
                }
                "Curved" if dx.abs() >= dy.abs() => path.curve_to((a.x + dx / 2.0, a.y), (a.x + dx / 2.0, b.y), (b.x, b.y)),
                "Curved" => path.curve_to((a.x, a.y + dy / 2.0), (b.x, a.y + dy / 2.0), (b.x, b.y)),
                _ => path.line_to(b),
            }
            serde_json::to_value(Geom::Path(VPath::from_bez(&path))).ok()
        }),
        _ => None,
    };
    if let Some(r) = replacement {
        *v = r;
        return;
    }
    match v {
        Value::Object(map) => map.values_mut().for_each(upgrade_legacy),
        Value::Array(list) => list.iter_mut().for_each(upgrade_legacy),
        _ => {}
    }
}

/// An older PressCraft document (.presscraft, the zip alone).
pub fn load_document(path: &Path) -> Result<Document, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    document_from_bytes(&bytes)
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// The editable document a PressCraft PDF carries: the attachment marked with
/// `PDF_DATA_KEY`, or, if another program rewrote the file, the PressCraft zip found inside it.
pub fn pdf_document_bytes(pdf: &[u8]) -> Option<Vec<u8>> {
    if let Some(m) = find(pdf, crate::export::PDF_DATA_KEY.as_bytes(), 0) {
        let start = pdf[..m].windows(2).rposition(|w| w == b"<<").unwrap_or(m);
        let kw = find(pdf, b"stream", m)?;
        let dict = std::str::from_utf8(&pdf[start..kw]).ok()?;
        let len: usize = dict.split("/Length").nth(1)?.split_whitespace().next()?.trim_end_matches(">>").parse().ok()?;
        let mut s = kw + "stream".len();
        if pdf.get(s) == Some(&b'\r') {
            s += 1;
        }
        if pdf.get(s) == Some(&b'\n') {
            s += 1;
        }
        if let Some(d) = pdf.get(s..s + len) {
            if d.starts_with(b"PK\x03\x04") {
                return Some(d.to_vec());
            }
        }
    }
    // The zip itself: its first file is "mimetype" holding application/x-presscraft.
    let mut from = 0;
    while let Some(z) = find(pdf, b"PK\x03\x04", from) {
        if pdf.get(z + 30..z + 38) == Some(b"mimetype") && find(&pdf[z..(z + 120).min(pdf.len())], b"application/x-presscraft", 0).is_some() {
            let eocd = find(pdf, b"PK\x05\x06", z)?;
            let comment = pdf.get(eocd + 20..eocd + 22).map(|c| u16::from_le_bytes([c[0], c[1]]) as usize).unwrap_or(0);
            return pdf.get(z..eocd + 22 + comment).map(|d| d.to_vec());
        }
        from = z + 4;
    }
    None
}

/// A PDF: one saved by PressCraft opens again as it was; any other (and Illustrator's files)
/// opens with its objects editable (foreign.rs).
pub fn load_pdf_document(path: &Path) -> Result<Document, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    match pdf_document_bytes(&bytes) {
        Some(d) => document_from_bytes(&d),
        None => {
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Documento".into());
            crate::foreign::import_pdf(&bytes, &stem)
        }
    }
}

/// Straight RGBA → premultiplied pixmap.
pub fn pixmap_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<tiny_skia::Pixmap> {
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let c = &rgba[i * 4..i * 4 + 4];
        let a = c[3] as u32;
        let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
        *px = tiny_skia::PremultipliedColorU8::from_rgba(m(c[0]), m(c[1]), m(c[2]), c[3]).unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
    }
    Some(pm)
}

/// A picture file in any format imgformats.rs reads (PNG, JPEG, HEIF, WebP, AVIF, JPEG XL, TIFF,
/// GIF, BMP, TGA, PCX, PICT, WBMP, ICO, ICNS).
pub fn load_image(path: &Path) -> Result<tiny_skia::Pixmap, String> {
    let pic = crate::imgformats::load(path)?;
    pixmap_from_rgba(pic.w, pic.h, &pic.rgba).ok_or_else(|| "imagen vacía".to_string())
}

/// A file window's list of extensions with every picture format's added (those not in it yet).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn with_pictures(exts: &[&'static str]) -> Vec<&'static str> {
    let mut v = exts.to_vec();
    v.extend(crate::imgformats::READ_EXTS.iter().filter(|e| !exts.contains(e)));
    v
}

/// A photo document holding one picture.
pub fn doc_from_pixmap(pm: tiny_skia::Pixmap, title: &str) -> Document {
    let (w, h) = (pm.width() as f64, pm.height() as f64);
    let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
        title: title.into(),
        kind: DocKind::Pixel,
        w,
        h,
        pages: 1,
        facing: false,
        margins: 0.0,
        columns: 1,
        gutter: 0.0,
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Px,
        color: ColorMode::Rgb,
        profile: None,
        transparent: true,
    });
    let id = doc.new_id();
    let node = Node::new(id, "Fondo", Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::default(), source: None }));
    if let Some(l) = doc.pages[0].layers.first_mut() {
        l.children.push(node);
    }
    doc
}

pub fn open_any(path: &Path) -> Result<Document, String> {
    open_any_with(path, None)
}

/// The same, with the installed fonts to give an SVG's texts their own (and measure them).
pub fn open_any_with(path: &Path, fonts: Option<&crate::text::FontDb>) -> Result<Document, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Documento".into());
    // Fonts (Font mode): every format fontfile.rs reads, and a UFO folder; an SVG holding a font
    // (its <font> and glyphs) opens as one too.
    let font_ext = matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc" | "woff" | "woff2" | "eot" | "pfa" | "pfb" | "t1" | "ufoz" | "ufo");
    if ext == "ufo" && path.is_dir() {
        let fd = crate::fontfile::read_ufo_dir(path)?;
        return crate::fontmode::font_document(fd, &stem);
    }
    if font_ext || ext == "svg" {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if font_ext || is_svg_font(&bytes) {
            return crate::fontmode::import_font_as(&bytes, &ext, &stem);
        }
    }
    // Other vector programs' drawings (EMF, WMF, DXF, EPS, ODG, SVGZ), as SVG.
    if crate::vectorimport::formats().iter().any(|(e, _)| *e == ext) || matches!(ext.as_str(), "emz" | "wmz") {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let svg = crate::vectorimport::to_svg(&bytes, &ext)?;
        return svg_document(svg.as_bytes(), &stem, fonts);
    }
    match ext.as_str() {
        "pdf" => load_pdf_document(path),
        "presscraft" => load_document(path),
        // Other programs' drawings: Illustrator, VectorCraft, TraceDraw (and CorelDRAW's note).
        "ai" | "vectorcraft" | "tdraw" | "cdr" | "cdt" | "cmx" => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            crate::foreign::open_foreign(path, &bytes, &stem)
        }
        "svg" => {
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            svg_document(&data, &stem, fonts)
        }
        _ => Ok(doc_from_pixmap(load_image(path)?, &stem)),
    }
}

/// An SVG file that holds a font (an SVG font: <font> with its glyphs) rather than a drawing.
fn is_svg_font(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(256 * 1024)];
    let has = |w: &[u8]| head.windows(w.len()).any(|x| x == w);
    has(b"<font") && (has(b"<glyph") || has(b"<missing-glyph"))
}

/// A document from an SVG drawing (its bytes): its shapes, its texts as editable text and its
/// layers (Inkscape's, Illustrator's) as layers.
pub fn svg_document(data: &[u8], stem: &str, fonts: Option<&crate::text::FontDb>) -> Result<Document, String> {
    {
        {
            let mut s = read_svg_data(data)?;
            let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
                title: stem.to_string(),
                kind: DocKind::Vector,
                w: s.w.max(1.0),
                h: s.h.max(1.0),
                pages: 1,
                facing: false,
                margins: 0.0,
                columns: 1,
                gutter: 0.0,
                bleed: 0.0,
                dpi: 72.0,
                unit: Unit::Px,
                color: ColorMode::Rgb,
                profile: None,
                transparent: false,
            });
            if let Some(f) = fonts {
                crate::svgtext::resolve(&mut s.texts, f);
            }
            // Its texts as editable text (their ids kept: their stories point at them).
            let texts: Vec<(Option<String>, Node)> = s.texts.iter().map(|t| (t.layer.clone(), crate::svgtext::text_node(&mut doc, t))).collect();
            let mut next = doc.next_id + 1;
            // Its layers (Inkscape's, Illustrator's) as layers; the rest in the first one.
            let mut base = doc.pages[0].layers.first().cloned().unwrap_or_else(|| Node::new(0, "Capa 1", Kind::Group));
            base.children.clear();
            let mut named: Vec<(String, Node)> = vec![];
            for mut n in s.nodes {
                n.reassign_ids(&mut next);
                match s.layers.iter().find(|(id, _)| matches!(n.kind, Kind::Group) && *id == n.name) {
                    Some((id, label)) => {
                        n.name = label.clone();
                        named.push((id.clone(), n));
                    }
                    None => base.children.push(n),
                }
            }
            for (layer, t) in texts {
                match layer.and_then(|l| named.iter_mut().find(|(id, _)| *id == l)) {
                    Some((_, l)) => l.children.push(t),
                    None => base.children.push(t),
                }
            }
            let mut all = vec![];
            if !base.children.is_empty() || named.is_empty() {
                all.push(base);
            }
            all.extend(named.into_iter().map(|(_, n)| n));
            doc.pages[0].layers = all;
            doc.next_id = next;
            Ok(doc)
        }
    }
}

fn usvg_color(p: &resvg::usvg::Paint, opacity: f32, bbox: kurbo::Rect, xf: Affine) -> Paint {
    use resvg::usvg::Paint as P;
    let col = |c: resvg::usvg::Color, a: f32| Rgba { r: c.red as f32 / 255.0, g: c.green as f32 / 255.0, b: c.blue as f32 / 255.0, a };
    let unit = |x: f32, y: f32, t: resvg::usvg::Transform| {
        let p = xf * kurbo::Point::new((t.sx * x + t.kx * y + t.tx) as f64, (t.ky * x + t.sy * y + t.ty) as f64);
        [(p.x - bbox.x0) / bbox.width().max(1e-6), (p.y - bbox.y0) / bbox.height().max(1e-6)]
    };
    match p {
        P::Color(c) => Paint::Solid(col(*c, opacity)),
        P::LinearGradient(g) => {
            let stops = g.stops().iter().map(|s| (s.offset().get(), col(s.color(), s.opacity().get() * opacity))).collect();
            Paint::Linear(Gradient { mids: vec![], stops, start: unit(g.x1(), g.y1(), g.transform()), end: unit(g.x2(), g.y2(), g.transform()) })
        }
        P::RadialGradient(g) => {
            let stops = g.stops().iter().map(|s| (s.offset().get(), col(s.color(), s.opacity().get() * opacity))).collect();
            let r = g.r().get();
            Paint::Radial(Gradient { mids: vec![], stops, start: unit(g.cx(), g.cy(), g.transform()), end: unit(g.cx() + r, g.cy(), g.transform()) })
        }
        P::Pattern(_) => Paint::Solid(Rgba::rgb(128, 128, 128).with_a(opacity)),
    }
}

fn usvg_affine(t: resvg::usvg::Transform) -> Affine {
    Affine::new([t.sx as f64, t.ky as f64, t.kx as f64, t.sy as f64, t.tx as f64, t.ty as f64])
}

/// A path's outline in its own group's units.
fn usvg_bez(p: &resvg::usvg::Path) -> kurbo::BezPath {
    let mut b = kurbo::BezPath::new();
    for seg in p.data().segments() {
        use resvg::tiny_skia::PathSegment as S;
        let q = |pt: resvg::tiny_skia::Point| kurbo::Point::new(pt.x as f64, pt.y as f64);
        match seg {
            S::MoveTo(a) => b.move_to(q(a)),
            S::LineTo(a) => b.line_to(q(a)),
            S::QuadTo(c, a) => b.quad_to(q(c), q(a)),
            S::CubicTo(c1, c2, a) => b.curve_to(q(c1), q(c2), q(a)),
            S::Close => b.close_path(),
        }
    }
    b
}

/// What a clipping path keeps, as one outline in page units.
fn clip_outline(g: &resvg::usvg::Group, xf: Affine, out: &mut kurbo::BezPath) {
    for n in g.children() {
        match n {
            resvg::usvg::Node::Path(p) => {
                let mut b = usvg_bez(p);
                b.apply_affine(xf);
                for el in b.elements() {
                    out.push(*el);
                }
            }
            resvg::usvg::Node::Group(sub) => clip_outline(sub, xf * usvg_affine(sub.transform()), out),
            _ => {}
        }
    }
}

fn walk_svg(g: &resvg::usvg::Group, out: &mut Vec<Node>, next: &mut u64) {
    for n in g.children() {
        match n {
            resvg::usvg::Node::Group(sub) => {
                let mut kids = vec![];
                walk_svg(sub, &mut kids, next);
                if kids.is_empty() {
                    continue;
                }
                // A clipping path: what it holds inside a clipping mask, both editable.
                if let Some(cp) = sub.clip_path() {
                    let mut outline = kurbo::BezPath::new();
                    clip_outline(cp.root(), usvg_affine(sub.abs_transform()) * usvg_affine(cp.transform()), &mut outline);
                    if outline.elements().len() >= 2 {
                        *next += 1;
                        let mut frame = Node::new(*next, "Máscara de recorte", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&outline)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: false }));
                        frame.children = std::mem::take(&mut kids);
                        // The group the clip needed, if it was only that, isn't kept.
                        let plain = sub.id().is_empty() && sub.opacity().get() >= 0.999 && sub.filters().is_empty() && sub.mask().is_none() && format!("{:?}", sub.blend_mode()) == "Normal";
                        if plain {
                            out.push(frame);
                            continue;
                        }
                        kids.push(frame);
                    }
                }
                // A group made only to carry one object's opacity or blend mode: they go on the
                // object itself, so it's edited without opening a group.
                let blend = crate::foreign::blend_named(&format!("{:?}", sub.blend_mode()));
                if sub.id().is_empty() && kids.len() == 1 && sub.clip_path().is_none() && sub.filters().is_empty() && sub.mask().is_none() && (blend == Blend::Normal || kids[0].blend == Blend::Normal) {
                    let mut only = kids.pop().expect("one object");
                    only.opacity *= sub.opacity().get();
                    if blend != Blend::Normal {
                        only.blend = blend;
                    }
                    out.push(only);
                    continue;
                }
                *next += 1;
                let mut gn = Node::new(*next, if sub.id().is_empty() { "Grupo" } else { sub.id() }, Kind::Group);
                gn.opacity = sub.opacity().get();
                // Its blend mode and blur come along (mix-blend-mode, feGaussianBlur).
                gn.blend = crate::foreign::blend_named(&format!("{:?}", sub.blend_mode()));
                for f in sub.filters() {
                    for p in f.primitives() {
                        if let resvg::usvg::filter::Kind::GaussianBlur(b) = p.kind() {
                            gn.effects.gaussian_blur = (b.std_dev_x().get() as f64).max(gn.effects.gaussian_blur);
                        }
                    }
                }
                gn.children = kids;
                out.push(gn);
            }
            resvg::usvg::Node::Path(p) => {
                let xf = usvg_affine(p.abs_transform());
                let mut b = usvg_bez(p);
                b.apply_affine(xf);
                let bbox = kurbo::Shape::bounding_box(&b);
                let fill = p.fill().map(|f| usvg_color(f.paint(), f.opacity().get(), bbox, xf)).unwrap_or(Paint::None);
                let stroke = match p.stroke() {
                    Some(s) => {
                        let scale = xf.determinant().abs().sqrt();
                        StrokeStyle {
                            paint: usvg_color(s.paint(), s.opacity().get(), bbox, xf),
                            width: s.width().get() as f64 * scale,
                            cap: match s.linecap() {
                                resvg::usvg::LineCap::Butt => Cap::Butt,
                                resvg::usvg::LineCap::Round => Cap::Round,
                                resvg::usvg::LineCap::Square => Cap::Square,
                            },
                            join: match s.linejoin() {
                                resvg::usvg::LineJoin::Round => Join::Round,
                                resvg::usvg::LineJoin::Bevel => Join::Bevel,
                                _ => Join::Miter,
                            },
                            miter: s.miterlimit().get() as f64,
                            dash: s.dasharray().map(|d| d.iter().map(|v| *v as f64 / (s.width().get() as f64).max(0.01)).collect()).unwrap_or_default(),
                            ..Default::default()
                        }
                    }
                    None => StrokeStyle::default(),
                };
                *next += 1;
                let name = if p.id().is_empty() { "Curva" } else { p.id() };
                out.push(Node::new(*next, name, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&b)), fill, stroke, xf: Xf::default(), frame: false })));
            }
            resvg::usvg::Node::Image(img) => {
                // Raster pictures inside the SVG come in as pixel layers.
                if let resvg::usvg::ImageKind::PNG(data) | resvg::usvg::ImageKind::JPEG(data) = img.kind() {
                    if let Ok(i) = image::load_from_memory(data) {
                        let i = i.to_rgba8();
                        let (w, h) = i.dimensions();
                        if let Some(pm) = pixmap_from_rgba(w, h, i.as_raw()) {
                            let t = img.abs_transform();
                            let size = img.size();
                            let xf = Affine::new([t.sx as f64, t.ky as f64, t.kx as f64, t.sy as f64, t.tx as f64, t.ty as f64]) * Affine::scale_non_uniform(size.width() as f64 / w as f64, size.height() as f64 / h as f64);
                            *next += 1;
                            out.push(Node::new(*next, "Imagen", Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::from(xf), source: None })));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// An SVG drawing as editable shapes; returns them with the drawing's size.
pub fn import_svg(path: &Path) -> Result<(Vec<Node>, f64, f64), String> {
    read_svg(path).map(|s| (s.nodes, s.w, s.h))
}

/// An SVG read in: its shapes, its size, its texts (to become editable text) and its layers.
pub struct SvgImport {
    pub nodes: Vec<Node>,
    pub w: f64,
    pub h: f64,
    pub texts: Vec<crate::svgtext::SvgText>,
    pub layers: Vec<(String, String)>,
}

pub fn read_svg(path: &Path) -> Result<SvgImport, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    read_svg_data(&data)
}

/// An SVG drawing read from its bytes.
pub fn read_svg_data(data: &[u8]) -> Result<SvgImport, String> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(data, &opt).map_err(|e| e.to_string())?;
    let mut out = vec![];
    let mut next = 1_000_000u64;
    // A drawing fitted to its page by its viewBox comes in one group of no name: its contents
    // instead, so they're edited straight away.
    let root = tree.root();
    let mut kids = root.children().iter();
    match (kids.next(), kids.next()) {
        (Some(resvg::usvg::Node::Group(g)), None) if g.id().is_empty() && g.opacity().get() >= 0.999 && g.clip_path().is_none() && g.mask().is_none() && g.filters().is_empty() => walk_svg(g, &mut out, &mut next),
        _ => walk_svg(root, &mut out, &mut next),
    }
    let s = tree.size();
    Ok(SvgImport { nodes: out, w: s.width() as f64, h: s.height() as f64, texts: crate::svgtext::svg_texts(data), layers: crate::svgtext::svg_layers(data) })
}

// ---------------------------------------------------------------------------------------------
// Pickers and the clipboard

/// A file window being shown: the files it answers with when it closes (None: cancelled).
pub type FileAnswer = std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<PathBuf>>>>>;

/// «Abrir»: documents and pictures. On macOS the window is a sheet that leaves the app running:
/// a window held modal inside a frame let the system hand PressCraft an event while it was busy
/// drawing (dragging in the window, say), and the app closed.
pub fn ask_open() -> FileAnswer {
    #[cfg(target_os = "macos")]
    {
        let d = rfd::AsyncFileDialog::new()
            .set_title("Abrir")
            .add_filter("Documentos e imágenes", &with_pictures(&["pdf", "presscraft", "ai", "vectorcraft", "tdraw", "cdr", "png", "jpg", "jpeg", "svg", "gif", "bmp", "tif", "tiff", "webp", "docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md", "svgz", "emf", "wmf", "emz", "wmz", "dxf", "eps", "ps", "odg", "fodg", "otg", "ttf", "otf", "ttc", "otc", "woff", "woff2", "eot", "pfa", "pfb", "ufoz"]))
            .add_filter("Documentos de PressCraft (PDF)", &["pdf", "presscraft"])
            .add_filter("Textos (Word, LibreOffice, RTF, TXT)", &["docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md"])
            .add_filter("Imágenes", crate::imgformats::READ_EXTS)
            .add_filter("SVG", &["svg"])
            .add_filter("Illustrator, VectorCraft, TraceDraw, CorelDRAW", &["ai", "vectorcraft", "tdraw", "cdr"])
            .add_filter("Otros programas de dibujo (EMF, WMF, DXF, EPS, ODG, SVGZ)", &["svgz", "emf", "wmf", "emz", "wmz", "dxf", "eps", "ps", "odg", "fodg", "otg"])
            .add_filter("Fuentes (TTF, OTF, WOFF, WOFF2, EOT, SVG, Type 1, UFO)", &["ttf", "otf", "ttc", "otc", "woff", "woff2", "eot", "svg", "pfa", "pfb", "ufoz"]);
        Box::pin(async move { d.pick_files().await.map(|v| v.into_iter().map(|h| h.path().to_path_buf()).collect()) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let r = pick_open();
        Box::pin(std::future::ready(r))
    }
}

/// The records for «Combinar datos»: a CSV or TSV file.
pub fn ask_data() -> FileAnswer {
    #[cfg(target_os = "macos")]
    {
        let d = rfd::AsyncFileDialog::new().set_title("Datos para combinar").add_filter("Datos (CSV, TSV, TXT)", &["csv", "tsv", "txt"]);
        Box::pin(async move { d.pick_file().await.map(|h| vec![h.path().to_path_buf()]) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let r = rfd::FileDialog::new().set_title("Datos para combinar").add_filter("Datos (CSV, TSV, TXT)", &["csv", "tsv", "txt"]).pick_file().map(|p| vec![p]);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let r: Option<Vec<PathBuf>> = None;
        Box::pin(std::future::ready(r))
    }
}

/// «Importar estilos de texto»: a word processor's file or a PressCraft document.
pub fn ask_text_styles() -> FileAnswer {
    #[cfg(target_os = "macos")]
    {
        let d = rfd::AsyncFileDialog::new().set_title("Importar estilos de texto").add_filter("Textos y documentos de PressCraft", &["docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "pdf", "presscraft"]);
        Box::pin(async move { d.pick_file().await.map(|h| vec![h.path().to_path_buf()]) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let r = rfd::FileDialog::new().set_title("Importar estilos de texto").add_filter("Textos y documentos de PressCraft", &["docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "pdf", "presscraft"]).pick_file().map(|p| vec![p]);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let r: Option<Vec<PathBuf>> = None;
        Box::pin(std::future::ready(r))
    }
}

/// «Colocar»: a picture, an SVG or a text (a sheet on macOS, as «Abrir»).
pub fn ask_place() -> FileAnswer {
    #[cfg(target_os = "macos")]
    {
        let d = rfd::AsyncFileDialog::new().set_title("Colocar").add_filter("Imágenes, SVG y textos", &with_pictures(&["png", "jpg", "jpeg", "svg", "gif", "bmp", "tif", "tiff", "webp", "docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md"]));
        Box::pin(async move { d.pick_file().await.map(|h| vec![h.path().to_path_buf()]) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let r = pick_place().map(|p| vec![p]);
        Box::pin(std::future::ready(r))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn pick_open() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new()
        .set_title("Abrir")
        .add_filter("Documentos e imágenes", &with_pictures(&["pdf", "presscraft", "ai", "vectorcraft", "tdraw", "cdr", "png", "jpg", "jpeg", "svg", "gif", "bmp", "tif", "tiff", "webp", "docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md", "svgz", "emf", "wmf", "emz", "wmz", "dxf", "eps", "ps", "odg", "fodg", "otg", "ttf", "otf", "ttc", "otc", "woff", "woff2", "eot", "pfa", "pfb", "ufoz"]))
        .add_filter("Documentos de PressCraft (PDF)", &["pdf", "presscraft"])
        .add_filter("Textos (Word, LibreOffice, RTF, TXT)", &["docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md"])
        .add_filter("Imágenes", crate::imgformats::READ_EXTS)
        .add_filter("SVG", &["svg"])
        .add_filter("Illustrator, VectorCraft, TraceDraw, CorelDRAW", &["ai", "vectorcraft", "tdraw", "cdr"])
            .add_filter("Otros programas de dibujo (EMF, WMF, DXF, EPS, ODG, SVGZ)", &["svgz", "emf", "wmf", "emz", "wmz", "dxf", "eps", "ps", "odg", "fodg", "otg"])
            .add_filter("Fuentes (TTF, OTF, WOFF, WOFF2, EOT, SVG, Type 1, UFO)", &["ttf", "otf", "ttc", "otc", "woff", "woff2", "eot", "svg", "pfa", "pfb", "ufoz"])
        .pick_files()
}

/// Font files to open in the Font mode (every format it reads).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_fonts() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new().set_title("Abrir una fuente").add_filter("Fuentes (TTF, OTF, WOFF, WOFF2, EOT, SVG, Type 1, UFO)", &["ttf", "otf", "ttc", "otc", "woff", "woff2", "eot", "svg", "pfa", "pfb", "ufoz"]).pick_files()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_place() -> Option<PathBuf> {
    rfd::FileDialog::new().set_title("Colocar").add_filter("Imágenes, SVG y textos", &with_pictures(&["png", "jpg", "jpeg", "svg", "gif", "bmp", "tif", "tiff", "webp", "docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md"])).pick_file()
}

/// Where to save a document (PressCraft's PDF).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_save_document(name: &str) -> Option<PathBuf> {
    let mut p = rfd::FileDialog::new().set_title("Guardar").set_file_name(format!("{name}.pdf")).add_filter("PDF de PressCraft (editable)", &["pdf"]).save_file()?;
    if !p.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
        p.set_extension("pdf");
    }
    Some(p)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_save(name: &str, ext: &str) -> Option<PathBuf> {
    let label = match ext {
        "presscraft" => "Documento de PressCraft",
        "pdf" => "PDF",
        "png" => "PNG",
        "jpg" => "JPEG",
        "svg" => "SVG",
        _ => "Archivo",
    };
    rfd::FileDialog::new().set_title(if ext == "presscraft" { "Guardar" } else { "Exportar" }).set_file_name(format!("{name}.{ext}")).add_filter(label, &[ext]).save_file()
}

/// Where to export in a format: its name and every extension it takes in the window's filter.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_export(name: &str, kind: crate::menus::ExportKind) -> Option<PathBuf> {
    let mut p = rfd::FileDialog::new().set_title("Exportar").set_file_name(format!("{name}.{}", kind.ext())).add_filter(kind.name(), kind.exts()).save_file()?;
    if !p.extension().and_then(|e| e.to_str()).is_some_and(|e| kind.exts().iter().any(|x| x.eq_ignore_ascii_case(e))) {
        p.set_extension(kind.ext());
    }
    Some(p)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new().set_title("Empaquetar en…").pick_folder()
}

/// A folder chosen in the system's window, with its title (the pictures of «Combinar datos»).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn pick_dir(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn clipboard_image() -> Option<tiny_skia::Pixmap> {
    let mut cb = arboard::Clipboard::new().ok()?;
    let img = cb.get_image().ok()?;
    pixmap_from_rgba(img.width as u32, img.height as u32, &img.bytes)
}

/// Text on the system clipboard.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn set_clipboard_text(s: &str) {
    if let Ok(mut c) = arboard::Clipboard::new() {
        let _ = c.set_text(s.to_string());
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn set_clipboard_text(_s: &str) {}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn set_clipboard_image(pm: &tiny_skia::Pixmap) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let rgba = pm.clone().take_demultiplied();
        let _ = cb.set_image(arboard::ImageData { width: pm.width() as usize, height: pm.height() as usize, bytes: std::borrow::Cow::Owned(rgba) });
    }
}

// Android, iOS and iPadOS: documents come from the app's own folder (the system's file pickers
// and image clipboard need their platform glue, which comes with the mobile packages).
#[cfg(any(target_os = "android", target_os = "ios"))]
mod mobile {
    use std::path::PathBuf;

    /// The app's documents folder.
    pub fn documents() -> PathBuf {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents")).unwrap_or_else(std::env::temp_dir)
    }
    pub fn pick_open() -> Option<Vec<PathBuf>> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(documents()).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map(|e| e == "pdf" || e == "presscraft").unwrap_or(false)).collect();
        files.sort();
        files.pop().map(|p| vec![p])
    }
    pub fn pick_place() -> Option<PathBuf> {
        None
    }
    pub fn pick_fonts() -> Option<Vec<PathBuf>> {
        None
    }
    pub fn pick_save_document(name: &str) -> Option<PathBuf> {
        Some(documents().join(format!("{name}.pdf")))
    }
    pub fn pick_save(name: &str, ext: &str) -> Option<PathBuf> {
        Some(documents().join(format!("{name}.{ext}")))
    }
    pub fn pick_export(name: &str, kind: crate::menus::ExportKind) -> Option<PathBuf> {
        Some(documents().join(format!("{name}.{}", kind.ext())))
    }
    pub fn pick_folder() -> Option<PathBuf> {
        Some(documents())
    }
    pub fn pick_dir(_title: &str) -> Option<PathBuf> {
        Some(documents())
    }
    pub fn clipboard_image() -> Option<tiny_skia::Pixmap> {
        None
    }
    pub fn set_clipboard_image(_pm: &tiny_skia::Pixmap) {}
}
#[cfg(any(target_os = "android", target_os = "ios"))]
pub use mobile::*;
