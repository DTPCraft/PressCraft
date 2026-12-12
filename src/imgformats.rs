//! Picture formats: a page's picture written as PNG, JPEG, WebP, AVIF, HEIF, JPEG XL, TIFF, GIF,
//! BMP, TGA, PCX, PICT, WBMP, ICO and ICNS, each with its own options (export.rs renders the
//! pages, the export window chooses), and every one of them read back as a picture (fileio.rs:
//! Open, Place, the start window's recent files).
//!
//! The image crate reads PNG, JPEG, GIF, BMP, TIFF, WebP, TGA and ICO and writes JPEG, TGA,
//! lossless WebP and (through ravif, pure Rust, without assembly) AVIF; png, tiff and gif write
//! their formats with the options the window offers; webp-rust writes lossy WebP; zune-jpegxl
//! writes JPEG XL (lossless) and jxl-oxide reads it. BMP, PCX, PICT, WBMP, ICO and ICNS are
//! written here, and PCX, PICT, WBMP and ICNS read here. HEIF (and reading AVIF) goes through
//! the system's ImageIO on macOS and iOS; elsewhere HEIF is listed dimmed and an AVIF that can't
//! be read says why.

use crate::menus::ExportKind;
use std::path::Path;

/// A picture as the encoders take it and the decoders give it: straight (not premultiplied)
/// RGBA, rows from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// The most pixels a picture read from a file may have (a damaged header asking for more is
/// refused instead of filling the memory).
const MAX_PIXELS: u64 = 400_000_000;

const DAMAGED: &str = "el archivo está dañado o incompleto";

impl Picture {
    /// A rendered page (tiny-skia keeps premultiplied colours).
    pub fn from_pixmap(pm: &tiny_skia::Pixmap) -> Picture {
        Picture { w: pm.width(), h: pm.height(), rgba: pm.clone().take_demultiplied() }
    }

    fn blank(w: u32, h: u32, fill: [u8; 4]) -> Result<Picture, String> {
        if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS {
            return Err(format!("tamaño de imagen no válido ({w} × {h})"));
        }
        Ok(Picture { w, h, rgba: fill.iter().copied().cycle().take(w as usize * h as usize * 4).collect() })
    }

    /// Every pixel fully opaque.
    pub fn opaque(&self) -> bool {
        self.rgba.chunks_exact(4).all(|p| p[3] == 255)
    }

    /// The picture over a background colour: every pixel opaque.
    pub fn flattened(&self, bg: [u8; 3]) -> Picture {
        let mut rgba = self.rgba.clone();
        for p in rgba.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for k in 0..3 {
                p[k] = ((p[k] as u32 * a + bg[k] as u32 * (255 - a) + 127) / 255) as u8;
            }
            p[3] = 255;
        }
        Picture { w: self.w, h: self.h, rgba }
    }

    /// RGB, three bytes a pixel (the alpha left out).
    pub fn rgb(&self) -> Vec<u8> {
        self.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect()
    }

    /// The picture centred on a transparent square `side` pixels wide (icons are square).
    pub fn squared(&self, side: u32) -> Picture {
        if self.w == side && self.h == side {
            return self.clone();
        }
        let mut out = Picture { w: side, h: side, rgba: vec![0; side as usize * side as usize * 4] };
        let (ox, oy) = ((side as i64 - self.w as i64) / 2, (side as i64 - self.h as i64) / 2);
        for y in 0..self.h as i64 {
            let ty = y + oy;
            if ty < 0 || ty >= side as i64 {
                continue;
            }
            for x in 0..self.w as i64 {
                let tx = x + ox;
                if tx < 0 || tx >= side as i64 {
                    continue;
                }
                let s = ((y * self.w as i64 + x) * 4) as usize;
                let t = ((ty * side as i64 + tx) * 4) as usize;
                out.rgba[t..t + 4].copy_from_slice(&self.rgba[s..s + 4]);
            }
        }
        out
    }

    fn px(&self, x: u32, y: u32) -> &[u8] {
        let i = (y as usize * self.w as usize + x as usize) * 4;
        &self.rgba[i..i + 4]
    }
}

// ---------------------------------------------------------------------------------------------
// The formats and their options

/// How the export window groups the formats in its «Formato» list (each group a section, in this
/// order; the «Exportación rápida» menu follows it too).
pub const GROUPS: &[(&str, &[ExportKind])] = &[
    ("Documento", &[ExportKind::Pdf]),
    ("Vector", &[ExportKind::Svg, ExportKind::Ai, ExportKind::Eps, ExportKind::Ps, ExportKind::Cdr, ExportKind::Cmx, ExportKind::Wmf, ExportKind::Emf, ExportKind::Dxf, ExportKind::Plt]),
    ("Imagen", &[ExportKind::Png, ExportKind::Jpeg, ExportKind::Heif, ExportKind::WebP, ExportKind::Avif, ExportKind::Jxl, ExportKind::Tiff, ExportKind::Gif]),
    ("Icono", &[ExportKind::Ico, ExportKind::Icns]),
    ("Otros mapas de bits", &[ExportKind::Bmp, ExportKind::Tga, ExportKind::Pcx, ExportKind::Pict, ExportKind::Wbmp]),
];

/// The sizes an ICO can hold, and those an ICNS can (pixels).
pub const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
pub const ICNS_SIZES: [u32; 7] = [16, 32, 64, 128, 256, 512, 1024];

impl ExportKind {
    /// Every format, in the order of the export window's list.
    pub fn all() -> impl Iterator<Item = ExportKind> {
        GROUPS.iter().flat_map(|(_, k)| k.iter().copied())
    }

    pub fn name(self) -> &'static str {
        match self {
            ExportKind::Png => "PNG",
            ExportKind::Jpeg => "JPEG",
            ExportKind::Pdf => "PDF",
            ExportKind::Svg => "SVG",
            ExportKind::Ai => "AI",
            ExportKind::Eps => "EPS",
            ExportKind::Ps => "PostScript",
            ExportKind::Cdr => "CDR",
            ExportKind::Cmx => "CMX",
            ExportKind::Wmf => "WMF",
            ExportKind::Emf => "EMF",
            ExportKind::Dxf => "DXF",
            ExportKind::Plt => "PLT (HP-GL/2)",
            ExportKind::WebP => "WebP",
            ExportKind::Avif => "AVIF",
            ExportKind::Heif => "HEIF",
            ExportKind::Jxl => "JPEG XL",
            ExportKind::Gif => "GIF",
            ExportKind::Tiff => "TIFF",
            ExportKind::Bmp => "BMP",
            ExportKind::Tga => "TGA",
            ExportKind::Pcx => "PCX",
            ExportKind::Pict => "PICT",
            ExportKind::Wbmp => "WBMP",
            ExportKind::Ico => "ICO (Windows)",
            ExportKind::Icns => "ICNS (Mac)",
        }
    }

    /// The file's extension.
    pub fn ext(self) -> &'static str {
        self.exts()[0]
    }

    /// Every extension the format's files take (the save window's filter), the usual one first.
    pub fn exts(self) -> &'static [&'static str] {
        match self {
            ExportKind::Png => &["png"],
            ExportKind::Jpeg => &["jpg", "jpeg"],
            ExportKind::Pdf => &["pdf"],
            ExportKind::Svg => &["svg"],
            ExportKind::Ai => &["ai"],
            ExportKind::Eps => &["eps"],
            ExportKind::Ps => &["ps"],
            ExportKind::Cdr => &["cdr"],
            ExportKind::Cmx => &["cmx"],
            ExportKind::Wmf => &["wmf"],
            ExportKind::Emf => &["emf"],
            ExportKind::Dxf => &["dxf"],
            ExportKind::Plt => &["plt", "hpgl"],
            ExportKind::WebP => &["webp"],
            ExportKind::Avif => &["avif"],
            ExportKind::Heif => &["heic", "heif"],
            ExportKind::Jxl => &["jxl"],
            ExportKind::Gif => &["gif"],
            ExportKind::Tiff => &["tif", "tiff"],
            ExportKind::Bmp => &["bmp"],
            ExportKind::Tga => &["tga"],
            ExportKind::Pcx => &["pcx"],
            ExportKind::Pict => &["pict", "pct", "pic"],
            ExportKind::Wbmp => &["wbmp"],
            ExportKind::Ico => &["ico"],
            ExportKind::Icns => &["icns"],
        }
    }

    /// The format's pop-up help in the list.
    pub fn tip(self) -> &'static str {
        match self {
            ExportKind::Pdf => "Documento vectorial para imprimir y compartir",
            ExportKind::Svg => "Dibujo vectorial para la web",
            ExportKind::Ai => "Dibujo vectorial editable en otros programas de diseño, todos los Lienzos",
            ExportKind::Eps => "PostScript encapsulado: un archivo por Lienzo",
            ExportKind::Ps => "PostScript para imprimir: todos los Lienzos en un archivo",
            ExportKind::Cdr => "Dibujo vectorial: todos los Lienzos, con sus capas",
            ExportKind::Cmx => "Intercambio vectorial: todos los Lienzos",
            ExportKind::Wmf => "Metarchivo de Windows: un archivo por Lienzo",
            ExportKind::Emf => "Metarchivo mejorado, con curvas: un archivo por Lienzo",
            ExportKind::Dxf => "Planos y corte: contornos, un archivo por Lienzo",
            ExportKind::Plt => "Plóteres y cortadoras: contornos, un archivo por Lienzo",
            ExportKind::Png => "Sin pérdida, con transparencia",
            ExportKind::Jpeg => "Fotografías: archivos pequeños, sin transparencia",
            ExportKind::Heif => "Fotografías de alta eficiencia, con transparencia",
            ExportKind::WebP => "Para la web: con o sin pérdida, con transparencia",
            ExportKind::Avif => "Muy comprimido, con transparencia",
            ExportKind::Jxl => "Sin pérdida, con transparencia",
            ExportKind::Tiff => "Impresión y archivo: sin pérdida, con transparencia",
            ExportKind::Gif => "Hasta 256 colores, con un color transparente",
            ExportKind::Ico => "Icono de Windows: varios tamaños en un archivo",
            ExportKind::Icns => "Icono de Mac: varios tamaños en un archivo",
            ExportKind::Bmp => "Mapa de bits sin comprimir, o con RLE a 256 colores",
            ExportKind::Tga => "Mapa de bits con transparencia y compresión RLE",
            ExportKind::Pcx => "Mapa de bits clásico, comprimido con RLE",
            ExportKind::Pict => "Imagen clásica de Mac, comprimida con PackBits",
            ExportKind::Wbmp => "Blanco y negro, un bit por píxel",
        }
    }

    /// A picture (not a vector document: those are in the «Documento» and «Vector» sections).
    pub fn is_raster(self) -> bool {
        !GROUPS.iter().any(|(g, kinds)| matches!(*g, "Documento" | "Vector") && kinds.contains(&self))
    }

    pub fn is_icon(self) -> bool {
        matches!(self, ExportKind::Ico | ExportKind::Icns)
    }

    /// The vector format vecexport.rs writes for it (AI, PDF and SVG are written elsewhere).
    pub fn vector(self) -> Option<crate::vecexport::VecFormat> {
        use crate::vecexport::VecFormat as V;
        Some(match self {
            ExportKind::Eps => V::Eps,
            ExportKind::Ps => V::Ps,
            ExportKind::Cdr => V::Cdr,
            ExportKind::Cmx => V::Cmx,
            ExportKind::Wmf => V::Wmf,
            ExportKind::Emf => V::Emf,
            ExportKind::Dxf => V::Dxf,
            ExportKind::Plt => V::Plt,
            _ => return None,
        })
    }

    /// Whether the format keeps transparency with these options.
    pub fn alpha(self, o: &ImgOptions) -> bool {
        match self {
            ExportKind::Png | ExportKind::WebP | ExportKind::Avif | ExportKind::Heif | ExportKind::Jxl | ExportKind::Tiff | ExportKind::Gif | ExportKind::Tga | ExportKind::Ico | ExportKind::Icns => true,
            ExportKind::Bmp => o.bmp == BmpDepth::Rgba32,
            _ => false,
        }
    }

    /// Whether the format can hold transparency at all (with some option).
    pub fn has_alpha(self) -> bool {
        self.alpha(&ImgOptions { bmp: BmpDepth::Rgba32, ..ImgOptions::default() })
    }

    /// Why this system can't write the format (None: it can).
    pub fn unavailable(self) -> Option<&'static str> {
        match self {
            ExportKind::Heif if !can_write_heif() => Some(if cfg!(any(target_os = "macos", target_os = "ios")) { "Este sistema no tiene el codificador HEIF" } else { "HEIF solo se puede escribir en macOS, iPadOS e iOS" }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TiffCompression {
    None,
    Lzw,
    Deflate,
    PackBits,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BmpDepth {
    Indexed8,
    Rgb24,
    Rgba32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PcxDepth {
    Indexed8,
    Rgb24,
}

/// Each format's own options (the export window shows the chosen format's).
#[derive(Clone, Debug, PartialEq)]
pub struct ImgOptions {
    /// PNG: 0 fast, 1 normal, 2 smallest.
    pub png_level: u8,
    pub webp_lossless: bool,
    pub webp_quality: u8,
    pub avif_quality: u8,
    /// AVIF: 1 (slowest, smallest) to 10 (fastest).
    pub avif_speed: u8,
    pub heif_quality: u8,
    /// JPEG XL: 1 to 9, more is smaller and slower.
    pub jxl_effort: u8,
    pub gif_colors: u16,
    pub gif_dither: bool,
    pub tiff: TiffCompression,
    pub bmp: BmpDepth,
    /// BMP at 8 bits: run-length compression.
    pub bmp_rle: bool,
    pub tga_rle: bool,
    pub pcx: PcxDepth,
    /// WBMP: error diffusion (otherwise a threshold).
    pub wbmp_dither: bool,
    pub wbmp_threshold: u8,
    pub ico_sizes: Vec<u32>,
    /// ICO: every size as PNG (otherwise only 256 px; the smaller ones as bitmaps, as the oldest
    /// systems read them).
    pub ico_png: bool,
    pub icns_sizes: Vec<u32>,
}

impl Default for ImgOptions {
    fn default() -> Self {
        ImgOptions {
            png_level: 1,
            webp_lossless: false,
            webp_quality: 85,
            avif_quality: 75,
            avif_speed: 9,
            heif_quality: 85,
            jxl_effort: 7,
            gif_colors: 256,
            gif_dither: true,
            tiff: TiffCompression::Lzw,
            bmp: BmpDepth::Rgb24,
            bmp_rle: false,
            tga_rle: true,
            pcx: PcxDepth::Rgb24,
            wbmp_dither: true,
            wbmp_threshold: 128,
            ico_sizes: vec![16, 32, 48, 256],
            ico_png: false,
            icns_sizes: ICNS_SIZES.to_vec(),
        }
    }
}

/// Whether this system writes HEIF (ImageIO on macOS and iOS, when it has the encoder).
pub fn can_write_heif() -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *CAN.get_or_init(|| apple::can_write("public.heic"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        false
    }
}

// ---------------------------------------------------------------------------------------------
// Writing

/// A picture in a format (icons: `encode_ico`, `encode_icns`, with one picture per size). The
/// picture comes already over its background where the format or the options keep no
/// transparency; `dpi` is written where the format has room for it; `jpeg_quality` is the export
/// window's JPEG quality.
pub fn encode(kind: ExportKind, pic: &Picture, dpi: f64, o: &ImgOptions, jpeg_quality: u8) -> Result<Vec<u8>, String> {
    if pic.w == 0 || pic.h == 0 {
        return Err("Lienzo vacío".into());
    }
    match kind {
        ExportKind::Png => encode_png(pic, dpi, o.png_level),
        ExportKind::Jpeg => encode_jpeg(pic, dpi, jpeg_quality),
        ExportKind::WebP => encode_webp(pic, o.webp_lossless, o.webp_quality),
        ExportKind::Avif => encode_avif(pic, o.avif_quality, o.avif_speed),
        ExportKind::Heif => encode_heif(pic, o.heif_quality, dpi),
        ExportKind::Jxl => encode_jxl(pic, o.jxl_effort),
        ExportKind::Gif => encode_gif(pic, o.gif_colors, o.gif_dither),
        ExportKind::Tiff => encode_tiff(pic, dpi, o.tiff),
        ExportKind::Bmp => Ok(encode_bmp(pic, dpi, o.bmp, o.bmp_rle)),
        ExportKind::Tga => encode_tga(pic, o.tga_rle),
        ExportKind::Pcx => Ok(encode_pcx(pic, dpi, o.pcx)),
        ExportKind::Pict => Ok(encode_pict(pic, dpi)),
        ExportKind::Wbmp => Ok(encode_wbmp(pic, o.wbmp_dither, o.wbmp_threshold)),
        ExportKind::Ico => encode_ico(std::slice::from_ref(pic), o.ico_png),
        ExportKind::Icns => encode_icns(std::slice::from_ref(pic)),
        ExportKind::Pdf | ExportKind::Svg | ExportKind::Ai | ExportKind::Eps | ExportKind::Ps | ExportKind::Cdr | ExportKind::Cmx | ExportKind::Wmf | ExportKind::Emf | ExportKind::Dxf | ExportKind::Plt => Err("no es un formato de imagen".into()),
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Pixels per metre at a resolution in pixels per inch.
fn ppm(dpi: f64) -> u32 {
    (dpi.max(1.0) / 0.0254).round() as u32
}

pub fn encode_png(pic: &Picture, dpi: f64, level: u8) -> Result<Vec<u8>, String> {
    png_alpha(pic, dpi, level, !pic.opaque())
}

/// A PNG with its alpha, or (an opaque picture: smaller) without it.
fn png_alpha(pic: &Picture, dpi: f64, level: u8, alpha: bool) -> Result<Vec<u8>, String> {
    let opaque = !alpha;
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, pic.w, pic.h);
        e.set_color(if opaque { png::ColorType::Rgb } else { png::ColorType::Rgba });
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(match level {
            0 => png::Compression::Fast,
            1 => png::Compression::Balanced,
            _ => png::Compression::High,
        });
        e.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm(dpi), yppu: ppm(dpi), unit: png::Unit::Meter }));
        let mut w = e.write_header().map_err(err)?;
        if opaque {
            w.write_image_data(&pic.rgb()).map_err(err)?;
        } else {
            w.write_image_data(&pic.rgba).map_err(err)?;
        }
        w.finish().map_err(err)?;
    }
    Ok(out)
}

pub fn encode_jpeg(pic: &Picture, dpi: f64, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
    e.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(dpi.round().clamp(1.0, 65535.0) as u16));
    e.encode(&pic.rgb(), pic.w, pic.h, image::ExtendedColorType::Rgb8).map_err(err)?;
    Ok(buf)
}

fn encode_webp(pic: &Picture, lossless: bool, quality: u8) -> Result<Vec<u8>, String> {
    if pic.w > 16383 || pic.h > 16383 {
        return Err("WebP admite como mucho 16 383 píxeles de lado: baja la resolución".into());
    }
    if lossless {
        let mut buf = Vec::new();
        let (data, ct) = if pic.opaque() { (pic.rgb(), image::ExtendedColorType::Rgb8) } else { (pic.rgba.clone(), image::ExtendedColorType::Rgba8) };
        image::codecs::webp::WebPEncoder::new_lossless(&mut buf).encode(&data, pic.w, pic.h, ct).map_err(err)?;
        return Ok(buf);
    }
    let img = webp_rust::ImageBuffer { width: pic.w as usize, height: pic.h as usize, rgba: pic.rgba.clone() };
    // Method 2: this encoder's smallest files for their quality and several times faster than its
    // higher methods (method 0 loses the picture).
    let cfg = webp_rust::LossyEncodingConfig { quality: quality.min(100) as f32, method: 2, no_alpha: pic.opaque(), ..Default::default() };
    webp_rust::encode_lossy_with_config(&img, &cfg, None).map_err(err)
}

fn encode_avif(pic: &Picture, quality: u8, speed: u8) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut buf = Vec::new();
    let (data, ct) = if pic.opaque() { (pic.rgb(), image::ExtendedColorType::Rgb8) } else { (pic.rgba.clone(), image::ExtendedColorType::Rgba8) };
    image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut buf, speed.clamp(1, 10), quality.clamp(1, 100)).write_image(&data, pic.w, pic.h, ct).map_err(err)?;
    Ok(buf)
}

fn encode_heif(pic: &Picture, quality: u8, dpi: f64) -> Result<Vec<u8>, String> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        if !can_write_heif() {
            return Err(ExportKind::Heif.unavailable().unwrap_or("HEIF no está disponible").into());
        }
        apple::encode("public.heic", pic, quality as f64 / 100.0, dpi)
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        let _ = (pic, quality, dpi);
        Err(ExportKind::Heif.unavailable().unwrap_or("HEIF no está disponible").into())
    }
}

fn encode_jxl(pic: &Picture, effort: u8) -> Result<Vec<u8>, String> {
    use zune_core::bit_depth::BitDepth;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::EncoderOptions;
    if pic.w < 2 || pic.h < 2 {
        return Err("JPEG XL necesita al menos 2 × 2 píxeles".into());
    }
    let opaque = pic.opaque();
    let data = if opaque { pic.rgb() } else { pic.rgba.clone() };
    // The encoder's effort is how many rows it studies before choosing its codes (0 to 127).
    let effort = [2u8, 4, 8, 16, 24, 32, 48, 80, 127][effort.clamp(1, 9) as usize - 1];
    let opts = EncoderOptions::new(pic.w as usize, pic.h as usize, if opaque { ColorSpace::RGB } else { ColorSpace::RGBA }, BitDepth::Eight).set_effort(effort);
    let mut out = Vec::new();
    zune_jpegxl::JxlSimpleEncoder::new(&data, opts).encode(&mut out).map_err(|e| format!("{e:?}"))?;
    Ok(out)
}

fn encode_tga(pic: &Picture, rle: bool) -> Result<Vec<u8>, String> {
    if pic.w > 65535 || pic.h > 65535 {
        return Err("TGA admite como mucho 65 535 píxeles de lado".into());
    }
    let mut buf = Vec::new();
    let mut e = image::codecs::tga::TgaEncoder::new(&mut buf);
    if !rle {
        e = e.disable_rle();
    }
    if pic.opaque() {
        e.encode(&pic.rgb(), pic.w, pic.h, image::ExtendedColorType::Rgb8).map_err(err)?;
    } else {
        e.encode(&pic.rgba, pic.w, pic.h, image::ExtendedColorType::Rgba8).map_err(err)?;
    }
    Ok(buf)
}

fn encode_tiff(pic: &Picture, dpi: f64, c: TiffCompression) -> Result<Vec<u8>, String> {
    use tiff::encoder::{colortype, Compression, DeflateLevel, Predictor, Rational, TiffEncoder};
    use tiff::tags::{ResolutionUnit, Tag};
    let (compression, predictor) = match c {
        TiffCompression::None => (Compression::Uncompressed, Predictor::None),
        TiffCompression::Lzw => (Compression::Lzw, Predictor::Horizontal),
        TiffCompression::Deflate => (Compression::Deflate(DeflateLevel::Balanced), Predictor::Horizontal),
        TiffCompression::PackBits => (Compression::Packbits, Predictor::None),
    };
    let res = Rational { n: (dpi.max(1.0) * 100.0).round() as u32, d: 100 };
    let mut cur = std::io::Cursor::new(Vec::new());
    {
        let mut enc = TiffEncoder::new(&mut cur).map_err(err)?.with_compression(compression).with_predictor(predictor);
        if pic.opaque() {
            let mut img = enc.new_image::<colortype::RGB8>(pic.w, pic.h).map_err(err)?;
            img.resolution(ResolutionUnit::Inch, res);
            img.write_data(&pic.rgb()).map_err(err)?;
        } else {
            let mut img = enc.new_image::<colortype::RGBA8>(pic.w, pic.h).map_err(err)?;
            // The fourth sample is the alpha, not premultiplied (ExtraSamples 2).
            img.encoder().write_tag(Tag::ExtraSamples, &[2u16][..]).map_err(err)?;
            img.resolution(ResolutionUnit::Inch, res);
            img.write_data(&pic.rgba).map_err(err)?;
        }
    }
    Ok(cur.into_inner())
}

fn encode_gif(pic: &Picture, colors: u16, dither: bool) -> Result<Vec<u8>, String> {
    if pic.w > 65535 || pic.h > 65535 {
        return Err("GIF admite como mucho 65 535 píxeles de lado".into());
    }
    let q = quantize(pic, colors.clamp(2, 256) as usize, dither, true);
    let mut pal: Vec<u8> = q.palette.iter().flatten().copied().collect();
    // At least two colours (a one-colour palette has no room for its size).
    while pal.len() < 6 {
        pal.extend_from_slice(&[0, 0, 0]);
    }
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, pic.w as u16, pic.h as u16, &pal).map_err(err)?;
        let frame = gif::Frame { width: pic.w as u16, height: pic.h as u16, buffer: std::borrow::Cow::Borrowed(&q.index), transparent: q.key, ..Default::default() };
        enc.write_frame(&frame).map_err(err)?;
    }
    Ok(out)
}

fn le16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn le32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn be16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_be_bytes());
}
fn be32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_be_bytes());
}

/// BMP: 8 bits with a palette (optionally RLE), 24 bits, or 32 bits with alpha (a version 5
/// header with its masks, the way every system reads the alpha). Rows go from the bottom.
pub fn encode_bmp(pic: &Picture, dpi: f64, depth: BmpDepth, rle: bool) -> Vec<u8> {
    let (w, h) = (pic.w as usize, pic.h as usize);
    let mut data = Vec::new();
    let mut palette: Vec<[u8; 3]> = vec![];
    let mut compression = 0u32;
    let bpp: u16;
    match depth {
        BmpDepth::Rgba32 => {
            bpp = 32;
            compression = 3;
            data.reserve(w * h * 4);
            for y in (0..h).rev() {
                for p in pic.rgba[y * w * 4..(y + 1) * w * 4].chunks_exact(4) {
                    data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
        }
        BmpDepth::Rgb24 => {
            bpp = 24;
            let stride = (w * 3 + 3) & !3;
            data.reserve(stride * h);
            for y in (0..h).rev() {
                for p in pic.rgba[y * w * 4..(y + 1) * w * 4].chunks_exact(4) {
                    data.extend_from_slice(&[p[2], p[1], p[0]]);
                }
                data.resize(data.len() + stride - w * 3, 0);
            }
        }
        BmpDepth::Indexed8 => {
            bpp = 8;
            let q = quantize(pic, 256, false, false);
            palette = q.palette;
            if rle {
                compression = 1;
                for y in (0..h).rev() {
                    rle8_row(&q.index[y * w..(y + 1) * w], &mut data);
                }
                // The last line's end becomes the bitmap's end.
                data.truncate(data.len() - 2);
                data.extend_from_slice(&[0, 1]);
            } else {
                let stride = (w + 3) & !3;
                for y in (0..h).rev() {
                    data.extend_from_slice(&q.index[y * w..(y + 1) * w]);
                    data.resize(data.len() + stride - w, 0);
                }
            }
        }
    }
    let info = if depth == BmpDepth::Rgba32 { 124u32 } else { 40 };
    let offset = 14 + info + palette.len() as u32 * 4;
    let mut o = Vec::with_capacity(offset as usize + data.len());
    o.extend_from_slice(b"BM");
    le32(&mut o, offset + data.len() as u32);
    le32(&mut o, 0);
    le32(&mut o, offset);
    le32(&mut o, info);
    le32(&mut o, w as u32);
    le32(&mut o, h as u32);
    le16(&mut o, 1);
    le16(&mut o, bpp);
    le32(&mut o, compression);
    le32(&mut o, data.len() as u32);
    le32(&mut o, ppm(dpi));
    le32(&mut o, ppm(dpi));
    le32(&mut o, palette.len() as u32);
    le32(&mut o, 0);
    if info == 124 {
        for m in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
            le32(&mut o, m);
        }
        // sRGB, so the end points and gammas that follow are unused; then the version 5 fields
        // (macOS reads the alpha of this header, not of version 4's): pictures' rendering intent
        // and no profile.
        le32(&mut o, 0x7352_4742);
        o.resize(o.len() + 36 + 12, 0);
        le32(&mut o, 4);
        o.resize(o.len() + 12, 0);
    }
    for c in &palette {
        o.extend_from_slice(&[c[2], c[1], c[0], 0]);
    }
    o.extend_from_slice(&data);
    o
}

/// One row of an 8-bit BMP in RLE: runs of a colour, literal stretches, then the line's end.
fn rle8_row(row: &[u8], out: &mut Vec<u8>) {
    let n = row.len();
    let mut i = 0;
    while i < n {
        let mut run = 1;
        while i + run < n && row[i + run] == row[i] && run < 255 {
            run += 1;
        }
        if run >= 2 {
            out.extend_from_slice(&[run as u8, row[i]]);
            i += run;
            continue;
        }
        // Literal pixels until a run starts.
        let start = i;
        let mut j = i;
        while j < n && j - start < 255 {
            if j + 1 < n && row[j + 1] == row[j] {
                break;
            }
            j += 1;
        }
        let k = j - start;
        if k >= 3 {
            out.extend_from_slice(&[0, k as u8]);
            out.extend_from_slice(&row[start..j]);
            if k % 2 == 1 {
                out.push(0);
            }
        } else {
            for &v in &row[start..j] {
                out.extend_from_slice(&[1, v]);
            }
        }
        i = j;
    }
    out.extend_from_slice(&[0, 0]);
}

/// PCX (version 5): 24 bits as three planes, or 8 bits with its 256-colour palette at the end;
/// every line run-length encoded.
pub fn encode_pcx(pic: &Picture, dpi: f64, depth: PcxDepth) -> Vec<u8> {
    let (w, h) = (pic.w.min(65536) as usize, pic.h.min(65536) as usize);
    let bpl = (w + 1) & !1;
    let planes: u8 = if depth == PcxDepth::Rgb24 { 3 } else { 1 };
    let mut o = Vec::with_capacity(128 + w * h * planes as usize);
    o.extend_from_slice(&[0x0A, 5, 1, 8]);
    le16(&mut o, 0);
    le16(&mut o, 0);
    le16(&mut o, (w - 1) as u16);
    le16(&mut o, (h - 1) as u16);
    let d = dpi.round().clamp(1.0, 65535.0) as u16;
    le16(&mut o, d);
    le16(&mut o, d);
    o.resize(16 + 48, 0);
    o.push(0);
    o.push(planes);
    le16(&mut o, bpl as u16);
    le16(&mut o, 1);
    o.resize(128, 0);
    let mut line = vec![0u8; bpl * planes as usize];
    match depth {
        PcxDepth::Rgb24 => {
            for y in 0..h {
                for x in 0..w {
                    let p = pic.px(x as u32, y as u32);
                    line[x] = p[0];
                    line[bpl + x] = p[1];
                    line[2 * bpl + x] = p[2];
                }
                pcx_rle(&line, &mut o);
            }
        }
        PcxDepth::Indexed8 => {
            let q = quantize(pic, 256, false, false);
            let pw = pic.w as usize;
            for y in 0..h {
                line[..w].copy_from_slice(&q.index[y * pw..y * pw + w]);
                pcx_rle(&line, &mut o);
            }
            o.push(0x0C);
            for k in 0..256 {
                o.extend_from_slice(&q.palette.get(k).copied().unwrap_or([0, 0, 0]));
            }
        }
    }
    o
}

fn pcx_rle(line: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < line.len() {
        let v = line[i];
        let mut run = 1;
        while i + run < line.len() && line[i + run] == v && run < 63 {
            run += 1;
        }
        if run > 1 || v >= 0xC0 {
            out.push(0xC0 | run as u8);
        }
        out.push(v);
        i += run;
    }
}

/// Apple's PackBits: runs of 2 to 128 equal bytes, and literal stretches of up to 128.
fn packbits(src: &[u8], out: &mut Vec<u8>) {
    let n = src.len();
    let mut i = 0;
    while i < n {
        let mut run = 1;
        while i + run < n && src[i + run] == src[i] && run < 128 {
            run += 1;
        }
        if run >= 2 {
            out.push((1 - run as i16) as i8 as u8);
            out.push(src[i]);
            i += run;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < n && j - start < 128 {
            if j + 1 < n && src[j + 1] == src[j] {
                break;
            }
            j += 1;
        }
        out.push((j - start - 1) as u8);
        out.extend_from_slice(&src[start..j]);
        i = j;
    }
}

fn unpackbits(src: &[u8], want: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(want);
    let mut i = 0;
    while i < src.len() && out.len() < want {
        let n = src[i] as i8;
        i += 1;
        if n >= 0 {
            let k = n as usize + 1;
            let end = (i + k).min(src.len());
            out.extend_from_slice(&src[i..end]);
            i += k;
        } else if n != -128 {
            if let Some(&v) = src.get(i) {
                out.extend(std::iter::repeat_n(v, (1 - n as isize) as usize));
            }
            i += 1;
        }
    }
    out.resize(want, 0);
    out
}

/// PackBits on 16-bit words (a PICT's 16-bit pixels).
fn unpackbits16(src: &[u8], want: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(want);
    let mut i = 0;
    while i < src.len() && out.len() < want {
        let n = src[i] as i8;
        i += 1;
        if n >= 0 {
            let k = (n as usize + 1) * 2;
            let end = (i + k).min(src.len());
            out.extend_from_slice(&src[i..end]);
            i += k;
        } else if n != -128 {
            if i + 2 <= src.len() {
                for _ in 0..(1 - n as isize) {
                    out.extend_from_slice(&src[i..i + 2]);
                }
            }
            i += 2;
        }
    }
    out.resize(want, 0);
    out
}

/// PICT (QuickDraw picture, version 2): the picture as 32-bit direct pixels, each row's red,
/// green and blue packed apart with PackBits (pack type 4), with its resolution; wider than a
/// pixel map holds (4 095 pixels), it goes in side-by-side strips.
pub fn encode_pict(pic: &Picture, dpi: f64) -> Vec<u8> {
    let (w, h) = (pic.w.min(32767) as usize, pic.h.min(32767) as usize);
    let fixed = |v: f64| (v.clamp(1.0, 32767.0) * 65536.0).round() as u32;
    let rect = |o: &mut Vec<u8>, top: usize, left: usize, bottom: usize, right: usize| {
        for v in [top, left, bottom, right] {
            be16(o, v as u16);
        }
    };
    let mut o = vec![0u8; 512];
    be16(&mut o, 0);
    rect(&mut o, 0, 0, h, w);
    be16(&mut o, 0x0011);
    be16(&mut o, 0x02FF);
    // The extended header: its resolution and its size in pixels.
    be16(&mut o, 0x0C00);
    be16(&mut o, 0xFFFE);
    be16(&mut o, 0);
    be32(&mut o, fixed(dpi));
    be32(&mut o, fixed(dpi));
    rect(&mut o, 0, 0, h, w);
    be32(&mut o, 0);
    be16(&mut o, 0x001E);
    be16(&mut o, 0x0001);
    be16(&mut o, 10);
    rect(&mut o, 0, 0, h, w);
    const STRIP: usize = 4000;
    let mut x0 = 0;
    while x0 < w {
        let x1 = (x0 + STRIP).min(w);
        let sw = x1 - x0;
        be16(&mut o, 0x009A);
        be32(&mut o, 0x0000_00FF);
        let row_bytes = sw * 4;
        be16(&mut o, 0x8000 | row_bytes as u16);
        rect(&mut o, 0, x0, h, x1);
        be16(&mut o, 0);
        be16(&mut o, 4);
        be32(&mut o, 0);
        be32(&mut o, fixed(dpi));
        be32(&mut o, fixed(dpi));
        be16(&mut o, 16);
        be16(&mut o, 32);
        be16(&mut o, 3);
        be16(&mut o, 8);
        be32(&mut o, 0);
        be32(&mut o, 0);
        be32(&mut o, 0);
        rect(&mut o, 0, x0, h, x1);
        rect(&mut o, 0, x0, h, x1);
        be16(&mut o, 0);
        let mut planes = vec![0u8; sw * 3];
        let mut packed = Vec::with_capacity(sw * 3 + sw / 64 + 4);
        for y in 0..h {
            for x in 0..sw {
                let p = pic.px((x0 + x) as u32, y as u32);
                planes[x] = p[0];
                planes[sw + x] = p[1];
                planes[2 * sw + x] = p[2];
            }
            if row_bytes < 8 {
                // Rows this short aren't packed: the pixels as they are (pad, red, green, blue).
                for x in 0..sw {
                    o.extend_from_slice(&[0, planes[x], planes[sw + x], planes[2 * sw + x]]);
                }
                continue;
            }
            packed.clear();
            packbits(&planes, &mut packed);
            if row_bytes > 250 {
                be16(&mut o, packed.len() as u16);
            } else {
                o.push(packed.len() as u8);
            }
            o.extend_from_slice(&packed);
        }
        if o.len() % 2 == 1 {
            o.push(0);
        }
        x0 = x1;
    }
    be16(&mut o, 0x00FF);
    let size = o.len() - 512;
    o[512..514].copy_from_slice(&(size as u16).to_be_bytes());
    o
}

/// WBMP (type 0): one bit a pixel, 1 white; the grey of the picture over a threshold, or spread
/// by error diffusion.
pub fn encode_wbmp(pic: &Picture, dither: bool, threshold: u8) -> Vec<u8> {
    let (w, h) = (pic.w as usize, pic.h as usize);
    let mut o = vec![0u8, 0];
    uintvar(&mut o, pic.w);
    uintvar(&mut o, pic.h);
    let grey: Vec<f32> = pic.rgba.chunks_exact(4).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
    let bits = to_bits(&grey, w, h, dither, threshold);
    let stride = w.div_ceil(8);
    for y in 0..h {
        let mut row = vec![0u8; stride];
        for x in 0..w {
            if bits[y * w + x] {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        o.extend_from_slice(&row);
    }
    o
}

/// Each pixel white (true) or black from its grey: over a threshold, or Floyd–Steinberg.
fn to_bits(grey: &[f32], w: usize, h: usize, dither: bool, threshold: u8) -> Vec<bool> {
    if !dither {
        return grey.iter().map(|&g| g >= threshold as f32).collect();
    }
    let mut out = vec![false; w * h];
    let mut cur = vec![0f32; w + 2];
    let mut next = vec![0f32; w + 2];
    for y in 0..h {
        std::mem::swap(&mut cur, &mut next);
        next.iter_mut().for_each(|v| *v = 0.0);
        let left = y % 2 == 1;
        for k in 0..w {
            let x = if left { w - 1 - k } else { k };
            let v = grey[y * w + x] + cur[x + 1];
            let white = v >= 127.5;
            out[y * w + x] = white;
            let e = v - if white { 255.0 } else { 0.0 };
            let (fwd, back) = if left { (x, x + 2) } else { (x + 2, x) };
            cur[fwd] += e * 7.0 / 16.0;
            next[back] += e * 3.0 / 16.0;
            next[x + 1] += e * 5.0 / 16.0;
            next[fwd] += e / 16.0;
        }
    }
    out
}

/// A WBMP number: seven bits a byte, the first ones marked as followed by more.
fn uintvar(o: &mut Vec<u8>, v: u32) {
    let mut groups = vec![(v & 0x7F) as u8];
    let mut v = v >> 7;
    while v > 0 {
        groups.push((v & 0x7F) as u8 | 0x80);
        v >>= 7;
    }
    o.extend(groups.iter().rev());
}

/// ICO: one picture per size; 256 pixels (and every size, with `png`) as PNG, the smaller ones
/// as 32-bit bitmaps with their mask, as every version of Windows reads them.
pub fn encode_ico(frames: &[Picture], png: bool) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("elige al menos un tamaño".into());
    }
    let mut images: Vec<Vec<u8>> = vec![];
    for f in frames {
        if f.w > 256 || f.h > 256 {
            return Err("un icono ICO tiene como mucho 256 píxeles de lado".into());
        }
        // Always with alpha: Windows reads only those PNGs in an icon.
        if png || f.w >= 256 {
            images.push(png_alpha(f, 72.0, 2, true)?);
            continue;
        }
        let (w, h) = (f.w as usize, f.h as usize);
        let mask_stride = w.div_ceil(32) * 4;
        let mut b = Vec::with_capacity(40 + w * h * 4 + mask_stride * h);
        le32(&mut b, 40);
        le32(&mut b, w as u32);
        le32(&mut b, h as u32 * 2);
        le16(&mut b, 1);
        le16(&mut b, 32);
        le32(&mut b, 0);
        le32(&mut b, (w * h * 4 + mask_stride * h) as u32);
        b.resize(40, 0);
        for y in (0..h).rev() {
            for p in f.rgba[y * w * 4..(y + 1) * w * 4].chunks_exact(4) {
                b.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
        }
        for y in (0..h).rev() {
            let mut row = vec![0u8; mask_stride];
            for x in 0..w {
                if f.rgba[(y * w + x) * 4 + 3] == 0 {
                    row[x / 8] |= 0x80 >> (x % 8);
                }
            }
            b.extend_from_slice(&row);
        }
        images.push(b);
    }
    let mut o = Vec::new();
    le16(&mut o, 0);
    le16(&mut o, 1);
    le16(&mut o, frames.len() as u16);
    let mut offset = 6 + 16 * frames.len() as u32;
    for (f, img) in frames.iter().zip(&images) {
        o.push(if f.w >= 256 { 0 } else { f.w as u8 });
        o.push(if f.h >= 256 { 0 } else { f.h as u8 });
        o.extend_from_slice(&[0, 0]);
        le16(&mut o, 1);
        le16(&mut o, 32);
        le32(&mut o, img.len() as u32);
        le32(&mut o, offset);
        offset += img.len() as u32;
    }
    for img in images {
        o.extend_from_slice(&img);
    }
    Ok(o)
}

/// ICNS: each size where the Mac looks for it — 16 and 32 pixels also as the classic
/// run-length colour and mask (every version of macOS shows those), the rest as PNG, and each
/// one again as the double-resolution picture of the size half as big.
pub fn encode_icns(frames: &[Picture]) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("elige al menos un tamaño".into());
    }
    let mut entries: Vec<([u8; 4], Vec<u8>)> = vec![];
    let mut frames: Vec<&Picture> = frames.iter().collect();
    frames.sort_by_key(|f| f.w);
    for f in frames {
        if f.w != f.h {
            return Err("un icono ICNS es cuadrado".into());
        }
        let png = |f: &Picture| encode_png(f, 72.0, 2);
        match f.w {
            16 | 32 => {
                let (color, mask) = if f.w == 16 { (*b"is32", *b"s8mk") } else { (*b"il32", *b"l8mk") };
                let mut data = Vec::new();
                for k in 0..3 {
                    let channel: Vec<u8> = f.rgba.chunks_exact(4).map(|p| p[k]).collect();
                    icns_rle(&channel, &mut data);
                }
                entries.push((color, data));
                entries.push((mask, f.rgba.chunks_exact(4).map(|p| p[3]).collect()));
                if f.w == 32 {
                    entries.push((*b"ic11", png(f)?));
                }
            }
            64 => entries.push((*b"ic12", png(f)?)),
            128 => entries.push((*b"ic07", png(f)?)),
            256 => {
                let p = png(f)?;
                entries.push((*b"ic08", p.clone()));
                entries.push((*b"ic13", p));
            }
            512 => {
                let p = png(f)?;
                entries.push((*b"ic09", p.clone()));
                entries.push((*b"ic14", p));
            }
            1024 => entries.push((*b"ic10", png(f)?)),
            s => return Err(format!("un icono ICNS no tiene el tamaño {s}")),
        }
    }
    let total: usize = 8 + entries.iter().map(|(_, d)| 8 + d.len()).sum::<usize>();
    let mut o = Vec::with_capacity(total);
    o.extend_from_slice(b"icns");
    be32(&mut o, total as u32);
    for (t, d) in entries {
        o.extend_from_slice(&t);
        be32(&mut o, d.len() as u32 + 8);
        o.extend_from_slice(&d);
    }
    Ok(o)
}

/// The run-length coding of an ICNS's colour channels: runs of 3 to 130 bytes, literal
/// stretches of up to 128.
fn icns_rle(src: &[u8], out: &mut Vec<u8>) {
    let n = src.len();
    let mut i = 0;
    while i < n {
        let mut run = 1;
        while i + run < n && src[i + run] == src[i] && run < 130 {
            run += 1;
        }
        if run >= 3 {
            out.push((run - 3 + 0x80) as u8);
            out.push(src[i]);
            i += run;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < n && j - start < 128 {
            if j + 2 < n && src[j] == src[j + 1] && src[j] == src[j + 2] {
                break;
            }
            j += 1;
        }
        out.push((j - start - 1) as u8);
        out.extend_from_slice(&src[start..j]);
        i = j;
    }
}

/// Undoes `icns_rle` for `want` bytes; also how many bytes of `src` it used.
fn icns_unrle(src: &[u8], want: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(want);
    let mut i = 0;
    while i < src.len() && out.len() < want {
        let b = src[i];
        i += 1;
        if b < 0x80 {
            let k = b as usize + 1;
            let end = (i + k).min(src.len());
            out.extend_from_slice(&src[i..end]);
            i += k;
        } else {
            if let Some(&v) = src.get(i) {
                out.extend(std::iter::repeat_n(v, b as usize - 0x80 + 3));
            }
            i += 1;
        }
    }
    out.truncate(want);
    out.resize(want, 0);
    (out, i.min(src.len()))
}

// ---------------------------------------------------------------------------------------------
// Colour palettes (GIF, 8-bit BMP and PCX)

/// A picture as at most 256 colours and each pixel's index into them; `key`: the index of the
/// see-through pixels (GIF's transparent colour), when there are any.
struct Indexed {
    palette: Vec<[u8; 3]>,
    index: Vec<u8>,
    key: Option<u8>,
}

/// Up to `max` colours for a picture: its own when it has that few, otherwise chosen by median
/// cut; `dither` spreads each pixel's error to its neighbours (Floyd–Steinberg). With `keyed`,
/// pixels less than half opaque take a colour of their own, left out of the others.
fn quantize(pic: &Picture, max: usize, dither: bool, keyed: bool) -> Indexed {
    let n = pic.w as usize * pic.h as usize;
    let clear = |i: usize| keyed && pic.rgba[i * 4 + 3] < 128;
    let any_clear = (0..n).any(clear);
    let max = if any_clear { (max - 1).max(1) } else { max.max(1) };
    let rgb = |i: usize| [pic.rgba[i * 4], pic.rgba[i * 4 + 1], pic.rgba[i * 4 + 2]];
    let key = |palette: &Vec<[u8; 3]>| any_clear.then_some(palette.len() as u8);
    // Few colours: kept as they are.
    let mut exact: std::collections::HashMap<[u8; 3], u8> = std::collections::HashMap::new();
    let mut palette: Vec<[u8; 3]> = vec![];
    let mut few = true;
    for i in 0..n {
        if clear(i) {
            continue;
        }
        let c = rgb(i);
        if !exact.contains_key(&c) {
            if palette.len() == max {
                few = false;
                break;
            }
            exact.insert(c, palette.len() as u8);
            palette.push(c);
        }
    }
    if few {
        let key = key(&palette);
        let index = (0..n).map(|i| if clear(i) { key.unwrap_or(0) } else { exact[&rgb(i)] }).collect();
        if any_clear || palette.is_empty() {
            palette.push([255, 255, 255]);
        }
        return Indexed { palette, index, key };
    }
    // Median cut over a 32 × 32 × 32 histogram.
    let at = |r: usize, g: usize, b: usize| (r << 10) | (g << 5) | b;
    let mut hist = vec![0u64; 32768];
    let mut sums = vec![[0u64; 3]; 32768];
    for i in 0..n {
        if clear(i) {
            continue;
        }
        let c = rgb(i);
        let b = at(c[0] as usize >> 3, c[1] as usize >> 3, c[2] as usize >> 3);
        hist[b] += 1;
        for k in 0..3 {
            sums[b][k] += c[k] as u64;
        }
    }
    #[derive(Clone, Copy)]
    struct Bx {
        lo: [usize; 3],
        hi: [usize; 3],
        count: u64,
    }
    // A box shrunk to the cells it holds.
    let shrink = |b: Bx| -> Bx {
        let mut lo = [31usize; 3];
        let mut hi = [0usize; 3];
        let mut count = 0;
        for r in b.lo[0]..=b.hi[0] {
            for g in b.lo[1]..=b.hi[1] {
                for bl in b.lo[2]..=b.hi[2] {
                    let c = hist[at(r, g, bl)];
                    if c > 0 {
                        count += c;
                        for (k, v) in [r, g, bl].into_iter().enumerate() {
                            lo[k] = lo[k].min(v);
                            hi[k] = hi[k].max(v);
                        }
                    }
                }
            }
        }
        Bx { lo, hi, count }
    };
    let side = |b: &Bx| (0..3).map(|k| b.hi[k] - b.lo[k]).max().unwrap_or(0);
    let mut boxes = vec![shrink(Bx { lo: [0; 3], hi: [31; 3], count: 0 })];
    while boxes.len() < max {
        // The box with the most pixels for its size is cut in two at its median.
        let pick = boxes.iter().enumerate().filter(|(_, b)| side(b) > 0).max_by_key(|(_, b)| b.count * (side(b) as u64 + 1)).map(|(i, _)| i);
        let Some(k) = pick else { break };
        let b = boxes[k];
        let axis = (0..3).max_by_key(|&a| b.hi[a] - b.lo[a]).unwrap_or(0);
        let mut slices = [0u64; 32];
        for r in b.lo[0]..=b.hi[0] {
            for g in b.lo[1]..=b.hi[1] {
                for bl in b.lo[2]..=b.hi[2] {
                    slices[[r, g, bl][axis]] += hist[at(r, g, bl)];
                }
            }
        }
        let mut acc = 0;
        let mut cut = b.lo[axis];
        for (v, s) in slices.iter().enumerate().take(b.hi[axis]).skip(b.lo[axis]) {
            acc += s;
            cut = v;
            if acc * 2 >= b.count {
                break;
            }
        }
        let (mut l, mut r) = (b, b);
        l.hi[axis] = cut;
        r.lo[axis] = cut + 1;
        boxes[k] = shrink(l);
        boxes.push(shrink(r));
    }
    let mut palette: Vec<[u8; 3]> = boxes
        .iter()
        .map(|b| {
            let mut s = [0u64; 3];
            for r in b.lo[0]..=b.hi[0] {
                for g in b.lo[1]..=b.hi[1] {
                    for bl in b.lo[2]..=b.hi[2] {
                        let q = sums[at(r, g, bl)];
                        for k in 0..3 {
                            s[k] += q[k];
                        }
                    }
                }
            }
            let c = b.count.max(1);
            [((s[0] + c / 2) / c) as u8, ((s[1] + c / 2) / c) as u8, ((s[2] + c / 2) / c) as u8]
        })
        .collect();
    // The nearest colour, remembered for each cell of 4 × 4 × 4 values.
    let mut lut = vec![u16::MAX; 1 << 18];
    let mut nearest = |c: [i32; 3]| -> u8 {
        let cell = ((c[0] as usize >> 2) << 12) | ((c[1] as usize >> 2) << 6) | (c[2] as usize >> 2);
        if lut[cell] == u16::MAX {
            let best = palette.iter().enumerate().min_by_key(|(_, p)| (0..3).map(|k| (p[k] as i32 - c[k]).pow(2)).sum::<i32>()).map(|(i, _)| i).unwrap_or(0);
            lut[cell] = best as u16;
        }
        lut[cell] as u8
    };
    let key = key(&palette);
    let (w, h) = (pic.w as usize, pic.h as usize);
    let mut index = vec![0u8; n];
    if !dither {
        for (i, v) in index.iter_mut().enumerate() {
            *v = if clear(i) { key.unwrap_or(0) } else { nearest(rgb(i).map(|v| v as i32)) };
        }
    } else {
        // Errors in sixteenths, carried to the right and to the next row (alternate rows run
        // the other way).
        let mut cur = vec![[0i32; 3]; w + 2];
        let mut next = vec![[0i32; 3]; w + 2];
        for y in 0..h {
            std::mem::swap(&mut cur, &mut next);
            next.iter_mut().for_each(|e| *e = [0; 3]);
            let left = y % 2 == 1;
            for s in 0..w {
                let x = if left { w - 1 - s } else { s };
                let i = y * w + x;
                if clear(i) {
                    index[i] = key.unwrap_or(0);
                    continue;
                }
                let c0 = rgb(i);
                let c = [0, 1, 2].map(|k| (c0[k] as i32 + cur[x + 1][k] / 16).clamp(0, 255));
                let q = nearest(c);
                index[i] = q;
                let p = palette[q as usize];
                let (fwd, back) = if left { (x, x + 2) } else { (x + 2, x) };
                for k in 0..3 {
                    let e = c[k] - p[k] as i32;
                    cur[fwd][k] += e * 7;
                    next[back][k] += e * 3;
                    next[x + 1][k] += e * 5;
                    next[fwd][k] += e;
                }
            }
        }
    }
    if any_clear {
        palette.push([255, 255, 255]);
    }
    Indexed { palette, index, key }
}

// ---------------------------------------------------------------------------------------------
// Reading

/// The extensions of every picture PressCraft opens and places (the file windows' filters); HEIF
/// and AVIF only where the system reads them.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub const READ_EXTS: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "webp", "avif", "heic", "heif", "hif", "jxl", "tga", "icb", "vda", "vst", "pcx", "pict", "pct", "pic", "wbmp", "wbm", "ico", "icns"];
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub const READ_EXTS: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "webp", "jxl", "tga", "icb", "vda", "vst", "pcx", "pict", "pct", "pic", "wbmp", "wbm", "ico", "icns"];

/// What a file holds: by its first bytes, then (formats without a signature) by its extension.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sniffed {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Tiff,
    WebP,
    Ico,
    Icns,
    Jxl,
    Heif,
    Avif,
    Pcx,
    Pict,
    Tga,
    Wbmp,
}

fn sniff(d: &[u8], ext: &str) -> Option<Sniffed> {
    if d.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Sniffed::Png);
    }
    if d.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Sniffed::Jpeg);
    }
    if d.starts_with(b"GIF87a") || d.starts_with(b"GIF89a") {
        return Some(Sniffed::Gif);
    }
    if d.starts_with(b"II*\0") || d.starts_with(b"MM\0*") || d.starts_with(b"II+\0") || d.starts_with(b"MM\0+") {
        return Some(Sniffed::Tiff);
    }
    if d.len() >= 12 && &d[0..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        return Some(Sniffed::WebP);
    }
    if d.starts_with(b"icns") {
        return Some(Sniffed::Icns);
    }
    if d.starts_with(&[0xFF, 0x0A]) || d.starts_with(&[0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A]) {
        return Some(Sniffed::Jxl);
    }
    if d.len() >= 16 && &d[4..8] == b"ftyp" {
        // Its brands, AVIF's or HEIF's: the main one, then those it's compatible with.
        let size = (u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as usize).clamp(16, d.len().min(256));
        let brands: Vec<&[u8]> = std::iter::once(&d[8..12]).chain(d[16..size].chunks_exact(4)).collect();
        if brands.iter().any(|b| *b == b"avif" || *b == b"avis") {
            return Some(Sniffed::Avif);
        }
        if brands.iter().any(|b| matches!(*b, b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1")) {
            return Some(Sniffed::Heif);
        }
    }
    if d.starts_with(b"BM") && d.len() > 26 {
        return Some(Sniffed::Bmp);
    }
    if d.len() >= 6 && d[0..4] == [0, 0, 1, 0] && d[4..6] != [0, 0] {
        return Some(Sniffed::Ico);
    }
    if pict_start(d).is_some() {
        return Some(Sniffed::Pict);
    }
    if d.len() > 128 && d[0] == 0x0A && d[1] <= 5 && d[2] <= 1 && matches!(d[3], 1 | 2 | 4 | 8) {
        return Some(Sniffed::Pcx);
    }
    match ext {
        "tga" | "icb" | "vda" | "vst" => Some(Sniffed::Tga),
        "wbmp" | "wbm" => Some(Sniffed::Wbmp),
        _ if d.len() > 44 && d.ends_with(b"TRUEVISION-XFILE.\0") => Some(Sniffed::Tga),
        _ => None,
    }
}

/// A picture file.
pub fn load(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(err)?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    decode(&bytes, &ext)
}

/// A picture from a file's bytes (`ext`: the file's extension, for the formats with no
/// signature).
pub fn decode(bytes: &[u8], ext: &str) -> Result<Picture, String> {
    let kind = sniff(bytes, ext).ok_or("no es una imagen que PressCraft reconozca")?;
    // A damaged file must never bring the app down: a panic in a decoder is a damaged file.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode_as(bytes, kind))) {
        Ok(r) => r,
        Err(_) => Err(DAMAGED.into()),
    }
}

fn decode_as(d: &[u8], kind: Sniffed) -> Result<Picture, String> {
    use image::ImageFormat as F;
    match kind {
        Sniffed::Png => with_image(d, F::Png),
        Sniffed::Jpeg => with_image(d, F::Jpeg),
        Sniffed::Gif => with_image(d, F::Gif),
        Sniffed::Bmp => with_image(d, F::Bmp),
        Sniffed::Tiff => with_image(d, F::Tiff).or_else(|e| tiff_grey_alpha(d).ok_or(e)),
        Sniffed::WebP => with_image(d, F::WebP),
        Sniffed::Ico => with_image(d, F::Ico).or_else(|e| ico_png(d).ok_or(e)),
        Sniffed::Tga => with_image(d, F::Tga),
        Sniffed::Icns => decode_icns(d),
        Sniffed::Jxl => decode_jxl(d),
        Sniffed::Pcx => decode_pcx(d),
        Sniffed::Pict => decode_pict(d),
        Sniffed::Wbmp => decode_wbmp(d),
        Sniffed::Heif | Sniffed::Avif => {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                apple::decode(d)
            }
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            {
                Err(if kind == Sniffed::Heif { "las imágenes HEIF solo se abren en macOS, iPadOS e iOS" } else { "las imágenes AVIF solo se abren en macOS, iPadOS e iOS" }.into())
            }
        }
    }
}

/// Formats the image crate reads, turned as their orientation says (a phone's photo).
fn with_image(d: &[u8], format: image::ImageFormat) -> Result<Picture, String> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::with_format(std::io::Cursor::new(d), format).into_decoder().map_err(err)?;
    let (w, h) = dec.dimensions();
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err(format!("imagen demasiado grande ({w} × {h})"));
    }
    let orientation = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(err)?;
    img.apply_orientation(orientation);
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(Picture { w, h, rgba: rgba.into_raw() })
}

/// A TIFF of grey with alpha (macOS writes them so), which the image crate doesn't read.
fn tiff_grey_alpha(d: &[u8]) -> Option<Picture> {
    use tiff::decoder::{Decoder, DecodingResult};
    use tiff::tags::Tag;
    let mut dec = Decoder::new(std::io::Cursor::new(d)).ok()?;
    let (w, h) = dec.dimensions().ok()?;
    if !matches!(dec.colortype().ok()?, tiff::ColorType::Multiband { num_samples: 2, .. }) || w as u64 * h as u64 > MAX_PIXELS {
        return None;
    }
    let white_is_zero = dec.find_tag_unsigned::<u16>(Tag::PhotometricInterpretation).ok()?? == 0;
    let premultiplied = dec.find_tag_unsigned_vec::<u16>(Tag::ExtraSamples).ok().flatten().is_some_and(|v| v.first() == Some(&1));
    let samples: Vec<u8> = match dec.read_image().ok()? {
        DecodingResult::U8(v) => v,
        DecodingResult::U16(v) => v.iter().map(|s| (s >> 8) as u8).collect(),
        _ => return None,
    };
    let n = w as usize * h as usize;
    if samples.len() < n * 2 {
        return None;
    }
    let rgba = samples
        .chunks_exact(2)
        .take(n)
        .flat_map(|p| {
            let (mut g, a) = (if white_is_zero { 255 - p[0] } else { p[0] }, p[1]);
            if premultiplied && a > 0 && a < 255 {
                g = ((g as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
            }
            [g, g, g, a]
        })
        .collect();
    Some(Picture { w, h, rgba })
}

/// An icon whose sizes are PNGs the image crate refuses (some programs write them without
/// alpha): the biggest of them.
fn ico_png(d: &[u8]) -> Option<Picture> {
    let n = u16::from_le_bytes([*d.get(4)?, *d.get(5)?]) as usize;
    (0..n)
        .filter_map(|i| {
            let e = d.get(6 + i * 16..22 + i * 16)?;
            let (size, at) = (u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize, u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize);
            d.get(at..at.checked_add(size)?).filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n"))
        })
        .filter_map(|b| with_image(b, image::ImageFormat::Png).ok())
        .max_by_key(|p| p.w as u64 * p.h as u64)
}

fn decode_jxl(d: &[u8]) -> Result<Picture, String> {
    let mut img = jxl_oxide::JxlImage::builder().read(std::io::Cursor::new(d)).map_err(err)?;
    if img.width() as u64 * img.height() as u64 > MAX_PIXELS {
        return Err(format!("imagen demasiado grande ({} × {})", img.width(), img.height()));
    }
    img.request_color_encoding(jxl_oxide::EnumColourEncoding::srgb(jxl_oxide::RenderingIntent::Relative));
    let render = img.render_frame(0).map_err(err)?;
    let mut stream = render.stream();
    let (w, h, c) = (stream.width(), stream.height(), stream.channels() as usize);
    let mut buf = vec![0u8; w as usize * h as usize * c];
    stream.write_to_buffer(&mut buf);
    let rgba = match c {
        1 => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        2 => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        3 => buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => buf.chunks_exact(c).flat_map(|p| [p[0], p[1], p[2], p[3]]).collect(),
    };
    Ok(Picture { w, h, rgba })
}

/// Reads a file's bytes in order, failing (never panicking) at its end.
struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.d.len()).ok_or(DAMAGED)?;
        let s = &self.d[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn be16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn be32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// A QuickDraw rectangle: top, left, bottom, right.
    fn rect(&mut self) -> Result<[i32; 4], String> {
        let mut r = [0i32; 4];
        for v in &mut r {
            *v = self.be16()? as i16 as i32;
        }
        Ok(r)
    }
}

fn le16_at(d: &[u8], i: usize) -> usize {
    u16::from_le_bytes([d[i], d[i + 1]]) as usize
}

fn decode_pcx(d: &[u8]) -> Result<Picture, String> {
    if d.len() < 129 {
        return Err(DAMAGED.into());
    }
    let (version, rle, bpp) = (d[1], d[2] == 1, d[3] as usize);
    let w = (le16_at(d, 8) + 0x10000 - le16_at(d, 4) + 1) & 0xFFFF;
    let h = (le16_at(d, 10) + 0x10000 - le16_at(d, 6) + 1) & 0xFFFF;
    let planes = d[65] as usize;
    let bpl = le16_at(d, 66);
    if w == 0 || h == 0 || planes == 0 || planes > 4 || bpl * 8 < w * bpp {
        return Err(DAMAGED.into());
    }
    let mut out = Picture::blank(w as u32, h as u32, [0, 0, 0, 255])?;
    // A 256-colour palette at the end (version 5, 8 bits, one plane).
    let vga = (bpp == 8 && planes == 1 && version >= 5 && d.len() >= 128 + 769 && d[d.len() - 769] == 0x0C).then(|| &d[d.len() - 768..]);
    let body_end = if vga.is_some() { d.len() - 769 } else { d.len() };
    let line = bpl * planes;
    let mut data = Vec::with_capacity(line * h);
    let mut i = 128;
    while data.len() < line * h && i < body_end {
        let b = d[i];
        i += 1;
        if rle && b >= 0xC0 {
            let v = d.get(i).copied().unwrap_or(0);
            i += 1;
            data.extend(std::iter::repeat_n(v, (b & 0x3F) as usize));
        } else {
            data.push(b);
        }
    }
    data.resize(line * h, 0);
    let ega: Vec<[u8; 3]> = d[16..64].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    for y in 0..h {
        let row = &data[y * line..(y + 1) * line];
        for x in 0..w {
            let px = match (planes, bpp) {
                (1, 8) => {
                    let v = row[x] as usize;
                    match vga {
                        Some(p) => [p[v * 3], p[v * 3 + 1], p[v * 3 + 2], 255],
                        None => [v as u8, v as u8, v as u8, 255],
                    }
                }
                (3, 8) => [row[x], row[bpl + x], row[2 * bpl + x], 255],
                (4, 8) => [row[x], row[bpl + x], row[2 * bpl + x], row[3 * bpl + x]],
                (1, 1) => {
                    if row[x / 8] & (0x80 >> (x % 8)) != 0 {
                        [255, 255, 255, 255]
                    } else {
                        [0, 0, 0, 255]
                    }
                }
                (1, 2) | (1, 4) => {
                    let per = 8 / bpp;
                    let shift = 8 - bpp * (x % per + 1);
                    let c = ega[(row[x / per] >> shift) as usize & ((1 << bpp) - 1)];
                    [c[0], c[1], c[2], 255]
                }
                (p, 1) => {
                    let mut v = 0;
                    for k in 0..p {
                        if row[k * bpl + x / 8] & (0x80 >> (x % 8)) != 0 {
                            v |= 1 << k;
                        }
                    }
                    let c = ega[v];
                    [c[0], c[1], c[2], 255]
                }
                _ => return Err("esta clase de PCX no se puede leer".into()),
            };
            let o = (y * w + x) * 4;
            out.rgba[o..o + 4].copy_from_slice(&px);
        }
    }
    Ok(out)
}

/// Where a PICT's picture starts (after the 512 bytes a file on disk begins with, or at once),
/// and its version (1 or 2).
fn pict_start(d: &[u8]) -> Option<(usize, u8)> {
    for s in [512usize, 0] {
        let Some(v) = d.get(s + 10..s + 14) else { continue };
        if v == [0x00, 0x11, 0x02, 0xFF] {
            return Some((s, 2));
        }
        if v[..2] == [0x11, 0x01] {
            return Some((s, 1));
        }
    }
    None
}

/// A PICT's bitmaps (its drawing operations aren't pictures): every bitmap, pixel map and
/// compressed photo it holds, placed where it goes in the picture's frame.
fn decode_pict(d: &[u8]) -> Result<Picture, String> {
    let (start, version) = pict_start(d).ok_or("no es una imagen PICT")?;
    let v2 = version == 2;
    let mut r = Rd { d, p: start + 2 };
    let frame = r.rect()?;
    let mut tiles: Vec<([i32; 4], Picture)> = vec![];
    loop {
        if v2 && r.p % 2 == 1 {
            r.p += 1;
        }
        let Ok(op) = (if v2 { r.be16() } else { r.u8().map(|v| v as u16) }) else { break };
        match op {
            0x00FF => break,
            0x0011 => r.skip(if v2 { 2 } else { 1 })?,
            0x0090 | 0x0091 | 0x0098 | 0x0099 | 0x009A | 0x009B => tiles.push(pict_bits(&mut r, op)?),
            0x8200 if v2 => {
                let len = r.be32()? as usize;
                let data = r.take(len)?;
                if let Some(p) = pict_quicktime(data) {
                    tiles.push((frame, p));
                }
            }
            _ => {
                if !pict_skip(&mut r, op, v2)? {
                    break;
                }
            }
        }
    }
    if tiles.is_empty() {
        return Err("esta imagen PICT no tiene ningún mapa de bits".into());
    }
    // One picture filling the frame (the usual case): that picture.
    if tiles.len() == 1 && tiles[0].0 == frame {
        return Ok(tiles.remove(0).1);
    }
    // Several (strips, or pictures over others): placed in the frame at the first one's scale.
    let (fw, fh) = ((frame[3] - frame[1]).max(1), (frame[2] - frame[0]).max(1));
    let first = &tiles[0];
    let sx = first.1.w as f64 / (first.0[3] - first.0[1]).max(1) as f64;
    let sy = first.1.h as f64 / (first.0[2] - first.0[0]).max(1) as f64;
    let mut out = Picture::blank((fw as f64 * sx).round().max(1.0) as u32, (fh as f64 * sy).round().max(1.0) as u32, [255, 255, 255, 255])?;
    for (dst, p) in &tiles {
        let ox = ((dst[1] - frame[1]) as f64 * sx).round() as i64;
        let oy = ((dst[0] - frame[0]) as f64 * sy).round() as i64;
        for y in 0..p.h as i64 {
            let ty = oy + y;
            if ty < 0 || ty >= out.h as i64 {
                continue;
            }
            for x in 0..p.w as i64 {
                let tx = ox + x;
                if tx < 0 || tx >= out.w as i64 {
                    continue;
                }
                let s = ((y * p.w as i64 + x) * 4) as usize;
                let t = ((ty * out.w as i64 + tx) * 4) as usize;
                out.rgba[t..t + 4].copy_from_slice(&p.rgba[s..s + 4]);
            }
        }
    }
    Ok(out)
}

/// A PICT's bitmap or pixel map (BitsRect, PackBitsRect, DirectBitsRect and their region
/// forms): where it goes (its destination) and its pixels.
fn pict_bits(r: &mut Rd, op: u16) -> Result<([i32; 4], Picture), String> {
    let direct = op == 0x009A || op == 0x009B;
    if direct {
        r.skip(4)?;
    }
    let rb = r.be16()?;
    let pixmap = rb & 0x8000 != 0;
    let row_bytes = (rb & 0x3FFF) as usize;
    let bounds = r.rect()?;
    let (mut pack_type, mut pixel_size, mut cmp_count) = (0u16, 1u16, 1u16);
    // A bitmap's 0 is white and 1 black.
    let mut palette: Vec<[u8; 3]> = vec![[255, 255, 255], [0, 0, 0]];
    if pixmap {
        r.skip(2)?;
        pack_type = r.be16()?;
        r.skip(4 + 8 + 2)?;
        pixel_size = r.be16()?;
        cmp_count = r.be16()?;
        r.skip(2 + 12)?;
        if !direct {
            r.skip(4)?;
            let flags = r.be16()?;
            let n = r.be16()? as usize + 1;
            palette = vec![[0, 0, 0]; 256.max(n)];
            for k in 0..n {
                let v = r.be16()? as usize;
                let c = [r.be16()?, r.be16()?, r.be16()?];
                let i = if flags & 0x8000 != 0 { k } else { v };
                if let Some(e) = palette.get_mut(i) {
                    *e = [(c[0] >> 8) as u8, (c[1] >> 8) as u8, (c[2] >> 8) as u8];
                }
            }
        }
    }
    let _src = r.rect()?;
    let dst = r.rect()?;
    r.skip(2)?;
    if op == 0x0091 || op == 0x0099 || op == 0x009B {
        let len = r.be16()? as usize;
        r.skip(len.saturating_sub(2))?;
    }
    let w = (bounds[3] - bounds[1]).max(0) as usize;
    let h = (bounds[2] - bounds[0]).max(0) as usize;
    if w == 0 || h == 0 || row_bytes == 0 {
        return Err(DAMAGED.into());
    }
    let mut out = Picture::blank(w as u32, h as u32, [0, 0, 0, 255])?;
    let planes = cmp_count.clamp(3, 4) as usize;
    let packed = op != 0x0090 && op != 0x0091 && row_bytes >= 8 && !(direct && (pack_type == 1 || pack_type == 2));
    for y in 0..h {
        let row: Vec<u8> = if direct && pack_type == 2 && row_bytes >= 8 {
            // 32-bit pixels with the pad byte left out, not packed.
            r.take(w * 3)?.chunks_exact(3).flat_map(|c| [255, c[0], c[1], c[2]]).collect()
        } else if !packed {
            r.take(row_bytes)?.to_vec()
        } else {
            let n = if row_bytes > 250 { r.be16()? as usize } else { r.u8()? as usize };
            let data = r.take(n)?;
            if direct && pixel_size == 16 {
                unpackbits16(data, row_bytes)
            } else if direct && pixel_size == 32 && (pack_type == 0 || pack_type == 4) {
                // Each component packed apart: back to pixels (alpha or pad, red, green, blue).
                let pl = unpackbits(data, w * planes);
                (0..w).flat_map(|x| if planes == 4 { [pl[x], pl[w + x], pl[2 * w + x], pl[3 * w + x]] } else { [255, pl[x], pl[w + x], pl[2 * w + x]] }).collect()
            } else {
                unpackbits(data, row_bytes)
            }
        };
        for x in 0..w {
            let px = if direct && pixel_size == 16 {
                let v = u16::from_be_bytes([row.get(x * 2).copied().unwrap_or(0), row.get(x * 2 + 1).copied().unwrap_or(0)]);
                let five = |s: u16| (((v >> s) & 31) as u32 * 255 / 31) as u8;
                [five(10), five(5), five(0), 255]
            } else if direct {
                let p = row.get(x * 4..x * 4 + 4).ok_or(DAMAGED)?;
                [p[1], p[2], p[3], if cmp_count == 4 { p[0] } else { 255 }]
            } else {
                let bits = pixel_size.clamp(1, 8) as usize;
                let per = 8 / bits;
                let byte = row.get(x / per).copied().unwrap_or(0);
                let shift = 8 - bits * (x % per + 1);
                let c = palette.get((byte >> shift) as usize & ((1 << bits) - 1)).copied().unwrap_or([0, 0, 0]);
                [c[0], c[1], c[2], 255]
            };
            let o = (y * w + x) * 4;
            out.rgba[o..o + 4].copy_from_slice(&px);
        }
    }
    Ok((dst, out))
}

/// A photo inside a PICT (QuickTime compression): JPEG, PNG, TIFF, GIF or uncompressed pixels.
fn pict_quicktime(data: &[u8]) -> Option<Picture> {
    let be = |i: usize| data.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let be16 = |i: usize| data.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
    let desc = 68usize.checked_add(be(38)?)?.checked_add(be(64)?)?;
    let id_size = be(desc)?;
    let ctype = data.get(desc + 4..desc + 8)?;
    let size = be(desc + 44)?;
    let start = desc.checked_add(id_size)?;
    let body = data.get(start..start.checked_add(size)?.min(data.len()))?;
    let format = match ctype {
        b"jpeg" => image::ImageFormat::Jpeg,
        b"png " => image::ImageFormat::Png,
        b"tiff" => image::ImageFormat::Tiff,
        b"gif " => image::ImageFormat::Gif,
        // Uncompressed: 24 bits a pixel (red, green, blue) or 32 (alpha first), rows maybe padded.
        b"raw " => {
            let (w, h) = (be16(desc + 32)?, be16(desc + 34)?);
            let n = match be16(desc + 82)? {
                24 => 3,
                32 => 4,
                _ => return None,
            };
            let row = body.len() / h.max(1);
            if w == 0 || h == 0 || row < w * n {
                return None;
            }
            let mut rgba: Vec<u8> = body.chunks(row).take(h).flat_map(|r| r[..w * n].chunks_exact(n).flat_map(|p| if n == 3 { [p[0], p[1], p[2], 255] } else { [p[1], p[2], p[3], p[0]] })).collect();
            // A first byte always 0 is padding, not transparency.
            if n == 4 && rgba.chunks_exact(4).all(|p| p[3] == 0) {
                rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            }
            return Some(Picture { w: w as u32, h: h as u32, rgba });
        }
        _ => return None,
    };
    with_image(body, format).ok()
}

/// Steps over a PICT operation that draws no picture; false when it isn't known (reading stops
/// there, with what it has).
fn pict_skip(r: &mut Rd, op: u16, v2: bool) -> Result<bool, String> {
    let n: usize = match op {
        0x0000 | 0x001C | 0x001E | 0x0017..=0x0019 | 0x0038..=0x003F | 0x0048..=0x004F | 0x0058..=0x005F | 0x0078..=0x007F | 0x0088..=0x008F | 0x00B0..=0x00CF => 0,
        0x0001 | 0x0070..=0x0077 | 0x0080..=0x0087 => {
            // A region or polygon: its size comes first and counts itself.
            (r.be16()? as usize).saturating_sub(2)
        }
        0x0002 | 0x0009 | 0x000A | 0x0010 | 0x0020 | 0x002E | 0x0030..=0x0037 | 0x0040..=0x0047 | 0x0050..=0x0057 => 8,
        0x0003 | 0x0005 | 0x0008 | 0x000D | 0x0015 | 0x0016 | 0x0023 | 0x00A0 => 2,
        0x0004 => 1,
        0x0006 | 0x0007 | 0x000B | 0x000C | 0x000E | 0x000F | 0x0021 | 0x0068..=0x006F => 4,
        0x001A | 0x001B | 0x001D | 0x001F | 0x0022 => 6,
        0x0060..=0x0067 => 12,
        0x0012..=0x0014 => {
            pict_pixpat(r)?;
            0
        }
        0x0028 => {
            r.skip(4)?;
            r.u8()? as usize
        }
        0x0029 | 0x002A => {
            r.skip(1)?;
            r.u8()? as usize
        }
        0x002B => {
            r.skip(2)?;
            r.u8()? as usize
        }
        0x002C | 0x002D | 0x002F | 0x0024..=0x0027 | 0x0092..=0x0097 | 0x009C..=0x009F | 0x00A2..=0x00AF => r.be16()? as usize,
        0x00A1 => {
            r.skip(2)?;
            r.be16()? as usize
        }
        0x8000..=0x80FF if v2 => 0,
        0x00D0..=0x00FE | 0x8100..=0xFFFF if v2 => r.be32()? as usize,
        0x0100..=0x7FFF if v2 => (op as usize >> 8) * 2,
        _ => return Ok(false),
    };
    r.skip(n)?;
    Ok(true)
}

/// Steps over a pixel pattern (BkPixPat, PnPixPat, FillPixPat).
fn pict_pixpat(r: &mut Rd) -> Result<(), String> {
    let kind = r.be16()?;
    r.skip(8)?;
    if kind == 2 {
        return r.skip(6);
    }
    if kind != 1 {
        return Ok(());
    }
    let rb = r.be16()? as usize & 0x3FFF;
    let b = r.rect()?;
    r.skip(36)?;
    r.skip(4 + 2)?;
    let n = r.be16()? as usize + 1;
    r.skip(n * 8)?;
    for _ in 0..(b[2] - b[0]).max(0) {
        if rb < 8 {
            r.skip(rb)?;
        } else {
            let n = if rb > 250 { r.be16()? as usize } else { r.u8()? as usize };
            r.skip(n)?;
        }
    }
    Ok(())
}

fn decode_wbmp(d: &[u8]) -> Result<Picture, String> {
    let mut r = Rd { d, p: 0 };
    let number = |r: &mut Rd| -> Result<u32, String> {
        let mut v: u32 = 0;
        for _ in 0..5 {
            let b = r.u8()?;
            v = (v << 7) | (b & 0x7F) as u32;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(DAMAGED.into())
    };
    if number(&mut r)? != 0 {
        return Err("esta clase de WBMP no se puede leer".into());
    }
    if r.u8()? & 0x80 != 0 {
        // Extension headers (bit fields): skipped.
        while r.u8()? & 0x80 != 0 {}
    }
    let (w, h) = (number(&mut r)?, number(&mut r)?);
    let mut out = Picture::blank(w, h, [0, 0, 0, 255])?;
    let stride = (w as usize).div_ceil(8);
    for y in 0..h as usize {
        let row = r.take(stride)?;
        for x in 0..w as usize {
            if row[x / 8] & (0x80 >> (x % 8)) != 0 {
                let o = (y * w as usize + x) * 4;
                out.rgba[o..o + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
    }
    Ok(out)
}

/// An ICNS: its biggest picture (PNG entries, the classic run-length colours with their masks,
/// and the ARGB ones).
fn decode_icns(d: &[u8]) -> Result<Picture, String> {
    let total = d.get(4..8).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or(DAMAGED)?.min(d.len());
    let mut entries: Vec<([u8; 4], &[u8])> = vec![];
    let mut p = 8;
    while p + 8 <= total {
        let t = [d[p], d[p + 1], d[p + 2], d[p + 3]];
        let len = u32::from_be_bytes([d[p + 4], d[p + 5], d[p + 6], d[p + 7]]) as usize;
        if len < 8 || p + len > total {
            break;
        }
        entries.push((t, &d[p + 8..p + len]));
        p += len;
    }
    let mut best: Option<Picture> = None;
    let mut offer = |p: Picture| {
        if best.as_ref().is_none_or(|b| p.w * p.h > b.w * b.h) {
            best = Some(p);
        }
    };
    let planes = |src: &[u8], count: usize, n: usize| -> Vec<Vec<u8>> {
        let mut at = 0;
        (0..count)
            .map(|_| {
                let (pl, used) = icns_unrle(&src[at.min(src.len())..], n);
                at += used;
                pl
            })
            .collect()
    };
    for (t, data) in &entries {
        if data.starts_with(b"\x89PNG") {
            if let Ok(p) = with_image(data, image::ImageFormat::Png) {
                offer(p);
            }
            continue;
        }
        // The classic colours (16, 32, 48 and 128 pixels), with their masks.
        let classic = match t {
            b"is32" => Some((16, *b"s8mk")),
            b"il32" => Some((32, *b"l8mk")),
            b"ih32" => Some((48, *b"h8mk")),
            b"it32" => Some((128, *b"t8mk")),
            _ => None,
        };
        if let Some((s, mask)) = classic {
            let n = s * s;
            let mut src: &[u8] = data;
            if t == b"it32" && src.starts_with(&[0, 0, 0, 0]) {
                src = &src[4..];
            }
            // Uncompressed when it's exactly the size of the pixels.
            let rgb = if src.len() == n * 4 { (0..3).map(|k| src.chunks_exact(4).map(|c| c[k + 1]).collect()).collect() } else { planes(src, 3, n) };
            let alpha = entries.iter().find(|(m, _)| *m == mask).map(|(_, a)| *a).filter(|a| a.len() >= n);
            let rgba = (0..n).flat_map(|i| [rgb[0][i], rgb[1][i], rgb[2][i], alpha.map(|a| a[i]).unwrap_or(255)]).collect();
            offer(Picture { w: s as u32, h: s as u32, rgba });
            continue;
        }
        // ARGB (16, 18 and 32 pixels): the four channels run-length coded after "ARGB".
        if let Some(src) = data.strip_prefix(b"ARGB") {
            let s = match t {
                b"ic04" => 16,
                b"icsb" => 18,
                b"ic05" => 32,
                _ => continue,
            };
            let n = s * s;
            let argb = planes(src, 4, n);
            let rgba = (0..n).flat_map(|i| [argb[1][i], argb[2][i], argb[3][i], argb[0][i]]).collect();
            offer(Picture { w: s as u32, h: s as u32, rgba });
        }
    }
    best.ok_or_else(|| "este icono no tiene ninguna imagen que se pueda leer".to_string())
}

// ---------------------------------------------------------------------------------------------
// macOS and iOS: the system's ImageIO (writing HEIF; reading HEIF and AVIF)

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple {
    use super::Picture;
    use std::ffi::c_void;

    type Ref = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    // A dictionary's key and value callbacks, laid out as fontreq.rs declares them (the same
    // functions declared twice must agree).
    #[repr(C)]
    struct KeyCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
        hash: *const c_void,
    }
    #[repr(C)]
    struct ValueCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFTypeDictionaryKeyCallBacks: KeyCallBacks;
        static kCFTypeDictionaryValueCallBacks: ValueCallBacks;
        static kCFBooleanTrue: Ref;
        fn CFDataCreate(alloc: Ref, bytes: *const u8, len: isize) -> Ref;
        fn CFDataCreateMutable(alloc: Ref, capacity: isize) -> Ref;
        fn CFDataGetLength(d: Ref) -> isize;
        fn CFDataGetBytePtr(d: Ref) -> *const u8;
        fn CFStringCreateWithBytes(alloc: Ref, bytes: *const u8, len: isize, encoding: u32, external: u8) -> Ref;
        fn CFNumberCreate(alloc: Ref, kind: isize, value: *const c_void) -> Ref;
        fn CFDictionaryCreate(alloc: Ref, keys: *const Ref, values: *const Ref, n: isize, kcb: *const KeyCallBacks, vcb: *const ValueCallBacks) -> Ref;
        fn CFArrayGetCount(a: Ref) -> isize;
        fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
        fn CFEqual(a: Ref, b: Ref) -> u8;
        fn CFRelease(r: Ref);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: Ref;
        fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
        fn CGDataProviderCreateWithCFData(data: Ref) -> Ref;
        fn CGImageCreate(w: usize, h: usize, bpc: usize, bpp: usize, row: usize, space: Ref, info: u32, provider: Ref, decode: *const f64, interpolate: bool, intent: i32) -> Ref;
        fn CGImageGetWidth(img: Ref) -> usize;
        fn CGImageGetHeight(img: Ref) -> usize;
        fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bpc: usize, row: usize, space: Ref, info: u32) -> Ref;
        fn CGContextDrawImage(c: Ref, rect: CGRect, img: Ref);
    }

    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        static kCGImageDestinationLossyCompressionQuality: Ref;
        static kCGImagePropertyDPIWidth: Ref;
        static kCGImagePropertyDPIHeight: Ref;
        static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
        static kCGImageSourceCreateThumbnailWithTransform: Ref;
        static kCGImageSourceThumbnailMaxPixelSize: Ref;
        fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
        fn CGImageSourceGetCount(src: Ref) -> usize;
        fn CGImageSourceCreateImageAtIndex(src: Ref, i: usize, options: Ref) -> Ref;
        fn CGImageSourceCreateThumbnailAtIndex(src: Ref, i: usize, options: Ref) -> Ref;
        fn CGImageDestinationCreateWithData(data: Ref, kind: Ref, count: usize, options: Ref) -> Ref;
        fn CGImageDestinationAddImage(dest: Ref, img: Ref, props: Ref);
        fn CGImageDestinationFinalize(dest: Ref) -> bool;
        fn CGImageDestinationCopyTypeIdentifiers() -> Ref;
    }

    /// A Core Foundation object, released when dropped.
    struct Cf(Ref);
    impl Drop for Cf {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    fn string(s: &str) -> Cf {
        // kCFStringEncodingUTF8.
        unsafe { Cf(CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, 0x0800_0100, 0)) }
    }

    fn number(v: f64) -> Cf {
        // kCFNumberDoubleType.
        unsafe { Cf(CFNumberCreate(std::ptr::null(), 13, &v as *const f64 as *const c_void)) }
    }

    fn dict(keys: &[Ref], values: &[Ref]) -> Cf {
        unsafe { Cf(CFDictionaryCreate(std::ptr::null(), keys.as_ptr(), values.as_ptr(), keys.len() as isize, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks)) }
    }

    /// Whether ImageIO writes this kind of file (a uniform type identifier).
    pub fn can_write(uti: &str) -> bool {
        unsafe {
            let types = Cf(CGImageDestinationCopyTypeIdentifiers());
            if types.0.is_null() {
                return false;
            }
            let want = string(uti);
            (0..CFArrayGetCount(types.0)).any(|i| CFEqual(CFArrayGetValueAtIndex(types.0, i), want.0) != 0)
        }
    }

    /// A picture written by ImageIO as `uti`, with its quality (0 to 1) and resolution.
    pub fn encode(uti: &str, pic: &Picture, quality: f64, dpi: f64) -> Result<Vec<u8>, String> {
        let (w, h) = (pic.w as usize, pic.h as usize);
        unsafe {
            let data = Cf(CFDataCreate(std::ptr::null(), pic.rgba.as_ptr(), pic.rgba.len() as isize));
            let provider = Cf(CGDataProviderCreateWithCFData(data.0));
            let space = Cf(CGColorSpaceCreateWithName(kCGColorSpaceSRGB));
            // Alpha last and not premultiplied, or none (the fourth byte skipped).
            let info = if pic.opaque() { 5 } else { 3 };
            let img = Cf(CGImageCreate(w, h, 8, 32, w * 4, space.0, info, provider.0, std::ptr::null(), false, 0));
            if img.0.is_null() {
                return Err("no se pudo preparar la imagen".into());
            }
            let out = Cf(CFDataCreateMutable(std::ptr::null(), 0));
            let kind = string(uti);
            let dest = Cf(CGImageDestinationCreateWithData(out.0, kind.0, 1, std::ptr::null()));
            if dest.0.is_null() {
                return Err("este sistema no puede escribir este formato".into());
            }
            let (q, r) = (number(quality.clamp(0.0, 1.0)), number(dpi));
            let props = dict(&[kCGImageDestinationLossyCompressionQuality, kCGImagePropertyDPIWidth, kCGImagePropertyDPIHeight], &[q.0, r.0, r.0]);
            CGImageDestinationAddImage(dest.0, img.0, props.0);
            if !CGImageDestinationFinalize(dest.0) {
                return Err("no se pudo escribir la imagen".into());
            }
            let n = CFDataGetLength(out.0) as usize;
            Ok(std::slice::from_raw_parts(CFDataGetBytePtr(out.0), n).to_vec())
        }
    }

    /// A picture read by ImageIO, turned as its orientation says, in sRGB.
    pub fn decode(bytes: &[u8]) -> Result<Picture, String> {
        unsafe {
            let data = Cf(CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize));
            let src = Cf(CGImageSourceCreateWithData(data.0, std::ptr::null()));
            if src.0.is_null() || CGImageSourceGetCount(src.0) == 0 {
                return Err("este sistema no puede leer esta imagen".into());
            }
            let first = Cf(CGImageSourceCreateImageAtIndex(src.0, 0, std::ptr::null()));
            if first.0.is_null() {
                return Err("este sistema no puede leer esta imagen".into());
            }
            // A "thumbnail" as big as the picture is the picture with its orientation applied.
            let side = number(CGImageGetWidth(first.0).max(CGImageGetHeight(first.0)) as f64);
            let opts = dict(&[kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize], &[kCFBooleanTrue, kCFBooleanTrue, side.0]);
            let turned = CGImageSourceCreateThumbnailAtIndex(src.0, 0, opts.0);
            let img = if turned.is_null() { first } else { Cf(turned) };
            let (w, h) = (CGImageGetWidth(img.0), CGImageGetHeight(img.0));
            let mut buf = Picture::blank(w as u32, h as u32, [0, 0, 0, 0])?.rgba;
            let space = Cf(CGColorSpaceCreateWithName(kCGColorSpaceSRGB));
            // Premultiplied alpha last, bytes in RGBA order (kCGBitmapByteOrder32Big).
            let ctx = Cf(CGBitmapContextCreate(buf.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, space.0, 1 | (4 << 12)));
            if ctx.0.is_null() {
                return Err("no se pudo preparar la imagen".into());
            }
            CGContextDrawImage(ctx.0, CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: w as f64, height: h as f64 } }, img.0);
            drop(ctx);
            for p in buf.chunks_exact_mut(4) {
                let a = p[3] as u32;
                if a > 0 && a < 255 {
                    for v in &mut p[..3] {
                        *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
            Ok(Picture { w: w as u32, h: h as u32, rgba: buf })
        }
    }
}

// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A test picture: gradients, a flat band and a see-through corner with a half-transparent
    /// edge.
    fn sample(w: u32, h: u32, alpha: bool) -> Picture {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let a = if alpha && x < w / 3 && y < h / 3 {
                    0
                } else if alpha && x == w / 3 {
                    128
                } else {
                    255
                };
                let c = if y > h * 2 / 3 { [200, 30, 40] } else { [(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, ((x + y) * 7 % 256) as u8] };
                rgba.extend_from_slice(&[c[0], c[1], c[2], a]);
            }
        }
        Picture { w, h, rgba }
    }

    /// A picture of five colours (exact in a palette).
    fn flat(w: u32, h: u32) -> Picture {
        let cols = [[255, 255, 255], [0, 0, 0], [220, 40, 30], [30, 90, 200], [250, 200, 0]];
        let mut rgba = vec![];
        for y in 0..h {
            for x in 0..w {
                let c = cols[((x / 5 + y / 3) % 5) as usize];
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        Picture { w, h, rgba }
    }

    /// The same pixels (a fully transparent pixel's colour doesn't count).
    fn same(a: &Picture, b: &Picture) -> bool {
        a.w == b.w && a.h == b.h && a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).all(|(p, q)| p[3] == q[3] && (p[3] == 0 || p[..3] == q[..3]))
    }

    /// The mean difference per channel.
    fn diff(a: &Picture, b: &Picture) -> f64 {
        assert_eq!((a.w, a.h), (b.w, b.h));
        let s: u64 = a.rgba.iter().zip(&b.rgba).map(|(p, q)| (*p as i32 - *q as i32).unsigned_abs() as u64).sum();
        s as f64 / a.rgba.len() as f64
    }

    fn round(kind: ExportKind, pic: &Picture, o: &ImgOptions) -> Picture {
        let bytes = encode(kind, pic, 144.0, o, 90).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        decode(&bytes, kind.ext()).unwrap_or_else(|e| panic!("{kind:?}: {e}"))
    }

    #[test]
    fn lossless_round_trips() {
        let o = ImgOptions::default();
        let pic = sample(61, 37, true);
        let opaque = sample(61, 37, false);
        assert!(same(&round(ExportKind::Png, &pic, &o), &pic));
        assert!(same(&round(ExportKind::Png, &opaque, &o), &opaque));
        for c in [TiffCompression::None, TiffCompression::Lzw, TiffCompression::Deflate, TiffCompression::PackBits] {
            let o = ImgOptions { tiff: c, ..ImgOptions::default() };
            assert!(same(&round(ExportKind::Tiff, &pic, &o), &pic), "TIFF {c:?}");
            assert!(same(&round(ExportKind::Tiff, &opaque, &o), &opaque), "TIFF {c:?}");
        }
        for rle in [false, true] {
            let o = ImgOptions { tga_rle: rle, ..ImgOptions::default() };
            assert!(same(&round(ExportKind::Tga, &pic, &o), &pic), "TGA rle {rle}");
            assert!(same(&round(ExportKind::Tga, &opaque, &o), &opaque), "TGA rle {rle}");
        }
        let o32 = ImgOptions { bmp: BmpDepth::Rgba32, ..ImgOptions::default() };
        assert!(same(&round(ExportKind::Bmp, &pic, &o32), &pic), "BMP 32");
        assert!(same(&round(ExportKind::Bmp, &opaque, &o), &opaque), "BMP 24");
        let ow = ImgOptions { webp_lossless: true, ..ImgOptions::default() };
        assert!(same(&round(ExportKind::WebP, &pic, &ow), &pic), "WebP sin pérdida");
        assert!(same(&round(ExportKind::WebP, &opaque, &ow), &opaque), "WebP sin pérdida, opaca");
        assert!(same(&round(ExportKind::Jxl, &pic, &o), &pic), "JPEG XL");
        assert!(same(&round(ExportKind::Jxl, &opaque, &o), &opaque), "JPEG XL opaca");
        assert!(same(&round(ExportKind::Pcx, &opaque, &o), &opaque), "PCX 24");
        assert!(same(&round(ExportKind::Pict, &opaque, &o), &opaque), "PICT");
    }

    #[test]
    fn palette_round_trips() {
        let pic = flat(53, 29);
        for rle in [false, true] {
            let o = ImgOptions { bmp: BmpDepth::Indexed8, bmp_rle: rle, ..ImgOptions::default() };
            assert!(same(&round(ExportKind::Bmp, &pic, &o), &pic), "BMP 8 rle {rle}");
        }
        let o = ImgOptions { pcx: PcxDepth::Indexed8, ..ImgOptions::default() };
        assert!(same(&round(ExportKind::Pcx, &pic, &o), &pic), "PCX 8");
        let o = ImgOptions::default();
        assert!(same(&round(ExportKind::Gif, &pic, &o), &pic), "GIF");
        // GIF keeps see-through pixels as its transparent colour.
        let mut t = pic.clone();
        for i in 0..40 {
            t.rgba[i * 4 + 3] = 0;
        }
        assert!(same(&round(ExportKind::Gif, &t, &o), &t), "GIF transparente");
        // Many colours: close, with and without dithering.
        let photo = sample(80, 60, false);
        for dither in [false, true] {
            let o = ImgOptions { gif_dither: dither, gif_colors: 64, ..ImgOptions::default() };
            let d = diff(&round(ExportKind::Gif, &photo, &o), &photo);
            assert!(d < 8.0, "GIF 64 colores, tramado {dither}: {d}");
        }
        let o = ImgOptions { bmp: BmpDepth::Indexed8, bmp_rle: true, ..ImgOptions::default() };
        let d = diff(&round(ExportKind::Bmp, &photo, &o), &photo);
        assert!(d < 6.0, "BMP 8 RLE: {d}");
    }

    #[test]
    fn wbmp_round_trip() {
        let mut pic = Picture::blank(19, 7, [0, 0, 0, 255]).unwrap();
        for i in 0..19 * 7 {
            if i % 3 == 0 {
                pic.rgba[i * 4..i * 4 + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        for dither in [false, true] {
            let o = ImgOptions { wbmp_dither: dither, ..ImgOptions::default() };
            assert!(same(&round(ExportKind::Wbmp, &pic, &o), &pic), "WBMP tramado {dither}");
        }
        assert_eq!(&encode_wbmp(&pic, false, 128)[..4], &[0, 0, 19, 7]);
        // A width over 127 takes two bytes.
        let wide = Picture::blank(300, 2, [255, 255, 255, 255]).unwrap();
        let b = encode_wbmp(&wide, true, 128);
        assert_eq!(&b[..5], &[0, 0, 0x82, 0x2C, 2]);
        assert!(same(&decode(&b, "wbmp").unwrap(), &wide));
        // Mid grey: half the pixels white with dithering, all or none with a threshold.
        let grey = Picture::blank(40, 40, [128, 128, 128, 255]).unwrap();
        let back = decode(&encode_wbmp(&grey, true, 128), "wbmp").unwrap();
        let white = back.rgba.chunks_exact(4).filter(|p| p[0] == 255).count();
        assert!((700..=900).contains(&white), "{white}");
    }

    #[test]
    fn lossy_round_trips() {
        let opaque = sample(64, 48, false);
        let pic = sample(64, 48, true);
        let o = ImgOptions { webp_quality: 90, ..ImgOptions::default() };
        let d = diff(&round(ExportKind::Jpeg, &opaque, &o), &opaque);
        assert!(d < 6.0, "JPEG {d}");
        let d = diff(&round(ExportKind::WebP, &opaque, &o), &opaque);
        assert!(d < 6.0, "WebP {d}");
        let back = round(ExportKind::WebP, &pic, &o);
        let d = diff(&back.flattened([255, 255, 255]), &pic.flattened([255, 255, 255]));
        assert!(d < 8.0, "WebP con alfa {d}");
        // AVIF: its header everywhere; read back where the system reads it.
        let o = ImgOptions { avif_speed: 10, avif_quality: 90, ..ImgOptions::default() };
        let a = encode(ExportKind::Avif, &pic, 72.0, &o, 90).unwrap();
        assert_eq!(&a[4..12], b"ftypavif");
        assert_eq!(sniff(&a, "avif"), Some(Sniffed::Avif));
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let back = decode(&a, "avif").unwrap();
            let d = diff(&back.flattened([255, 255, 255]), &pic.flattened([255, 255, 255]));
            assert!(d < 8.0, "AVIF {d}");
        }
    }

    #[test]
    fn heif() {
        if !can_write_heif() {
            assert!(ExportKind::Heif.unavailable().is_some());
            return;
        }
        let pic = sample(64, 48, false);
        let bytes = encode(ExportKind::Heif, &pic, 72.0, &ImgOptions { heif_quality: 95, ..ImgOptions::default() }, 90).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        assert_eq!(sniff(&bytes, "heic"), Some(Sniffed::Heif));
        let back = decode(&bytes, "heic").unwrap();
        let d = diff(&back, &pic);
        assert!(d < 8.0, "HEIF {d}");
        let with_alpha = sample(64, 48, true);
        let back = decode(&encode(ExportKind::Heif, &with_alpha, 72.0, &ImgOptions::default(), 90).unwrap(), "heic").unwrap();
        assert!(back.rgba[3] < 20, "HEIF guarda la transparencia");
    }

    #[test]
    fn icons() {
        let frames: Vec<Picture> = ICO_SIZES.iter().map(|&s| sample(s, s, true)).collect();
        for png in [false, true] {
            let bytes = encode_ico(&frames, png).unwrap();
            assert_eq!(&bytes[..6], &[0, 0, 1, 0, 7, 0]);
            // The biggest comes back.
            assert!(same(&decode(&bytes, "ico").unwrap(), &frames[6]), "ICO png {png}");
            let small = encode_ico(&frames[..1], png).unwrap();
            assert!(same(&decode(&small, "ico").unwrap(), &frames[0]), "ICO 16 png {png}");
        }
        let frames: Vec<Picture> = ICNS_SIZES.iter().map(|&s| sample(s, s, true)).collect();
        let bytes = encode_icns(&frames).unwrap();
        assert_eq!(&bytes[..4], b"icns");
        assert_eq!(u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize, bytes.len());
        assert!(same(&decode(&bytes, "icns").unwrap(), &frames[6]));
        // The classic run-length entries alone.
        let small = encode_icns(&frames[..1]).unwrap();
        assert!(same(&decode(&small, "icns").unwrap(), &frames[0]), "ICNS 16");
        let mut ch = vec![7u8; 300];
        ch.extend((0..200).map(|i| (i * 37 % 256) as u8));
        ch.extend([1, 1, 2, 2, 2, 3]);
        let mut packed = vec![];
        icns_rle(&ch, &mut packed);
        assert_eq!(icns_unrle(&packed, ch.len()).0, ch);
        // A page that isn't square sits in the middle of the icon.
        let tall = sample(10, 16, false).squared(16);
        assert_eq!((tall.w, tall.h, tall.rgba[3], tall.rgba[3 * 4 + 3]), (16, 16, 0, 255));
    }

    #[test]
    fn packbits_and_rle() {
        let mut row: Vec<u8> = vec![5; 300];
        row.extend((0..300).map(|i| (i * 13 % 251) as u8));
        row.extend([9, 9, 1, 2, 2, 2]);
        let mut p = vec![];
        packbits(&row, &mut p);
        assert_eq!(unpackbits(&p, row.len()), row);
        let mut r8 = vec![];
        rle8_row(&row[..520], &mut r8);
        assert_eq!(&r8[r8.len() - 2..], &[0, 0]);
        let mut pc = vec![];
        pcx_rle(&[0xC5, 1, 1, 1, 0xFF], &mut pc);
        assert_eq!(pc, vec![0xC1, 0xC5, 0xC3, 1, 0xC1, 0xFF]);
    }

    #[test]
    fn pict_layout() {
        let pic = sample(40, 30, false);
        let b = encode_pict(&pic, 300.0);
        // 512 bytes of header, then the frame, version 2 and its extended header with 300 ppp.
        assert_eq!(&b[512 + 2..512 + 10], &[0, 0, 0, 0, 0, 30, 0, 40]);
        assert_eq!(&b[522..528], &[0, 0x11, 2, 0xFF, 0x0C, 0]);
        assert_eq!(&b[528..532], &[0xFF, 0xFE, 0, 0]);
        assert_eq!(u32::from_be_bytes([b[532], b[533], b[534], b[535]]), 300 << 16);
        assert_eq!(&b[b.len() - 2..], &[0, 0xFF]);
        // Without the 512-byte header too.
        assert!(same(&decode(&b[512..], "pict").unwrap(), &pic));
        // Wider than one pixel map: in strips.
        let wide = sample(4100, 3, false);
        assert!(same(&decode(&encode_pict(&wide, 72.0), "pict").unwrap(), &wide));
        // Rows under 8 bytes are stored unpacked.
        let tiny = sample(1, 2, false);
        assert!(same(&decode(&encode_pict(&tiny, 72.0), "pct").unwrap(), &tiny));
    }

    /// Files as other programs write them: an icon whose PNG has no alpha (macOS writes them so)
    /// and a PICT holding QuickTime's uncompressed pixels (as macOS's own PICTs do).
    #[test]
    fn other_programs_files() {
        let pic = sample(48, 48, false);
        let png = encode_png(&pic, 72.0, 1).unwrap();
        let mut ico = vec![0, 0, 1, 0, 1, 0, 48, 48, 0, 0, 1, 0, 24, 0];
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(22u32.to_le_bytes());
        ico.extend(&png);
        assert!(same(&decode(&ico, "ico").unwrap(), &pic));
        // PressCraft's icons keep the alpha in their PNGs even when opaque.
        assert!(with_image(&encode_ico(&[sample(256, 256, false)], false).unwrap(), image::ImageFormat::Ico).is_ok());
        let (w, h) = (5usize, 3usize);
        let want = sample(w as u32, h as u32, false);
        let mut desc = vec![0u8; 86];
        desc[0..4].copy_from_slice(&86u32.to_be_bytes());
        desc[4..8].copy_from_slice(b"raw ");
        desc[32..34].copy_from_slice(&(w as u16).to_be_bytes());
        desc[34..36].copy_from_slice(&(h as u16).to_be_bytes());
        desc[44..48].copy_from_slice(&((w * h * 4) as u32).to_be_bytes());
        desc[82..84].copy_from_slice(&32u16.to_be_bytes());
        let mut qt = vec![0u8; 68];
        qt.extend(desc);
        qt.extend(want.rgba.chunks_exact(4).flat_map(|p| [255, p[0], p[1], p[2]]));
        let mut pict = vec![0, 0, 0, 0, 0, 0, 0, h as u8, 0, w as u8, 0x00, 0x11, 0x02, 0xFF, 0x0C, 0x00];
        pict.extend([0u8; 24]);
        pict.extend([0x82, 0x00]);
        pict.extend((qt.len() as u32).to_be_bytes());
        pict.extend(qt);
        pict.extend([0x00, 0xFF]);
        assert!(same(&decode(&pict, "pict").unwrap(), &want));
    }

    /// Grey with alpha in a TIFF (the tiff crate's writer has no such colour type).
    struct GreyAlpha8;
    impl tiff::encoder::colortype::ColorType for GreyAlpha8 {
        type Inner = u8;
        const TIFF_VALUE: tiff::tags::PhotometricInterpretation = tiff::tags::PhotometricInterpretation::BlackIsZero;
        const BITS_PER_SAMPLE: &'static [u16] = &[8, 8];
        const SAMPLE_FORMAT: &'static [tiff::tags::SampleFormat] = &[tiff::tags::SampleFormat::Uint, tiff::tags::SampleFormat::Uint];
        fn horizontal_predict(_: &[u8], _: &mut Vec<u8>) {}
    }

    /// A TIFF of grey with premultiplied alpha, as macOS writes them.
    #[test]
    fn tiff_grey_with_alpha() {
        let (w, h) = (7u32, 5u32);
        let px: Vec<(u8, u8)> = (0..w * h).map(|i| ((i * 37 % 256) as u8, if i % 3 == 0 { 255 } else { 128 })).collect();
        let data: Vec<u8> = px.iter().flat_map(|&(g, a)| [((g as u32 * a as u32 + 127) / 255) as u8, a]).collect();
        let mut cur = std::io::Cursor::new(Vec::new());
        {
            let mut enc = tiff::encoder::TiffEncoder::new(&mut cur).unwrap();
            let mut img = enc.new_image::<GreyAlpha8>(w, h).unwrap();
            img.encoder().write_tag(tiff::tags::Tag::ExtraSamples, &[1u16][..]).unwrap();
            img.write_data(&data).unwrap();
        }
        let back = decode(cur.get_ref(), "tif").unwrap();
        for (i, &(g, a)) in px.iter().enumerate() {
            let p = &back.rgba[i * 4..i * 4 + 4];
            assert!(p[3] == a && p[0] == p[1] && p[1] == p[2] && (p[0] as i32 - g as i32).abs() <= 2, "{i}: {p:?} {g} {a}");
        }
    }

    #[test]
    fn damaged_files_fail_gently() {
        let (pic, square) = (sample(30, 20, true), sample(32, 32, true));
        let o = ImgOptions { bmp: BmpDepth::Indexed8, bmp_rle: true, ..ImgOptions::default() };
        for kind in ExportKind::all().filter(|k| k.is_raster() && k.unavailable().is_none()) {
            let bytes = encode(kind, if kind.is_icon() { &square } else { &pic }, 72.0, &o, 80).unwrap();
            for cut in [bytes.len() / 2, 40.min(bytes.len())] {
                let _ = decode(&bytes[..cut], kind.ext());
            }
            let mut bad = bytes.clone();
            for i in (20..bad.len()).step_by(7) {
                bad[i] ^= 0x5A;
            }
            let _ = decode(&bad, kind.ext());
        }
        assert!(decode(b"hola", "png").is_err());
    }

    /// The system's own reader (ImageIO) reads what PressCraft writes: a check by other code.
    #[cfg(target_os = "macos")]
    #[test]
    fn system_reads_them() {
        let pic = sample(61, 37, true);
        let opaque = sample(61, 37, false);
        let o = ImgOptions::default();
        let check = |kind: ExportKind, p: &Picture, o: &ImgOptions, tol: f64| {
            let bytes = encode(kind, p, 72.0, o, 95).unwrap();
            let back = apple::decode(&bytes).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            let d = diff(&back.flattened([255, 255, 255]), &p.flattened([255, 255, 255]));
            assert!(d <= tol, "{kind:?} {o:?}: diferencia {d}");
        };
        check(ExportKind::Png, &pic, &o, 0.5);
        check(ExportKind::Tiff, &pic, &o, 0.5);
        check(ExportKind::Tiff, &opaque, &ImgOptions { tiff: TiffCompression::PackBits, ..o.clone() }, 0.5);
        check(ExportKind::Tiff, &opaque, &ImgOptions { tiff: TiffCompression::Deflate, ..o.clone() }, 0.5);
        check(ExportKind::Tga, &pic, &o, 0.5);
        check(ExportKind::Tga, &opaque, &ImgOptions { tga_rle: false, ..o.clone() }, 0.5);
        check(ExportKind::Bmp, &opaque, &o, 0.5);
        check(ExportKind::Bmp, &pic, &ImgOptions { bmp: BmpDepth::Rgba32, ..o.clone() }, 0.5);
        check(ExportKind::Bmp, &flat(53, 29), &ImgOptions { bmp: BmpDepth::Indexed8, bmp_rle: true, ..o.clone() }, 0.5);
        check(ExportKind::Bmp, &flat(53, 29), &ImgOptions { bmp: BmpDepth::Indexed8, ..o.clone() }, 0.5);
        check(ExportKind::Gif, &flat(53, 29), &o, 0.5);
        check(ExportKind::WebP, &pic, &ImgOptions { webp_lossless: true, ..o.clone() }, 0.5);
        check(ExportKind::WebP, &opaque, &o, 6.0);
        check(ExportKind::WebP, &pic, &o, 8.0);
        check(ExportKind::Jxl, &pic, &o, 0.5);
        check(ExportKind::Pict, &opaque, &o, 0.5);
        check(ExportKind::Avif, &opaque, &ImgOptions { avif_speed: 10, avif_quality: 90, ..o.clone() }, 6.0);
        let ico: Vec<Picture> = [16, 32, 256].iter().map(|&s| sample(s, s, true)).collect();
        for png in [false, true] {
            assert!(apple::decode(&encode_ico(&ico, png).unwrap()).is_ok(), "ICO png {png}");
        }
        let icns: Vec<Picture> = ICNS_SIZES.iter().map(|&s| sample(s, s, true)).collect();
        assert!(apple::decode(&encode_icns(&icns).unwrap()).is_ok());
        assert!(apple::decode(&encode_icns(&icns[..2]).unwrap()).is_ok());
    }
}
