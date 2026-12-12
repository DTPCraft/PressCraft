//! Exports: pictures of pages in every format of imgformats.rs (PNG, JPEG, HEIF, WebP, AVIF,
//! JPEG XL, TIFF, GIF, ICO, ICNS, BMP, TGA, PCX, PICT, WBMP), multi-page vector PDF (pdfwrite.rs:
//! paths, text as outlines, pictures, PDF layers), SVG (vector shapes, text as outlines, embedded
//! pictures), and Package (the document with its pictures, fonts and a report in one folder).

use crate::app::DocTab;
use crate::dialogs::ExportState;
use crate::imgformats::Picture;
use crate::menus::ExportKind;
use crate::model::*;
use crate::text::FontDb;
use kurbo::Affine;
use std::io::Write;
use std::path::{Path, PathBuf};

fn ctx<'a>(tab: &'a DocTab, fonts: &'a FontDb) -> crate::render::Ctx<'a> {
    crate::render::Ctx { doc: &tab.doc, fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(None), grid: None, stitches: false }
}

fn page_image(tab: &DocTab, fonts: &FontDb, i: usize, dpi: f64, transparent: bool) -> Option<tiny_skia::Pixmap> {
    let c = ctx(tab, fonts);
    c.page_number.set(Some(tab.doc.page_number(i)));
    let mut pm = crate::render::render_page_image(&c, &tab.doc.pages[i], dpi / 72.0, transparent)?;
    // The picture shows the colours as the document's mode and profile make them (a CMYK
    // document's as they will print), as on screen.
    crate::colormgmt::proof_pixmap(&crate::colormgmt::view_for(&tab.doc, 0.0), &mut pm);
    Some(pm)
}

fn rgb_over_white(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity((pm.width() * pm.height() * 3) as usize);
    for p in pm.pixels() {
        let a = p.alpha() as u32;
        let w = 255 - a;
        out.push((p.red() as u32 + w) as u8);
        out.push((p.green() as u32 + w) as u8);
        out.push((p.blue() as u32 + w) as u8);
    }
    out
}

pub(crate) fn jpeg(pm: &tiny_skia::Pixmap, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = rgb_over_white(pm);
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality).encode(&rgb, pm.width(), pm.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(buf)
}

fn numbered(path: &Path, i: usize, many: bool) -> PathBuf {
    if !many {
        return path.to_path_buf();
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    path.with_file_name(format!("{stem}-{}.{ext}", i + 1))
}

/// The pages an export writes: every one, or the current one.
fn export_pages(tab: &DocTab, st: &ExportState) -> Vec<usize> {
    if st.all_pages {
        (0..tab.doc.pages.len()).collect()
    } else {
        vec![st.page.min(tab.doc.pages.len().saturating_sub(1))]
    }
}

/// A page as a picture format takes it (imgformats.rs): one picture, or for an icon one per
/// size, the page fitted in a square of that many pixels. Over white where the format or the
/// options keep no transparency.
fn page_pictures(tab: &DocTab, fonts: &FontDb, st: &ExportState, i: usize) -> Result<Vec<Picture>, String> {
    let alpha = st.transparent && st.kind.alpha(&st.img);
    let picture = |dpi: f64| -> Result<Picture, String> {
        let pm = page_image(tab, fonts, i, dpi, alpha).ok_or("Lienzo vacío")?;
        let pic = Picture::from_pixmap(&pm);
        Ok(if alpha { pic } else { pic.flattened([255, 255, 255]) })
    };
    if !st.kind.is_icon() {
        return Ok(vec![picture(st.dpi)?]);
    }
    let pg = &tab.doc.pages[i];
    let long = pg.w.max(pg.h).max(0.01);
    let sizes = if st.kind == ExportKind::Ico { &st.img.ico_sizes } else { &st.img.icns_sizes };
    sizes.iter().map(|&s| picture(s as f64 * 72.0 / long).map(|p| p.squared(s))).collect()
}

/// One page's file in a picture format.
fn encode_page(st: &ExportState, pics: &[Picture]) -> Result<Vec<u8>, String> {
    match st.kind {
        ExportKind::Ico => crate::imgformats::encode_ico(pics, st.img.ico_png),
        ExportKind::Icns => crate::imgformats::encode_icns(pics),
        kind => crate::imgformats::encode(kind, pics.first().ok_or("Lienzo vacío")?, st.dpi, &st.img, st.quality),
    }
}

/// What the export tells when it's done.
pub fn exported_message(path: &Path, n: usize) -> String {
    format!("Exportado: {} ({} archivo{})", path.display(), n, if n == 1 { "" } else { "s" })
}

/// Exports being written away from the window (their pictures encoded on a thread of their own:
/// AVIF, WebP and HEIF take seconds a page), and what to tell when each one ends.
static WRITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static FINISHED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The most memory the pages' pictures may take while they wait to be encoded; a bigger export
/// is encoded page by page with the window waiting.
const WAITING_BYTES: f64 = 1.5e9;

/// Whether an export is still being written.
pub fn writing() -> bool {
    WRITING.load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// The messages of the exports written since the last call.
pub fn finished() -> Vec<String> {
    FINISHED.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// As `export`, with a picture format's pages drawn now and encoded and written away from the
/// window: `Ok(None)` while they are being written (`finished` gives the message when done).
pub fn export_soon(tab: &DocTab, fonts: &FontDb, st: &ExportState, path: &Path) -> Result<Option<usize>, String> {
    if !st.kind.is_raster() {
        return export(tab, fonts, st, path).map(Some);
    }
    let pages = export_pages(tab, st);
    let pixels: f64 = pages
        .iter()
        .map(|&i| {
            let (w, h) = (tab.doc.pages[i].w * st.dpi / 72.0, tab.doc.pages[i].h * st.dpi / 72.0);
            if st.kind.is_icon() { 1024.0 * 1024.0 * 2.0 } else { w.ceil() * h.ceil() }
        })
        .sum();
    // Each picture, and its encoder's copy of it.
    if pixels * 8.0 > WAITING_BYTES {
        return export(tab, fonts, st, path).map(Some);
    }
    let pics = pages.iter().map(|&i| page_pictures(tab, fonts, st, i)).collect::<Result<Vec<_>, String>>()?;
    let (st, path) = (st.clone(), path.to_path_buf());
    WRITING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let job = move || {
        let many = pics.len() > 1;
        let write = || pics.iter().enumerate().try_for_each(|(k, p)| std::fs::write(numbered(&path, k, many), encode_page(&st, p)?).map_err(|e| e.to_string()));
        let msg = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(write)) {
            Ok(Ok(())) => exported_message(&path, pics.len()),
            Ok(Err(e)) => format!("No se pudo exportar: {e}"),
            Err(_) => "No se pudo exportar: el codificador falló".to_string(),
        };
        if let Ok(mut v) = FINISHED.lock() {
            v.push(msg);
        }
        WRITING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    };
    if std::thread::Builder::new().name("export".into()).spawn(job).is_err() {
        WRITING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        return Err("no se pudo empezar a escribir".into());
    }
    Ok(None)
}

/// Exports; returns how many files were written.
pub fn export(tab: &DocTab, fonts: &FontDb, st: &ExportState, path: &Path) -> Result<usize, String> {
    let pages = export_pages(tab, st);
    let many = pages.len() > 1;
    match st.kind {
        ExportKind::Pdf => {
            // A vector PDF (pdfwrite.rs): its objects stay editable in other design apps.
            let data = if st.keep_editing { Some(crate::fileio::document_bytes(&tab.doc)?) } else { None };
            let intent = doc_intent(&tab.doc);
            std::fs::write(path, crate::pdfwrite::vector_pdf(tab, fonts, &pages, data.as_deref(), intent_ref(&intent))).map_err(|e| e.to_string())?;
            Ok(1)
        }
        ExportKind::Svg => {
            for (k, &i) in pages.iter().enumerate() {
                let s = svg_page(tab, i);
                std::fs::write(numbered(path, k, many), s).map_err(|e| e.to_string())?;
            }
            Ok(pages.len())
        }
        // AI has been a PDF with the drawing since Illustrator 9: the same vector PDF, named .ai,
        // every Lienzo in it.
        ExportKind::Ai => {
            let data = if st.keep_editing { Some(crate::fileio::document_bytes(&tab.doc)?) } else { None };
            let intent = doc_intent(&tab.doc);
            std::fs::write(path, crate::pdfwrite::vector_pdf(tab, fonts, &pages, data.as_deref(), intent_ref(&intent))).map_err(|e| e.to_string())?;
            Ok(1)
        }
        // EPS, PS, CDR, CMX, WMF, EMF, DXF and PLT (vecexport.rs), from each Lienzo's SVG: one
        // file for all the Lienzos where the format holds several, else one file a Lienzo.
        k if k.vector().is_some() => {
            let format = k.vector().ok_or("formato desconocido")?;
            let svgs: Vec<String> = pages.iter().map(|&i| svg_page(tab, i)).collect();
            if format.multi_page() {
                std::fs::write(path, crate::vecexport::write(format, &svgs, &st.vec)?).map_err(|e| e.to_string())?;
                return Ok(1);
            }
            for (n, svg) in svgs.iter().enumerate() {
                std::fs::write(numbered(path, n, many), crate::vecexport::write(format, std::slice::from_ref(svg), &st.vec)?).map_err(|e| e.to_string())?;
            }
            Ok(svgs.len())
        }
        // Pictures (imgformats.rs): each page in the chosen format, with its options.
        _ => {
            for (k, &i) in pages.iter().enumerate() {
                let pics = page_pictures(tab, fonts, st, i)?;
                std::fs::write(numbered(path, k, many), encode_page(st, &pics)?).map_err(|e| e.to_string())?;
            }
            Ok(pages.len())
        }
    }
}

/// Saves a document in PressCraft's own format: a vector PDF any viewer and design app opens with
/// its objects editable (pdfwrite.rs), carrying the whole editable document as an attachment
/// PressCraft reads back.
pub fn save_native(tab: &DocTab, fonts: &FontDb, path: &Path) -> Result<(), String> {
    let data = crate::fileio::document_bytes(&tab.doc)?;
    let pages: Vec<usize> = (0..tab.doc.pages.len()).collect();
    let kind = tab.doc.pdf_kind;
    // PDF/X always names its printing condition: a document without one (LAB) takes the
    // default CMYK one.
    let intent = doc_intent(&tab.doc).or_else(|| {
        if kind != PdfKind::X4 {
            return None;
        }
        let name = crate::icc::default_for(ColorMode::Cmyk)?;
        Some((name.clone(), crate::icc::bytes(&name)?, crate::icc::channels(&name)?))
    });
    let bytes = crate::pdfwrite::vector_pdf_as(tab, fonts, &pages, Some(&data), intent_ref(&intent), kind);
    let tmp = path.with_extension("pdf-tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The key that marks the editable document inside a PressCraft PDF.
pub const PDF_DATA_KEY: &str = "/PressCraftDocument true";

/// The colour profile a document's PDFs carry as their output intent (its name, bytes and number
/// of channels): a CMYK printing condition, a grey or an RGB profile (a LAB document's PDFs carry
/// none: their pictures are RGB).
pub(crate) fn doc_intent(doc: &Document) -> Option<(String, Vec<u8>, u8)> {
    if doc.color_mode == ColorMode::Lab {
        return None;
    }
    let name = doc.profile.clone().or_else(|| crate::icc::default_for(doc.color_mode))?;
    let n = crate::icc::channels(&name)?;
    let bytes = crate::icc::bytes(&name)?;
    Some((name, bytes, n))
}

/// A document's output intent as `pdf` takes it.
pub(crate) fn intent_ref(i: &Option<(String, Vec<u8>, u8)>) -> Option<(&str, &[u8], u8)> {
    i.as_ref().map(|(n, b, c)| (n.as_str(), b.as_slice(), *c))
}

/// Text for a PDF string literal: ASCII, with its brackets and backslashes escaped.
fn pdf_text(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '(' | ')' | '\\' => format!("\\{c}"),
            c if c.is_ascii() && !c.is_ascii_control() => c.to_string(),
            _ => " ".to_string(),
        })
        .collect()
}

/// A PDF whose pages are JPEG pictures (width and height in points, pixel size, JPEG data),
/// optionally carrying PressCraft's editable document as an embedded file and the printing
/// condition it's made for (a CMYK profile's name and bytes: the PDF's output intent).
pub(crate) fn pdf(title: &str, pages: &[(f64, f64, u32, u32, Vec<u8>)], data: Option<&[u8]>, intent: Option<(&str, &[u8], u8)>) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = vec![];
    let n = pages.len();
    // Objects: 1 catalog, 2 pages, 3 info, then per page: page, contents, image; then the
    // attachment's file specification and its data; then the output intent's profile.
    let page_obj = |k: usize| 4 + k * 3;
    let (spec, file) = (4 + n * 3, 5 + n * 3);
    let icc = if data.is_some() { 6 + n * 3 } else { 4 + n * 3 };
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(body);
    };
    let mut extra = String::new();
    if data.is_some() {
        extra.push_str(&format!(" /Names << /EmbeddedFiles << /Names [(Documento PressCraft.presscraft) {spec} 0 R] >> >> /AF [{spec} 0 R] /PressCraft << /Version 1 /Document {file} 0 R >>"));
    }
    if let Some((name, _, _)) = intent {
        let id = pdf_text(name);
        extra.push_str(&format!(" /OutputIntents [<< /Type /OutputIntent /S /GTS_PDFX /OutputCondition ({id}) /OutputConditionIdentifier ({id}) /Info ({id}) /DestOutputProfile {icc} 0 R >>]"));
    }
    let catalog = format!("1 0 obj\n<< /Type /Catalog /Pages 2 0 R{extra} >>\nendobj\n");
    obj(&mut out, &mut offsets, catalog.as_bytes());
    let kids: Vec<String> = (0..n).map(|k| format!("{} 0 R", page_obj(k))).collect();
    obj(&mut out, &mut offsets, format!("2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n", kids.join(" "), n).as_bytes());
    let safe: String = title.chars().map(|c| if c == '(' || c == ')' || c == '\\' || !c.is_ascii() { ' ' } else { c }).collect();
    obj(&mut out, &mut offsets, format!("3 0 obj\n<< /Producer (PressCraft) /Creator (PressCraft) /Title ({safe}) >>\nendobj\n").as_bytes());
    for (k, (w, h, pw, ph, data)) in pages.iter().enumerate() {
        let (po, co, io) = (page_obj(k), page_obj(k) + 1, page_obj(k) + 2);
        obj(&mut out, &mut offsets, format!("{po} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] /Resources << /XObject << /Im0 {io} 0 R >> >> /Contents {co} 0 R >>\nendobj\n").as_bytes());
        let content = format!("q {w:.3} 0 0 {h:.3} 0 0 cm /Im0 Do Q\n");
        obj(&mut out, &mut offsets, format!("{co} 0 obj\n<< /Length {} >>\nstream\n{content}endstream\nendobj\n", content.len()).as_bytes());
        let mut img = format!("{io} 0 obj\n<< /Type /XObject /Subtype /Image /Width {pw} /Height {ph} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", data.len()).into_bytes();
        img.extend_from_slice(data);
        img.extend_from_slice(b"\nendstream\nendobj\n");
        obj(&mut out, &mut offsets, &img);
    }
    if let Some(d) = data {
        obj(&mut out, &mut offsets, format!("{spec} 0 obj\n<< /Type /Filespec /F (Documento PressCraft.presscraft) /UF (Documento PressCraft.presscraft) /Desc (Documento editable de PressCraft) /AFRelationship /Source /EF << /F {file} 0 R >> >>\nendobj\n").as_bytes());
        let mut body = format!("{file} 0 obj\n<< /Type /EmbeddedFile /Subtype /application#2Fx-presscraft {PDF_DATA_KEY} /Params << /Size {} >> /Length {} >>\nstream\n", d.len(), d.len()).into_bytes();
        body.extend_from_slice(d);
        body.extend_from_slice(b"\nendstream\nendobj\n");
        obj(&mut out, &mut offsets, &body);
    }
    if let Some((_, profile, n)) = intent {
        let z = miniz_oxide::deflate::compress_to_vec_zlib(profile, 6);
        let mut body = format!("{icc} 0 obj\n<< /N {n} /Alternate /{} /Filter /FlateDecode /Length {} >>\nstream\n", match n { 1 => "DeviceGray", 3 => "DeviceRGB", _ => "DeviceCMYK" }, z.len()).into_bytes();
        body.extend_from_slice(&z);
        body.extend_from_slice(b"\nendstream\nendobj\n");
        obj(&mut out, &mut offsets, &body);
    }
    let xref = out.len();
    let total = offsets.len() + 1;
    let _ = write!(out, "xref\n0 {total}\n0000000000 65535 f \n");
    for o in &offsets {
        let _ = write!(out, "{o:010} 00000 n \n");
    }
    let _ = write!(out, "trailer\n<< /Size {total} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    out
}

fn svg_color(c: Rgba) -> (String, f32) {
    (format!("#{}", c.to_hex()), c.a)
}

fn bez_d(b: &kurbo::BezPath) -> String {
    b.to_svg()
}

fn affine_attr(a: Affine) -> String {
    let c = a.as_coeffs();
    format!("matrix({:.4} {:.4} {:.4} {:.4} {:.4} {:.4})", c[0], c[1], c[2], c[3], c[4], c[5])
}

fn paint_attr(p: &Paint, bbox: kurbo::Rect, defs: &mut String, next: &mut usize, attr: &str) -> String {
    match p {
        Paint::None => format!("{attr}=\"none\""),
        Paint::Solid(c) => {
            let (h, a) = svg_color(*c);
            format!("{attr}=\"{h}\" {attr}-opacity=\"{a:.3}\"")
        }
        Paint::Linear(g) | Paint::Radial(g) => {
            *next += 1;
            let id = format!("g{next}");
            let map = |q: [f64; 2]| (bbox.x0 + q[0] * bbox.width(), bbox.y0 + q[1] * bbox.height());
            let (s, e) = (map(g.start), map(g.end));
            let stops: String = g.render_stops().iter().map(|(t, c)| format!("<stop offset=\"{t:.3}\" stop-color=\"#{}\" stop-opacity=\"{:.3}\"/>", c.to_hex(), c.a)).collect();
            if matches!(p, Paint::Linear(_)) {
                defs.push_str(&format!("<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\">{stops}</linearGradient>", s.0, s.1, e.0, e.1));
            } else {
                let r = ((e.0 - s.0).powi(2) + (e.1 - s.1).powi(2)).sqrt();
                defs.push_str(&format!("<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{:.3}\" cy=\"{:.3}\" r=\"{r:.3}\">{stops}</radialGradient>", s.0, s.1));
            }
            format!("{attr}=\"url(#{id})\"")
        }
        // Conical, square and shaped gradients, meshes, patterns and textures: SVG has no such
        // paints, so the fill goes in as a picture over the object's box.
        other => {
            use base64::Engine;
            *next += 1;
            let id = format!("p{next}");
            let k = (1200.0 / bbox.width().max(bbox.height()).max(1.0)).min(3.0);
            let (w, h) = (((bbox.width() * k).ceil() as u32).max(1), ((bbox.height() * k).ceil() as u32).max(1));
            let Some(mut pm) = tiny_skia::Pixmap::new(w, h) else { return format!("{attr}=\"none\"") };
            let rect = kurbo::Shape::to_path(&bbox, 0.1);
            if let Some(sp) = crate::render::to_skia_path(&rect) {
                crate::paints::fill_path(&mut pm, &sp, &rect, other, bbox, kurbo::Affine::scale(k) * kurbo::Affine::translate((-bbox.x0, -bbox.y0)), None);
            }
            let png = pm.encode_png().unwrap_or_default();
            // The tile sits on the object's box; what it holds is placed from the tile's own
            // corner (0, 0), not the page's.
            defs.push_str(&format!(
                "<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"{:.3}\" y=\"{:.3}\" width=\"{:.3}\" height=\"{:.3}\"><image x=\"0\" y=\"0\" width=\"{:.3}\" height=\"{:.3}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{}\"/></pattern>",
                bbox.x0,
                bbox.y0,
                bbox.width(),
                bbox.height(),
                bbox.width(),
                bbox.height(),
                base64::engine::general_purpose::STANDARD.encode(png)
            ));
            format!("{attr}=\"url(#{id})\"")
        }
    }
}

fn stroke_attrs(s: &StrokeStyle, bbox: kurbo::Rect, defs: &mut String, next: &mut usize) -> String {
    if !s.visible() {
        return "stroke=\"none\"".into();
    }
    let mut a = paint_attr(&s.paint, bbox, defs, next, "stroke");
    a.push_str(&format!(" stroke-width=\"{:.3}\"", s.width));
    a.push_str(match s.cap {
        Cap::Butt => "",
        Cap::Round => " stroke-linecap=\"round\"",
        Cap::Square => " stroke-linecap=\"square\"",
    });
    a.push_str(match s.join {
        Join::Miter => "",
        Join::Round => " stroke-linejoin=\"round\"",
        Join::Bevel => " stroke-linejoin=\"bevel\"",
    });
    if s.dash.len() >= 2 {
        let d: Vec<String> = s.dash_spaced().iter().map(|v| format!("{:.2}", v * s.width)).collect();
        a.push_str(&format!(" stroke-dasharray=\"{}\"", d.join(" ")));
    }
    a
}

fn svg_node(tab: &DocTab, n: &Node, out: &mut String, defs: &mut String, next: &mut usize) {
    if !n.visible {
        return;
    }
    let mut style = String::new();
    if n.opacity < 0.999 {
        style.push_str(&format!(" opacity=\"{:.3}\"", n.opacity));
    }
    if n.blend != Blend::Normal {
        let css = format!("{:?}", n.blend).to_lowercase();
        style.push_str(&format!(" style=\"mix-blend-mode:{}\"", match n.blend {
            Blend::ColorDodge => "color-dodge".to_string(),
            Blend::ColorBurn => "color-burn".to_string(),
            Blend::HardLight => "hard-light".to_string(),
            Blend::SoftLight => "soft-light".to_string(),
            Blend::Add => "plus-lighter".to_string(),
            _ => css,
        }));
    }
    match &n.kind {
        Kind::Group => {
            out.push_str(&format!("<g id=\"{}\"{style}>", xml(&n.name)));
            for c in &n.children {
                svg_node(tab, c, out, defs, next);
            }
            out.push_str("</g>");
        }
        // A chart (Chart): its background and border, then its pieces.
        Kind::Shape(s @ ShapeData { geom: Geom::Chart(c), .. }) => {
            let bbox = s.local_bounds();
            let fill = paint_attr(&s.fill, bbox, defs, next, "fill");
            let stroke = stroke_attrs(&s.stroke, bbox, defs, next);
            let d = bez_d(&s.geom.to_bez());
            out.push_str(&format!("<g id=\"{}\"{style}><path transform=\"{}\" d=\"{d}\" {fill} {stroke}/>", xml(&n.name), affine_attr(s.xf.a())));
            svg_chart(c, s.xf.a(), out);
            out.push_str("</g>");
        }
        // A package (Pack): its printed area, then its dieline (bleed, creases and cut).
        Kind::Shape(s @ ShapeData { geom: Geom::Pack(p), .. }) => {
            let bbox = s.local_bounds();
            let fill = paint_attr(&s.fill, bbox, defs, next, "fill");
            out.push_str(&format!("<g id=\"{}\"{style}>", xml(&n.name)));
            if let Some(net) = &p.built {
                out.push_str(&format!("<path transform=\"{}\" d=\"{}\" {fill} fill-rule=\"nonzero\"/>", affine_attr(s.xf.a()), bez_d(&net.area)));
                out.push_str(&crate::pack::svg(net, p, s.xf.a()));
            }
            out.push_str("</g>");
        }
        // A diagram (Graph): its lines, shapes and text, as it is laid out.
        Kind::Shape(ShapeData { geom: Geom::Diagram(d), xf, .. }) => svg_diagram(d, xf.a(), &style, out),
        Kind::Shape(s) => {
            let bbox = s.local_bounds();
            let fill = paint_attr(&s.fill, bbox, defs, next, "fill");
            let stroke = stroke_attrs(&s.stroke, bbox, defs, next);
            let d = bez_d(&s.geom.to_bez());
            // A contour's steps (outside ones behind the object; inside ones are drawn after it).
            let contour = n.vfx.contour.as_ref().map(|c| (c.dir == 0, crate::contour::page_steps(&s.geom.to_bez(), s, c, s.xf.a())));
            let hex = |c: Rgba| {
                let [r, g, b, _] = c.to_u8();
                format!("#{r:02x}{g:02x}{b:02x}")
            };
            let contour_svg = |steps: &Vec<(kurbo::BezPath, Option<Rgba>, Option<Rgba>)>| -> String {
                let mut o = String::new();
                for (p, f, st) in steps {
                    let fill = f.map(|c| format!("fill=\"{}\" fill-opacity=\"{}\"", hex(c), c.a)).unwrap_or_else(|| "fill=\"none\"".into());
                    let stroke = st.map(|c| format!("stroke=\"{}\" stroke-width=\"{}\"", hex(c), s.stroke.width * s.xf.a().determinant().abs().sqrt())).unwrap_or_default();
                    o.push_str(&format!("<path d=\"{}\" {fill} {stroke} fill-rule=\"evenodd\"/>", bez_d(p)));
                }
                o
            };
            if let Some((true, steps)) = &contour {
                out.push_str(&contour_svg(steps));
            }
            // A code's background (its quiet zone) under it.
            if let Geom::Code(c) = &s.geom {
                if c.bg.a > 0.0 {
                    let [r, g, b, _] = c.bg.to_u8();
                    out.push_str(&format!("<path transform=\"{}\" d=\"{}\" fill=\"#{r:02x}{g:02x}{b:02x}\" fill-opacity=\"{}\" stroke=\"none\"/>", affine_attr(s.xf.a()), bez_d(&kurbo::Shape::to_path(&bbox, 0.1)), c.bg.a));
                }
            }
            if n.children.is_empty() {
                out.push_str(&format!("<path transform=\"{}\" d=\"{d}\" {fill} {stroke} fill-rule=\"evenodd\"{style}/>", affine_attr(s.xf.a())));
            } else {
                *next += 1;
                let cid = format!("c{next}");
                defs.push_str(&format!("<clipPath id=\"{cid}\"><path transform=\"{}\" d=\"{d}\"/></clipPath>", affine_attr(s.xf.a())));
                out.push_str(&format!("<g{style}><path transform=\"{}\" d=\"{d}\" {fill} stroke=\"none\"/><g clip-path=\"url(#{cid})\">", affine_attr(s.xf.a())));
                for c in &n.children {
                    svg_node(tab, c, out, defs, next);
                }
                out.push_str(&format!("</g><path transform=\"{}\" d=\"{d}\" fill=\"none\" {stroke}/></g>", affine_attr(s.xf.a())));
            }
            svg_appearance(n, &d, bbox, s.xf.a(), out, defs, next);
            if let Some((false, steps)) = &contour {
                out.push_str(&contour_svg(steps));
            }
        }
        Kind::Text(t) => {
            let Some(fl) = tab.layouts.get(&t.story).and_then(|l| l.frame(n.id)) else { return };
            out.push_str(&format!("<g id=\"{}\"{style}>", xml(&n.name)));
            for g in &fl.glyphs {
                let Some(p) = g.font.glyph_path(g.gid) else { continue };
                let mut b = kurbo::BezPath::new();
                for seg in p.segments() {
                    use tiny_skia::PathSegment as P;
                    let q = |p: tiny_skia::Point| kurbo::Point::new(p.x as f64, p.y as f64);
                    match seg {
                        P::MoveTo(a) => b.move_to(q(a)),
                        P::LineTo(a) => b.line_to(q(a)),
                        P::QuadTo(c, a) => b.quad_to(q(c), q(a)),
                        P::CubicTo(c1, c2, a) => b.curve_to(q(c1), q(c2), q(a)),
                        P::Close => b.close_path(),
                    }
                }
                let (h, a) = svg_color(g.color);
                out.push_str(&format!("<path transform=\"{}\" d=\"{}\" fill=\"{h}\" fill-opacity=\"{a:.3}\"/>", affine_attr(crate::text::glyph_affine(t.xf.a(), g)), bez_d(&b)));
            }
            // Fills and strokes added over the letters.
            if !n.appearance.is_empty() {
                let letters = crate::render::glyph_outline(fl);
                let lb = if letters.elements().is_empty() { kurbo::Rect::new(0.0, 0.0, t.w, t.h) } else { kurbo::Shape::bounding_box(&letters) };
                svg_appearance(n, &bez_d(&letters), lb, t.xf.a(), out, defs, next);
            }
            out.push_str("</g>");
        }
        Kind::Pixel(p) => {
            use base64::Engine;
            if let Ok(png) = p.raster.0.encode_png() {
                out.push_str(&format!("<image transform=\"{}\" width=\"{}\" height=\"{}\" href=\"data:image/png;base64,{}\"{style}/>", affine_attr(p.xf.a()), p.raster.w(), p.raster.h(), base64::engine::general_purpose::STANDARD.encode(png)));
            }
        }
        Kind::Adjust(_) => {}
    }
}

/// A diagram as SVG: its lines (with arrowheads and labels), its nodes' shapes and their text
/// (real text, in the diagram's type), placed by the object's transform.
fn svg_diagram(d: &crate::graph::Diagram, xf: Affine, style: &str, out: &mut String) {
    let Some(l) = d.laid.as_ref() else { return };
    let colour = |c: Rgba| {
        let (h, a) = svg_color(c);
        format!("\"{h}\" {}", if a < 0.999 { format!("opacity=\"{a:.3}\"") } else { String::new() })
    };
    out.push_str(&format!("<g transform=\"{}\"{style}>", affine_attr(xf)));
    // What it draws besides (a Gantt's grid and bars, an Ishikawa's spine), under the lines.
    for dc in &l.decor {
        let fill = dc.fill.map(colour).unwrap_or_else(|| "\"none\"".into());
        let stroke = match dc.stroke {
            Some((c, w)) => format!(" stroke={} stroke-width=\"{w:.2}\"{}", colour(c), if dc.dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{}\"", dc.dash.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(" ")) }),
            None => String::new(),
        };
        out.push_str(&format!("<path d=\"{}\" fill={fill}{stroke}/>", bez_d(&dc.path)));
    }
    for e in &l.edges {
        let dash = if !e.pattern.is_empty() {
            format!(" stroke-dasharray=\"{}\"", e.pattern.iter().map(|v| format!("{:.2}", (v * e.width).max(0.01))).collect::<Vec<_>>().join(" "))
        } else if e.dashed {
            format!(" stroke-dasharray=\"{:.2} {:.2}\"", e.width * 4.0, e.width * 3.0)
        } else if e.dotted {
            format!(" stroke-dasharray=\"0.01 {:.2}\"", (e.width * 2.4).max(2.0))
        } else {
            String::new()
        };
        out.push_str(&format!("<path d=\"{}\" fill=\"none\" stroke={} stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{dash}/>", bez_d(&crate::graph::edge_body(e)), colour(e.color), e.width));
        for head in crate::graph::edge_heads(e) {
            out.push_str(&format!("<path d=\"{}\" fill={}/>", bez_d(&head), colour(e.color)));
        }
    }
    let family = xml(&d.font);
    for n in &l.nodes {
        let path = crate::graph::node_outline(n);
        // Turned round its middle as it says.
        let turned = n.rotate.abs() > 0.01;
        if turned {
            out.push_str(&format!("<g transform=\"rotate({:.3} {:.3} {:.3})\">", n.rotate, n.rect.center().x, n.rect.center().y));
        }
        let line_c = n.outline.as_ref().and_then(|s| s.paint.main_color()).unwrap_or(n.stroke);
        let line_w = n.outline.as_ref().map(|s| s.width).unwrap_or(1.0);
        match n.shape {
            crate::graph::NodeShape::Underline if n.path.is_none() => out.push_str(&format!("<path d=\"{}\" fill=\"none\" stroke={} stroke-width=\"{:.2}\" stroke-linecap=\"round\"/>", bez_d(&path), colour(n.accent), n.accent_w)),
            crate::graph::NodeShape::Plain if n.path.is_none() => {}
            _ => {
                out.push_str(&format!("<path d=\"{}\" fill={}/>", bez_d(&path), colour(n.paint.as_ref().and_then(|p| p.main_color()).unwrap_or(n.fill))));
                if let Some((band, c)) = crate::graph::node_band(n) {
                    out.push_str(&format!("<path d=\"{}\" fill={}/>", bez_d(&band), colour(c)));
                }
                for rule in crate::graph::node_rules(n) {
                    out.push_str(&format!("<path d=\"{}\" fill=\"none\" stroke={} stroke-width=\"1\"/>", bez_d(&rule), colour(line_c)));
                }
                out.push_str(&format!("<path d=\"{}\" fill=\"none\" stroke={} stroke-width=\"{line_w:.2}\"/>", bez_d(&path), colour(line_c)));
            }
        }
        let fam = n.font.as_deref().map(xml).unwrap_or_else(|| family.clone());
        for (line, at) in n.lines.iter().zip(crate::graph::line_places(n)) {
            let base = at.y + crate::graph::line_h(line) * 0.76;
            out.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{fam}\" font-size=\"{:.2}\"{}{} fill={}>{}</text>",
                at.x,
                base,
                line.size,
                if line.bold { " font-weight=\"bold\"" } else { "" },
                if line.italic { " font-style=\"italic\"" } else { "" },
                colour(line.ink.unwrap_or(n.ink)),
                xml(&line.text)
            ));
        }
        if turned {
            out.push_str("</g>");
        }
    }
    for e in l.edges.iter().filter(|e| !e.label.is_empty()) {
        let size = d.size * 0.85;
        let w = e.label.chars().count() as f64 * size * 0.55 + 10.0;
        out.push_str(&format!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{w:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"#FFFFFF\" stroke={} stroke-width=\"0.8\"/><text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{family}\" font-size=\"{size:.2}\" text-anchor=\"middle\" fill=\"#1D1D1F\">{}</text>",
            e.label_at.x - w / 2.0,
            e.label_at.y - size * 0.75,
            size * 1.5,
            size * 0.75,
            colour(e.color),
            e.label_at.x,
            e.label_at.y + size * 0.35,
            xml(&e.label)
        ));
    }
    // The diagram's own texts (a Gantt's weeks and days).
    for lb in &l.labels {
        let anchor = if lb.align <= 0.25 { "start" } else if lb.align >= 0.75 { "end" } else { "middle" };
        out.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{family}\" font-size=\"{:.2}\"{} text-anchor=\"{anchor}\" fill={}>{}</text>",
            lb.at.x,
            lb.at.y,
            lb.size,
            if lb.bold { " font-weight=\"bold\"" } else { "" },
            colour(lb.color),
            xml(&lb.text)
        ));
    }
    out.push_str("</g>");
}

/// A chart as SVG: its filled and stroked pieces and its text (real text, in the chart's type).
fn svg_chart(c: &crate::chart::Chart, xf: Affine, out: &mut String) {
    let Some(b) = c.built.as_ref() else { return };
    let colour = |c: Rgba| {
        let (h, a) = svg_color(c);
        format!("\"{h}\"{}", if a < 0.999 { format!(" fill-opacity=\"{a:.3}\" stroke-opacity=\"{a:.3}\"") } else { String::new() })
    };
    let family = xml(&c.font);
    out.push_str(&format!("<g transform=\"{}\">", affine_attr(xf)));
    for p in &b.prims {
        match p {
            crate::chart::Prim::Fill { path, color } => out.push_str(&format!("<path d=\"{}\" fill={} fill-rule=\"evenodd\"/>", bez_d(path), colour(*color))),
            crate::chart::Prim::Line { path, color, width, dash } => {
                let dash = dash.map(|(a, b)| format!(" stroke-dasharray=\"{a:.2} {b:.2}\"")).unwrap_or_default();
                out.push_str(&format!("<path d=\"{}\" fill=\"none\" stroke={} stroke-width=\"{width:.2}\" stroke-linejoin=\"round\"{dash}/>", bez_d(path), colour(*color)));
            }
            crate::chart::Prim::Text(t) => {
                let anchor = if t.align < 0.25 {
                    "start"
                } else if t.align > 0.75 {
                    "end"
                } else {
                    "middle"
                };
                let turn = if t.angle.abs() > 1e-6 { format!(" transform=\"rotate({:.2} {:.2} {:.2})\"", t.angle.to_degrees(), t.at.x, t.at.y) } else { String::new() };
                out.push_str(&format!(
                    "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"{family}\" font-size=\"{:.2}\"{} text-anchor=\"{anchor}\" fill={}{turn}>{}</text>",
                    t.at.x,
                    t.at.y,
                    t.size,
                    if t.bold { " font-weight=\"bold\"" } else { "" },
                    colour(t.color),
                    xml(&t.text)
                ));
            }
        }
    }
    out.push_str("</g>");
}

/// An object's fills and strokes added in Appearance, over its own, as more paths.
fn svg_appearance(n: &Node, d: &str, bbox: kurbo::Rect, xf: Affine, out: &mut String, defs: &mut String, next: &mut usize) {
    for a in &n.appearance {
        match a {
            Appearance::Fill(p) => {
                let fill = paint_attr(p, bbox, defs, next, "fill");
                out.push_str(&format!("<path transform=\"{}\" d=\"{d}\" {fill} stroke=\"none\" fill-rule=\"evenodd\"/>", affine_attr(xf)));
            }
            Appearance::Stroke(st) if st.visible() => {
                let stroke = stroke_attrs(st, bbox, defs, next);
                out.push_str(&format!("<path transform=\"{}\" d=\"{d}\" fill=\"none\" {stroke}/>", affine_attr(xf)));
            }
            _ => {}
        }
    }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A page as SVG.
pub fn svg_page(tab: &DocTab, i: usize) -> String {
    let p = &tab.doc.pages[i];
    let mut body = String::new();
    let mut defs = String::new();
    let mut next = 0usize;
    if let Some(bg) = p.bg {
        let (h, a) = svg_color(bg);
        body.push_str(&format!("<rect width=\"{:.3}\" height=\"{:.3}\" fill=\"{h}\" fill-opacity=\"{a:.3}\"/>", p.w, p.h));
    }
    if let Some(m) = p.master.and_then(|m| tab.doc.masters.get(m)) {
        for n in &m.layers {
            svg_node(tab, n, &mut body, &mut defs, &mut next);
        }
    }
    for n in &p.layers {
        svg_node(tab, n, &mut body, &mut defs, &mut next);
    }
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.3}pt\" height=\"{h:.3}pt\" viewBox=\"0 0 {w:.3} {h:.3}\"><title>{t}</title><defs>{defs}</defs>{body}</svg>\n", w = p.w, h = p.h, t = xml(&tab.doc.title))
}

/// Package: a folder with the document, a PDF, its pictures, its fonts and a report.
pub fn package(tab: &DocTab, fonts: &FontDb, dir: &Path) -> Result<PathBuf, String> {
    let name = tab.title();
    let folder = dir.join(format!("{name} — paquete"));
    std::fs::create_dir_all(folder.join("Imágenes")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(folder.join("Fuentes")).map_err(|e| e.to_string())?;
    save_native(tab, fonts, &folder.join(format!("{name}.pdf")))?;
    let mut st = ExportState::new(tab);
    st.kind = ExportKind::Pdf;
    st.keep_editing = false;
    export(tab, fonts, &st, &folder.join(format!("{name} — impresión.pdf")))?;
    let mut report = format!("Paquete de «{name}» preparado por PressCraft\n\nLienzos: {}\n\nImágenes:\n", tab.doc.pages.len());
    let mut k = 0;
    tab.doc.all_nodes(&mut |n| {
        if let Kind::Pixel(p) = &n.kind {
            k += 1;
            let file = format!("{k:03} {}.png", n.name.replace('/', "-"));
            if let Ok(png) = p.raster.0.encode_png() {
                let _ = std::fs::write(folder.join("Imágenes").join(&file), png);
            }
            let ppi = 72.0 / p.xf.a().determinant().abs().sqrt();
            report.push_str(&format!("  {file}: {} × {} px, {:.0} ppp efectivos{}\n", p.raster.w(), p.raster.h(), ppi, p.source.as_ref().map(|s| format!(", origen {s}")).unwrap_or_default()));
        }
    });
    report.push_str("\nFuentes:\n");
    let mut used: Vec<(String, String)> = vec![];
    for s in &tab.doc.stories {
        for p in &s.paras {
            for r in &p.runs {
                let key = (r.fmt.family.clone(), r.fmt.style.clone());
                if !used.contains(&key) {
                    used.push(key);
                }
            }
        }
    }
    for (fam, sty) in &used {
        let face = fonts.families.get(fam).and_then(|v| v.iter().find(|f| &f.style == sty).or(v.first()).cloned());
        match face {
            Some(f) => {
                let copied = f.path.file_name().map(|n| std::fs::copy(&f.path, folder.join("Fuentes").join(n)).is_ok()).unwrap_or(false);
                report.push_str(&format!("  {fam} {sty} — {}{}\n", f.path.display(), if copied { "" } else { " (no se pudo copiar)" }));
            }
            None => report.push_str(&format!("  {fam} {sty} — FALTA en este equipo\n")),
        }
    }
    std::fs::write(folder.join("Informe.txt"), report).map_err(|e| e.to_string())?;
    Ok(folder)
}
