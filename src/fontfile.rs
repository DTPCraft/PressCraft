//! Font files for the Font mode: writes TrueType (`glyf`) and OpenType/CFF fonts, wraps them in
//! WOFF 1.0, WOFF 2.0 and EOT, and exports SVG fonts, UFO and PostScript Type 1; reads all of those
//! (and TTC collections) back into editable glyphs with [`read_any`].
//!
//! Outlines are [`BezPath`]s in font units with y pointing up. The writers fix each contour's
//! direction from its nesting depth, so contours may be drawn either way round, but they must not
//! overlap (union them first). Kerning is written to `kern` and `GPOS`, ligatures to `GSUB` `liga`.
//!
//! Every reader checks its input (sizes are capped, offsets bounds-checked) and answers damaged
//! files with a Spanish error; none of them prints.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::OnceLock;

use kurbo::{BezPath, CubicBez, Line, ParamCurve, ParamCurveArea, PathEl, PathSeg, Point, QuadBez, Rect, Shape};
use ttf_parser::{Face, GlyphId, PlatformId, Tag};

/// Largest distance, in font units, between a cubic and the quadratics that replace it.
const QUAD_TOLERANCE: f64 = 0.5;
/// A curve whose control points lie this close to its chord is written as a line.
const FLAT_TOLERANCE: f64 = 0.05;
/// Outline coordinates must stay within ±this, so every delta fits in 16 bits.
const COORD_LIMIT: f64 = 16383.0;
/// GPOS class kerning is expanded into pairs only while the total stays under this.
const MAX_CLASS_PAIRS: usize = 20_000;
/// Upper bound on pair records read from GPOS, against hostile files.
const MAX_LISTED_PAIRS: usize = 1_000_000;
/// Most bytes a font may unpack to (WOFF tables, Brotli streams, zip entries): compression bombs.
const MAX_FONT_BYTES: usize = 256 << 20;
/// Most tables a container may list.
const MAX_TABLES: usize = 1024;
/// Kerning expanded from classes or groups (SVG, UFO) stops at this many pairs.
const MAX_EXPANDED_PAIRS: usize = 100_000;
/// Most glyphs taken from a file that has no glyph count of its own.
const MAX_GLYPHS: usize = 65_535;

// ── Public data ─────────────────────────────────────────────────────────────────────────────

/// Names and font-wide metrics. Empty or zero fields get defaults when writing (those of
/// [`FontInfo::new`] scaled to the em; x-height and cap height measured from "x" and "H").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontInfo {
    /// Family name, e.g. "Mi Fuente".
    pub family: String,
    /// Style name, e.g. "Regular", "Bold Italic", "Light".
    pub style: String,
    /// Version as text, e.g. "1.000".
    pub version: String,
    /// Designer (name ID 9).
    pub designer: String,
    /// Copyright notice (name ID 0).
    pub copyright: String,
    /// License text (name ID 13).
    pub license: String,
    /// Description (name ID 10).
    pub description: String,
    /// Units per em, 16–16384.
    pub upm: u16,
    /// Typographic ascender (positive).
    pub ascender: i16,
    /// Typographic descender (negative).
    pub descender: i16,
    /// Extra space between lines.
    pub line_gap: i16,
    /// Height of flat lowercase letters.
    pub x_height: i16,
    /// Height of flat capitals.
    pub cap_height: i16,
    /// Slant in degrees counterclockwise from vertical (negative for usual italics).
    pub italic_angle: f32,
    /// `usWeightClass`, 100–900.
    pub weight: u16,
    /// `usWidthClass`, 1–9.
    pub width: u16,
    /// Top of the underline relative to the baseline.
    pub underline_position: i16,
    /// Underline thickness.
    pub underline_thickness: i16,
}

impl FontInfo {
    /// Usual values for a 1000-unit em: version 1.000, ascender 800, descender −200, line gap 200,
    /// x-height 500, cap height 700, width 5, underline at −100 and 50 thick; the weight comes
    /// from the style name ("Bold" 700, "Light" 300…, else 400).
    pub fn new(family: &str, style: &str) -> Self {
        FontInfo {
            family: family.to_string(),
            style: style.to_string(),
            version: "1.000".to_string(),
            upm: 1000,
            ascender: 800,
            descender: -200,
            line_gap: 200,
            x_height: 500,
            cap_height: 700,
            weight: weight_from_style(style),
            width: 5,
            underline_position: -100,
            underline_thickness: 50,
            ..Default::default()
        }
    }
}

/// One glyph.
#[derive(Clone, Debug, Default)]
pub struct Glyph {
    /// PostScript glyph name ("A", "uni00E9", ".notdef"…).
    pub name: String,
    /// Unicode code points mapped to this glyph.
    pub unicodes: Vec<u32>,
    /// Advance width in font units.
    pub advance: u16,
    /// Outline in font units, y up; lines, quadratics and cubics; contours are closed.
    pub outline: BezPath,
}

/// A whole font. Kerning and ligatures refer to glyphs by name; unknown names are skipped.
#[derive(Clone, Debug, Default)]
pub struct FontData {
    /// Names and metrics.
    pub info: FontInfo,
    /// Glyphs in font order; writers put ".notdef" first (an empty one is added when missing).
    pub glyphs: Vec<Glyph>,
    /// Kerning: (left glyph name, right glyph name, value).
    pub kerning: Vec<(String, String, i16)>,
    /// Ligatures: (component glyph names, ligature glyph name).
    pub ligatures: Vec<(Vec<String>, String)>,
}

/// A font file format. [`read_any`] reads all of them; the writers cover every one but TTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontFormat {
    /// TrueType outlines (`glyf`) in an sfnt file.
    Ttf,
    /// PostScript outlines (`CFF `) in an sfnt file.
    Otf,
    /// Several sfnt fonts in one file.
    Ttc,
    /// WOFF 1.0 (zlib-compressed tables).
    Woff,
    /// WOFF 2.0 (Brotli-compressed tables).
    Woff2,
    /// Embedded OpenType (Internet Explorer's font file).
    Eot,
    /// A font drawn in an SVG file (`<font>` with `<glyph>` elements).
    Svg,
    /// PostScript Type 1: PFA (text) or PFB (binary segments).
    Type1,
    /// Unified Font Object: a `.ufo` folder or a `.ufoz` zip.
    Ufo,
}

impl FontFormat {
    /// The format of `bytes`, from their first bytes (or their text for SVG and PFA). `ext` (a file
    /// extension, with or without the dot, in any case) decides only when the content says
    /// nothing; a `.ufo` is a folder, so it is told by its extension alone (pass empty `bytes`),
    /// and a `.ufoz` is a zip.
    pub fn detect(bytes: &[u8], ext: &str) -> Option<FontFormat> {
        let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        if bytes.starts_with(b"PK\x03\x04") {
            return (ext == "ufoz" || zip_holds_ufo(bytes)).then_some(FontFormat::Ufo);
        }
        format_by_content(bytes).or(match ext.as_str() {
            "ttf" => Some(FontFormat::Ttf),
            "otf" => Some(FontFormat::Otf),
            "ttc" | "otc" => Some(FontFormat::Ttc),
            "woff" => Some(FontFormat::Woff),
            "woff2" => Some(FontFormat::Woff2),
            "eot" => Some(FontFormat::Eot),
            "svg" => Some(FontFormat::Svg),
            "pfa" | "pfb" | "t1" => Some(FontFormat::Type1),
            "ufo" | "ufoz" => Some(FontFormat::Ufo),
            _ => None,
        })
    }

    /// The format's name for menus and messages.
    pub fn label(self) -> &'static str {
        match self {
            FontFormat::Ttf => "TrueType",
            FontFormat::Otf => "OpenType (CFF)",
            FontFormat::Ttc => "Colección TrueType",
            FontFormat::Woff => "WOFF 1.0",
            FontFormat::Woff2 => "WOFF 2.0",
            FontFormat::Eot => "Embedded OpenType",
            FontFormat::Svg => "Fuente SVG",
            FontFormat::Type1 => "PostScript Type 1",
            FontFormat::Ufo => "UFO",
        }
    }
}

/// Extended metadata for WOFF and WOFF2 files (stored as compressed XML).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WoffMeta {
    /// Who made or sells the font.
    pub vendor: String,
    /// The vendor's web address.
    pub vendor_url: String,
    /// The license text.
    pub license: String,
    /// Where the license can be read.
    pub license_url: String,
    /// What the font is.
    pub description: String,
}

/// How [`write_woff2`] packs a font.
#[derive(Clone, Debug, PartialEq)]
pub struct Woff2Options {
    /// Brotli quality, 0–11: 11 packs best and is slowest.
    pub quality: u8,
    /// Extended metadata block, if any.
    pub meta: Option<WoffMeta>,
    /// Apply WOFF2's glyph transform to TrueType outlines (about a tenth smaller). Fonts whose
    /// glyph data cannot be taken apart are stored untransformed anyway.
    pub transform: bool,
}

impl Default for Woff2Options {
    fn default() -> Self {
        Woff2Options { quality: 11, meta: None, transform: true }
    }
}

/// Options for [`write_ttf_with`].
#[derive(Clone, Debug, PartialEq)]
pub struct TtfOptions {
    /// Write glyph names (`post` version 2.0); without them the font is smaller (version 3.0).
    pub glyph_names: bool,
}

impl Default for TtfOptions {
    fn default() -> Self {
        TtfOptions { glyph_names: true }
    }
}

// ── Public functions ────────────────────────────────────────────────────────────────────────

/// Writes a TrueType font (`glyf` outlines; cubics become quadratic splines within half a unit).
pub fn write_ttf(f: &FontData) -> Result<Vec<u8>, String> {
    write_ttf_with(f, &TtfOptions::default())
}

/// [`write_ttf`] with options (glyph names in `post` or not).
pub fn write_ttf_with(f: &FontData, o: &TtfOptions) -> Result<Vec<u8>, String> {
    let p = prepare(f)?;
    let (mut glyf, mut offsets, mut boxes) = (Vec::new(), vec![0], Vec::new());
    let (mut max_points, mut max_contours) = (0u16, 0u16);
    for (contours, name) in p.outlines.iter().zip(&p.names) {
        let points: Vec<Vec<TtPoint>> =
            contours.iter().map(|c| tt_contour(&reversed(c))).filter(|c| !c.is_empty()).collect();
        let total: usize = points.iter().map(Vec::len).sum();
        let (Ok(total), Ok(n)) = (u16::try_from(total), i16::try_from(points.len())) else {
            return Err(format!("El glifo «{name}» tiene demasiados puntos."));
        };
        max_points = max_points.max(total);
        max_contours = max_contours.max(n.unsigned_abs());
        boxes.push(encode_simple_glyph(&points, &mut glyf));
        glyf.pad4();
        offsets.push(glyf.len());
    }
    let long = glyf.len() > 0x1FFFE;
    let mut loca = Vec::new();
    for o in offsets {
        if long {
            loca.u32(u32::try_from(o).map_err(|_| "Los datos de los glifos son demasiado grandes.")?);
        } else {
            loca.u16((o / 2) as u16);
        }
    }
    build_font(&p, &boxes, Outlines::Glyf { glyf, loca, long, max_points, max_contours, names: o.glyph_names })
}

/// Writes an OpenType font with CFF outlines (`OTTO`), hint-free Type 2 charstrings.
pub fn write_otf(f: &FontData) -> Result<Vec<u8>, String> {
    let p = prepare(f)?;
    let (default_width, nominal_width) = cff_widths(&p.advances);
    let (mut charstrings, mut boxes) = (Vec::new(), Vec::new());
    for ((contours, name), &advance) in p.outlines.iter().zip(&p.names).zip(&p.advances) {
        let width = (i32::from(advance) != default_width).then_some(i32::from(advance) - nominal_width);
        let (cs, bbox) = charstring(contours, width).map_err(|e| format!("Glifo «{name}»: {e}"))?;
        charstrings.push(cs);
        boxes.push(bbox);
    }
    let cff = cff_table(&p, &charstrings, union_all(&boxes), default_width, nominal_width)?;
    build_font(&p, &boxes, Outlines::Cff(cff))
}

/// Wraps a TrueType or CFF font (not a collection) in WOFF 1.0, zlib-compressing each table.
pub fn write_woff(sfnt: &[u8]) -> Result<Vec<u8>, String> {
    write_woff_with(sfnt, None)
}

/// [`write_woff`] plus an extended metadata block (vendor, license, description) when given.
pub fn write_woff_with(sfnt: &[u8], meta: Option<&WoffMeta>) -> Result<Vec<u8>, String> {
    let short = || "La fuente está incompleta.".to_string();
    let flavor = rd32(sfnt, 0).ok_or_else(short)?;
    if !matches!(&flavor.to_be_bytes(), b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err("No es una fuente TrueType u OpenType suelta.".into());
    }
    let count = usize::from(rd16(sfnt, 4).ok_or_else(short)?);
    if count == 0 {
        return Err("La fuente no tiene tablas.".into());
    }
    // (tag, checksum, original offset, original length, stored bytes)
    let mut tables = Vec::with_capacity(count);
    for r in (0..count).map(|i| 12 + 16 * i) {
        let tag: [u8; 4] = sfnt.get(r..r + 4).ok_or_else(short)?.try_into().map_err(|_| short())?;
        let field = |k| rd32(sfnt, r + k).ok_or_else(short);
        let (sum, at, len) = (field(4)?, field(8)? as usize, field(12)? as usize);
        let data = at.checked_add(len).and_then(|end| sfnt.get(at..end)).ok_or_else(short)?;
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 9);
        tables.push((tag, sum, at, len, if packed.len() < data.len() { packed } else { data.to_vec() }));
    }
    tables.sort_by_key(|t| t.0);
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&i| tables[i].2);
    let (mut placed, mut end) = (vec![0; count], 44 + 20 * count);
    for &i in &order {
        placed[i] = end;
        end += pad4(tables[i].4.len());
    }
    let sfnt_size = 12 + 16 * count + tables.iter().map(|t| pad4(t.3)).sum::<usize>();
    let to32 = |v: usize| u32::try_from(v).map_err(|_| "La fuente es demasiado grande para WOFF.".to_string());
    let revision = tables.iter().find(|t| &t.0 == b"head").and_then(|t| rd32(sfnt, t.2 + 4)).unwrap_or(0x0001_0000);
    // The metadata block follows the (4-byte aligned) tables, zlib-compressed.
    let meta_xml = meta.and_then(meta_xml);
    let packed_meta = meta_xml.as_ref().map(|xml| miniz_oxide::deflate::compress_to_vec_zlib(xml.as_bytes(), 9));
    let meta_fields = match (&packed_meta, &meta_xml) {
        (Some(z), Some(xml)) => [to32(end)?, to32(z.len())?, to32(xml.len())?],
        _ => [0; 3],
    };
    let total = end + packed_meta.as_ref().map_or(0, |z| pad4(z.len()));
    let mut out = Vec::with_capacity(total);
    out.tag(b"wOFF");
    for v in [flavor, to32(total)?, (count as u32) << 16, to32(sfnt_size)?, revision] {
        out.u32(v); // numTables + reserved; the version is the head's fontRevision
    }
    meta_fields.iter().for_each(|&v| out.u32(v));
    out.u32(0); // no private data
    out.u32(0);
    for (t, &at) in tables.iter().zip(&placed) {
        out.tag(&t.0);
        for v in [to32(at)?, to32(t.4.len())?, to32(t.3)?, t.1] {
            out.u32(v);
        }
    }
    for &i in &order {
        out.extend_from_slice(&tables[i].4);
        out.pad4();
    }
    if let Some(z) = &packed_meta {
        out.extend_from_slice(z);
        out.pad4();
    }
    Ok(out)
}

/// Reads font `index` of a TTF, OTF or TTC file: names, metrics, outlines (quadratics stay
/// quadratics), advances, code points, glyph names, kerning and `liga` ligatures.
pub fn read_font(bytes: &[u8], index: u32) -> Result<FontData, String> {
    // ttf-parser has debug assertions that damaged files can trip; they become errors too.
    std::panic::catch_unwind(|| read_face(bytes, index)).unwrap_or_else(|_| Err("El archivo de fuente está dañado.".into()))
}

fn read_face(bytes: &[u8], index: u32) -> Result<FontData, String> {
    let face = Face::parse(bytes, index).map_err(|e| format!("No se puede leer la fuente ({e})."))?;
    let count = face.number_of_glyphs();
    let name = |id| read_name(&face, id);
    let hhea = face.tables().hhea;
    let (ascender, descender, line_gap) = match face.tables().os2 {
        Some(os2) if os2.typographic_ascender() != 0 || os2.typographic_descender() != 0 => {
            (os2.typographic_ascender(), os2.typographic_descender(), os2.typographic_line_gap())
        }
        _ => (hhea.ascender, hhea.descender, hhea.line_gap),
    };
    let underline = face.underline_metrics();
    let info = FontInfo {
        family: name(16).or_else(|| name(1)).unwrap_or_default(),
        style: name(17).or_else(|| name(2)).unwrap_or_default(),
        version: name(5).map(|v| clean_version(&v)).unwrap_or_default(),
        designer: name(9).unwrap_or_default(),
        copyright: name(0).unwrap_or_default(),
        license: name(13).unwrap_or_default(),
        description: name(10).unwrap_or_default(),
        upm: face.units_per_em(),
        ascender,
        descender,
        line_gap,
        x_height: face.x_height().unwrap_or(0),
        cap_height: face.capital_height().unwrap_or(0),
        italic_angle: face.italic_angle(),
        weight: face.weight().to_number(),
        width: face.width().to_number(),
        underline_position: underline.map_or(0, |u| u.position),
        underline_thickness: underline.map_or(0, |u| u.thickness),
    };

    let mut unicodes = vec![BTreeSet::new(); usize::from(count)];
    let raw_cmap = face.raw_face().table(Tag::from_bytes(b"cmap")).unwrap_or_default();
    if let Some(cmap) = face.tables().cmap {
        let mut done = HashSet::new(); // encodings often share one subtable
        for i in 0..cmap.subtables.len() {
            // Damaged subtables could take ages to list, so they are skipped.
            let Some(at) = cmap_subtable_at(raw_cmap, i).filter(|&at| !done.contains(&at)) else { continue };
            let Some(sub) = cmap.subtables.get(i).filter(|s| s.is_unicode()) else { continue };
            done.insert(at);
            sub.codepoints(|cp| {
                if let Some(set) = sub.glyph_index(cp).and_then(|g| unicodes.get_mut(usize::from(g.0))) {
                    set.insert(cp);
                }
            });
        }
    }

    let post_names = face.raw_face().table(Tag::from_bytes(b"post")).and_then(post_names).unwrap_or_default();
    let mut used = HashSet::new();
    let mut glyphs = Vec::with_capacity(usize::from(count));
    for (gid, cps) in (0..count).zip(unicodes) {
        let id = GlyphId(gid);
        let mut sink = PathSink(BezPath::new());
        let outline = if face.outline_glyph(id, &mut sink).is_some() { sink.0 } else { BezPath::new() };
        let unicodes: Vec<u32> = if gid == 0 { Vec::new() } else { cps.into_iter().collect() };
        let own = post_names.get(usize::from(gid)).filter(|n| !n.is_empty()).cloned();
        let base = match own.or_else(|| face.glyph_name(id).map(str::to_string)) {
            Some(n) if !n.is_empty() => n,
            _ if gid == 0 => ".notdef".to_string(),
            _ => unicodes.first().and_then(|&c| char::from_u32(c)).map_or_else(|| format!("glyph{gid}"), glyph_name_for),
        };
        let advance = face.glyph_hor_advance(id).unwrap_or(0);
        glyphs.push(Glyph { name: unique_name(&base, &mut used, usize::MAX), unicodes, advance, outline });
    }

    let name_of = |g: u16| glyphs.get(usize::from(g)).map(|g| g.name.clone());
    let kerning =
        read_kerning(&face, count).into_iter().filter_map(|((l, r), v)| Some((name_of(l)?, name_of(r)?, v))).collect();
    let ligatures = read_ligatures(&face)
        .into_iter()
        .filter_map(|(comps, lig)| Some((comps.into_iter().map(name_of).collect::<Option<_>>()?, name_of(lig)?)))
        .collect();
    Ok(FontData { info, glyphs, kerning, ligatures })
}

/// The glyph name for a character: Adobe Glyph List names for common Latin and punctuation,
/// otherwise "uniXXXX" (BMP) or "uXXXXX".
pub fn glyph_name_for(c: char) -> String {
    let cp = c as u32;
    let listed = match cp {
        0x20..=0x7E => ASCII_NAMES.split_whitespace().nth((cp - 0x20) as usize),
        0xA0..=0xFF => LATIN1_NAMES.split_whitespace().nth((cp - 0xA0) as usize),
        0x100..=0x17F => LATIN_EXT_A_NAMES.split_whitespace().nth((cp - 0x100) as usize),
        _ => EXTRA_NAMES.iter().find(|e| e.0 == cp).map(|e| e.1),
    };
    match listed {
        Some(name) if name != "-" => name.to_string(),
        _ if cp <= 0xFFFF => format!("uni{cp:04X}"),
        _ => format!("u{cp:X}"),
    }
}

// ── Preparation ─────────────────────────────────────────────────────────────────────────────

/// A font resolved for writing: defaults applied, ".notdef" first, names unique and valid,
/// contours oriented the CFF way (outer ones counterclockwise), features by glyph id.
struct Prepared {
    info: FontInfo,
    style: StyleNames,
    names: Vec<String>,
    advances: Vec<u16>,
    outlines: Vec<Vec<Contour>>,
    cmap: Vec<(u32, u16)>,
    kerning: Vec<(u16, u16, i16)>,
    ligatures: Vec<(Vec<u16>, u16)>,
}

fn prepare(f: &FontData) -> Result<Prepared, String> {
    let info = effective_info(f)?;
    let blank = Glyph { name: ".notdef".into(), advance: info.upm / 2, ..Glyph::default() };
    let notdef = f.glyphs.iter().position(|g| g.name == ".notdef");
    let order: Vec<&Glyph> = std::iter::once(notdef.map_or(&blank, |i| &f.glyphs[i]))
        .chain(f.glyphs.iter().enumerate().filter(|&(i, _)| Some(i) != notdef).map(|(_, g)| g))
        .collect();
    if order.len() > 0xFFFF {
        return Err(format!("{} glifos: una fuente admite 65535 como máximo.", order.len()));
    }
    let (mut used, mut ids, mut cmap) = (HashSet::new(), HashMap::new(), BTreeMap::new());
    let (mut names, mut outlines) = (Vec::new(), Vec::new());
    for (gid, g) in order.iter().enumerate() {
        let name = if gid == 0 { ".notdef".to_string() } else { output_name(g, gid) };
        names.push(unique_name(&name, &mut used, 63));
        ids.entry(g.name.as_str()).or_insert(gid as u16);
        outlines.push(orient(contours_of(&g.outline).map_err(|e| format!("Glifo «{}»: {e}", g.name))?));
        for &cp in g.unicodes.iter().filter(|_| gid > 0) {
            if cp <= 0x10FFFF && !(0xD800..=0xDFFF).contains(&cp) {
                cmap.entry(cp).or_insert(gid as u16);
            }
        }
    }
    let mut kerning = BTreeMap::new();
    for (left, right, value) in f.kerning.iter().filter(|k| k.2 != 0) {
        if let (Some(&l), Some(&r)) = (ids.get(left.as_str()), ids.get(right.as_str())) {
            kerning.entry((l, r)).or_insert(*value);
        }
    }
    let (mut seen, mut ligatures) = (HashSet::new(), Vec::new());
    for (comps, lig) in &f.ligatures {
        let comp_ids: Option<Vec<u16>> = comps.iter().map(|c| ids.get(c.as_str()).copied()).collect();
        if let (Some(comps), Some(&lig)) = (comp_ids, ids.get(lig.as_str())) {
            if comps.len() >= 2 && seen.insert(comps.clone()) {
                ligatures.push((comps, lig));
            }
        }
    }
    Ok(Prepared {
        style: style_names(&info),
        info,
        names,
        advances: order.iter().map(|g| g.advance).collect(),
        outlines,
        cmap: cmap.into_iter().collect(),
        kerning: kerning.into_iter().map(|((l, r), v)| (l, r, v)).collect(),
        ligatures,
    })
}

/// The info with defaults filled in and values clamped to what the tables can hold.
fn effective_info(f: &FontData) -> Result<FontInfo, String> {
    let mut i = f.info.clone();
    i.upm = if i.upm == 0 { 1000 } else { i.upm };
    if !(16..=16384).contains(&i.upm) {
        return Err(format!("Las unidades por em deben estar entre 16 y 16384, no {}.", i.upm));
    }
    let scaled = |k: f64| (f64::from(i.upm) * k).round() as i16;
    let or = |s: &str, default: &str| if s.trim().is_empty() { default.to_string() } else { s.trim().to_string() };
    i.family = or(&i.family, "Untitled");
    i.style = or(&i.style, "Regular");
    let version = i.version.trim();
    let version = match version.get(..7) {
        Some(word) if word.eq_ignore_ascii_case("version") => &version[7..],
        _ => version,
    };
    i.version = or(version, "1.000");
    if i.ascender == 0 {
        i.ascender = scaled(0.8);
    }
    i.descender = if i.descender == 0 { scaled(-0.2) } else { -i.descender.saturating_abs() };
    if i.x_height == 0 {
        i.x_height = glyph_top(f, 'x').unwrap_or_else(|| scaled(0.5));
    }
    if i.cap_height == 0 {
        i.cap_height = glyph_top(f, 'H').unwrap_or_else(|| scaled(0.7));
    }
    i.italic_angle = if i.italic_angle.is_finite() { i.italic_angle.clamp(-89.0, 89.0) } else { 0.0 };
    i.weight = if i.weight == 0 { weight_from_style(&i.style) } else { i.weight.clamp(1, 1000) };
    i.width = if i.width == 0 { 5 } else { i.width.clamp(1, 9) };
    if i.underline_thickness == 0 {
        i.underline_thickness = scaled(0.05).max(1);
    }
    if i.underline_position == 0 {
        i.underline_position = scaled(-0.1);
    }
    Ok(i)
}

/// Top of the glyph mapped to `c`, if it has an outline.
fn glyph_top(f: &FontData, c: char) -> Option<i16> {
    let g = f.glyphs.iter().find(|g| g.unicodes.contains(&(c as u32)))?;
    let y = g.outline.segments().next().map(|_| g.outline.bounding_box().y1)?;
    (y.is_finite() && y > 0.0).then(|| y.round().min(32767.0) as i16)
}

/// The weight class a style name suggests (English or Spanish), 400 when it names none.
fn weight_from_style(style: &str) -> u16 {
    const WEIGHTS: [(&str, u16); 14] = [
        ("thin", 100), ("hairline", 100), ("extralight", 200), ("ultralight", 200), ("semibold", 600),
        ("demibold", 600), ("extrabold", 800), ("ultrabold", 800), ("light", 300), ("medium", 500),
        ("bold", 700), ("negrita", 700), ("black", 900), ("heavy", 900),
    ];
    let s: String = style.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect();
    WEIGHTS.iter().find(|w| s.contains(w.0)).map_or(400, |w| w.1)
}

fn weight_name(weight: u16) -> &'static str {
    const NAMES: [&str; 9] = ["Thin", "ExtraLight", "Light", "Regular", "Medium", "SemiBold", "Bold", "ExtraBold", "Black"];
    NAMES[usize::from((weight + 50) / 100).clamp(1, 9) - 1]
}

/// How the style maps onto legacy four-style naming (Regular, Italic, Bold, Bold Italic).
struct StyleNames {
    /// Name ID 1: the family plus any style words beyond Regular/Bold/Italic.
    family: String,
    /// Name ID 2.
    subfamily: &'static str,
    /// Name ID 4.
    full: String,
    /// Name ID 6 and the CFF font name.
    postscript: String,
    bold: bool,
    italic: bool,
    oblique: bool,
}

/// Style words are matched in English and Spanish ("Negrita", "Cursiva").
fn style_names(info: &FontInfo) -> StyleNames {
    const ITALIC: [&str; 6] = ["italic", "cursiva", "itálica", "italica", "oblique", "oblicua"];
    let words: Vec<String> = info.style.split_whitespace().map(str::to_lowercase).collect();
    let italic = words.iter().any(|w| ITALIC.contains(&w.as_str()));
    let oblique = words.iter().any(|w| w == "oblique" || w == "oblicua");
    let rest: Vec<&str> = info
        .style
        .split_whitespace()
        .zip(&words)
        .filter(|(_, w)| !ITALIC.contains(&w.as_str()) && *w != "regular" && *w != "normal")
        .map(|(word, _)| word)
        .collect();
    let bold = rest.len() == 1 && matches!(rest[0].to_lowercase().as_str(), "bold" | "negrita");
    let family =
        if rest.is_empty() || bold { info.family.clone() } else { format!("{} {}", info.family, rest.join(" ")) };
    let subfamily = match (bold, italic) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (false, false) => "Regular",
    };
    let full = format!("{} {}", info.family, info.style);
    StyleNames { family, subfamily, full, postscript: postscript_name(&info.family, &info.style), bold, italic, oblique }
}

/// "Family-Style" without spaces or characters PostScript names forbid, at most 63 long.
fn postscript_name(family: &str, style: &str) -> String {
    let part = |s: &str| -> String {
        s.chars().filter_map(ascii_fold).filter(|c| c.is_ascii_graphic() && !"[](){}<>/%".contains(*c)).collect()
    };
    let (family, style) = (part(family), part(style));
    let mut name = match (family.is_empty(), style.is_empty()) {
        (true, _) => format!("Untitled-{style}"),
        (false, true) => family,
        (false, false) => format!("{family}-{style}"),
    };
    name.truncate(63);
    name
}

/// ASCII stays; common accented Latin letters lose their accent; anything else is dropped.
fn ascii_fold(c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c);
    }
    FOLD_FROM.chars().position(|f| f == c).and_then(|i| FOLD_TO.chars().nth(i))
}

/// Printable ASCII for CFF strings.
fn cff_ascii(s: &str) -> String {
    s.replace('©', "(c)").chars().filter_map(ascii_fold).filter(|c| !c.is_ascii_control()).collect()
}

/// The name written for a glyph: its own when valid, else one from its code point or letters.
fn output_name(g: &Glyph, gid: usize) -> String {
    let n = g.name.as_str();
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '_';
    if !n.is_empty() && n.chars().all(allowed) && !n.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return n.to_string();
    }
    if let Some(c) = g.unicodes.iter().find_map(|&u| char::from_u32(u)) {
        return glyph_name_for(c);
    }
    let cleaned: String = n.chars().filter_map(ascii_fold).filter(|&c| allowed(c)).collect();
    match cleaned.chars().next() {
        None => format!("glyph{gid}"),
        Some(c) if c.is_ascii_digit() || c == '.' => format!("_{cleaned}"),
        Some(_) => cleaned,
    }
}

/// `base`, or `base.1`, `base.2`… — the first not yet in `used` (at most `max` characters).
fn unique_name(base: &str, used: &mut HashSet<String>, max: usize) -> String {
    let cut = |n: usize| base.char_indices().nth(n).map_or(base, |(i, _)| &base[..i]).to_string();
    let mut name = cut(max);
    for k in 1.. {
        if !used.contains(&name) {
            break;
        }
        let suffix = format!(".{k}");
        name = cut(max.saturating_sub(suffix.len())) + &suffix;
    }
    used.insert(name.clone());
    name
}

// ── Contours ────────────────────────────────────────────────────────────────────────────────

/// A closed contour: segments where the last one ends at the start of the first.
type Contour = Vec<PathSeg>;

/// Splits a path into closed contours (adding closing lines) and checks every coordinate.
fn contours_of(path: &BezPath) -> Result<Vec<Contour>, String> {
    fn close(cur: &mut Contour, start: Point, last: Point, out: &mut Vec<Contour>) {
        if !cur.is_empty() {
            if last != start {
                cur.push(PathSeg::Line(Line::new(last, start)));
            }
            out.push(std::mem::take(cur));
        }
    }
    let check = |p: Point| {
        let ok = |v: f64| v.is_finite() && v.abs() <= COORD_LIMIT;
        if ok(p.x) && ok(p.y) { Ok(p) } else { Err(format!("El punto ({}, {}) queda fuera de ±{COORD_LIMIT}.", p.x, p.y)) }
    };
    let (mut out, mut cur, mut start, mut last) = (Vec::new(), Vec::new(), Point::ZERO, Point::ZERO);
    for el in path.elements() {
        let seg = match *el {
            PathEl::MoveTo(p) => {
                close(&mut cur, start, last, &mut out);
                (start, last) = (check(p)?, check(p)?);
                continue;
            }
            PathEl::ClosePath => {
                close(&mut cur, start, last, &mut out);
                last = start;
                continue;
            }
            PathEl::LineTo(p) => PathSeg::Line(Line::new(last, check(p)?)),
            PathEl::QuadTo(a, p) => PathSeg::Quad(QuadBez::new(last, check(a)?, check(p)?)),
            PathEl::CurveTo(a, b, p) => PathSeg::Cubic(CubicBez::new(last, check(a)?, check(b)?, check(p)?)),
        };
        last = seg.end();
        if !matches!(seg, PathSeg::Line(l) if l.p0 == l.p1) {
            cur.push(seg);
        }
    }
    close(&mut cur, start, last, &mut out);
    Ok(out)
}

fn area(c: &[PathSeg]) -> f64 {
    c.iter().map(ParamCurveArea::signed_area).sum()
}

fn reversed(c: &[PathSeg]) -> Contour {
    c.iter().rev().map(PathSeg::reverse).collect()
}

fn to_path(c: &[PathSeg]) -> BezPath {
    let mut path = BezPath::new();
    if let Some(first) = c.first() {
        path.move_to(first.start());
        c.iter().for_each(|seg| path.push(seg.as_path_el()));
        path.close_path();
    }
    path
}

/// Orients contours the CFF way: those inside an even number of others (outer contours)
/// counterclockwise with y up, the rest (holes) clockwise. Contours without area are dropped.
fn orient(contours: Vec<Contour>) -> Vec<Contour> {
    let contours: Vec<Contour> = contours.into_iter().filter(|c| area(c).abs() > 1e-6).collect();
    let paths: Vec<BezPath> = contours.iter().map(|c| to_path(c)).collect();
    let boxes: Vec<Rect> = paths.iter().map(Shape::bounding_box).collect();
    let depth = |i: usize| {
        (0..contours.len()).filter(|&j| j != i && encloses(&paths[j], boxes[j], &contours[i], boxes[i])).count()
    };
    let depths: Vec<usize> = (0..contours.len()).map(depth).collect();
    let flip = |(c, d): (Contour, usize)| if (area(&c) > 0.0) == (d % 2 == 0) { c } else { reversed(&c) };
    contours.into_iter().zip(depths).map(flip).collect()
}

/// Whether `inner` lies inside `outer`, voting with three points spread along `inner` (the
/// contours do not overlap, so only a touching point can vote wrong).
fn encloses(outer: &BezPath, outer_box: Rect, inner: &[PathSeg], inner_box: Rect) -> bool {
    let e = 1e-6;
    let inside_box = inner_box.x0 >= outer_box.x0 - e
        && inner_box.y0 >= outer_box.y0 - e
        && inner_box.x1 <= outer_box.x1 + e
        && inner_box.y1 <= outer_box.y1 + e;
    let n = inner.len();
    let vote = |k: usize| {
        let pos = (k as f64 + 0.5) / 3.0 * n as f64;
        let i = (pos as usize).min(n - 1);
        outer.winding(inner[i].eval((pos - i as f64).clamp(0.0, 1.0))) != 0
    };
    inside_box && n > 0 && (0..3).filter(|&k| vote(k)).count() >= 2
}

/// True when every control point lies on the chord (within [`FLAT_TOLERANCE`]).
fn is_flat(p0: Point, p1: Point, controls: &[Point]) -> bool {
    let d = p1 - p0;
    let len = d.hypot();
    if len < 1e-9 {
        return controls.iter().all(|c| (*c - p0).hypot() < 1e-9);
    }
    controls.iter().all(|c| {
        let v = *c - p0;
        (v.cross(d) / len).abs() <= FLAT_TOLERANCE && (-1e-9..=1.0 + 1e-9).contains(&(v.dot(d) / (len * len)))
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BBox {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl BBox {
    fn union(self, o: BBox) -> BBox {
        BBox { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
}

fn union_all(boxes: &[Option<BBox>]) -> BBox {
    boxes.iter().flatten().copied().reduce(BBox::union).unwrap_or_default()
}

fn clamp16(v: i32) -> i16 {
    v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

// ── TrueType outlines ───────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
struct TtPoint {
    x: i32,
    y: i32,
    on: bool,
}

/// TrueType points for a contour: quadratic splines with integer coordinates, no repeated or
/// redundant points, on-curve points left implicit where they sit exactly midway between two
/// off-curve points. Degenerate contours give no points.
fn tt_contour(c: &[PathSeg]) -> Vec<TtPoint> {
    let mut raw: Vec<(Point, bool)> = Vec::new();
    for seg in c {
        match *seg {
            PathSeg::Line(l) => raw.push((l.p1, true)),
            PathSeg::Quad(q) => {
                if !is_flat(q.p0, q.p2, &[q.p1]) {
                    raw.push((q.p1, false));
                }
                raw.push((q.p2, true));
            }
            PathSeg::Cubic(cubic) => push_cubic(cubic, &mut raw),
        }
    }
    let mut pts: Vec<TtPoint> =
        raw.iter().map(|&(p, on)| TtPoint { x: p.x.round() as i32, y: p.y.round() as i32, on }).collect();
    tidy(&mut pts);
    let mut i = 0;
    while pts.len() > 2 && i < pts.len() {
        let n = pts.len();
        let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        if b.on && !a.on && !c.on && a.x + c.x == 2 * b.x && a.y + c.y == 2 * b.y {
            pts.remove(i);
        } else {
            i += 1;
        }
    }
    if let Some(k) = pts.iter().position(|p| p.on) {
        pts.rotate_left(k);
    }
    let flat = pts.first().is_none_or(|&a| {
        pts.iter().find(|p| (p.x, p.y) != (a.x, a.y)).is_none_or(|b| {
            let (dx, dy) = (i64::from(b.x - a.x), i64::from(b.y - a.y));
            pts.iter().all(|p| i64::from(p.x - a.x) * dy == i64::from(p.y - a.y) * dx)
        })
    });
    if pts.len() < 3 || flat {
        pts.clear();
    }
    pts
}

/// Appends a cubic as a quadratic spline (cu2qu-style, adaptive number of pieces).
fn push_cubic(c: CubicBez, out: &mut Vec<(Point, bool)>) {
    if is_flat(c.p0, c.p3, &[c.p1, c.p2]) {
        return out.push((c.p3, true));
    }
    match c.approx_spline(QUAD_TOLERANCE) {
        Some(spline) if spline.points().len() >= 3 => {
            let p = spline.points();
            for k in 1..p.len() - 1 {
                if k > 1 {
                    out.push((p[k - 1].midpoint(p[k]), true));
                }
                out.push((p[k], false));
            }
            out.push((p[p.len() - 1], true));
        }
        _ => c.to_quads(QUAD_TOLERANCE).for_each(|(_, _, q)| out.extend([(q.p1, false), (q.p2, true)])),
    }
}

/// Drops repeated points and off-curve points lying straight between their on-curve
/// neighbours, until nothing changes.
fn tidy(pts: &mut Vec<TtPoint>) {
    'scan: while pts.len() >= 2 {
        let n = pts.len();
        for i in 0..n {
            let (j, k) = ((i + 1) % n, (i + 2) % n);
            let (a, b, c) = (pts[i], pts[j], pts[k]);
            if (a.x, a.y) == (b.x, b.y) {
                if !a.on && !b.on {
                    pts[i].on = true; // two equal off-curve points: the curve passes there
                }
                pts.remove(if a.on || !b.on { j } else { i });
                continue 'scan;
            }
            if n >= 3 && a.on && !b.on && c.on && between(a, b, c) {
                pts.remove(j);
                continue 'scan;
            }
        }
        break;
    }
}

/// Whether `m` lies on the segment from `a` to `b`.
fn between(a: TtPoint, m: TtPoint, b: TtPoint) -> bool {
    let (dx, dy) = (i64::from(b.x - a.x), i64::from(b.y - a.y));
    let (mx, my) = (i64::from(m.x - a.x), i64::from(m.y - a.y));
    let t = mx * dx + my * dy;
    mx * dy == my * dx && t >= 0 && t <= dx * dx + dy * dy
}

/// Appends a simple glyph to `glyf`; returns its bounding box (None and nothing written for
/// glyphs without contours).
fn encode_simple_glyph(contours: &[Vec<TtPoint>], glyf: &mut Vec<u8>) -> Option<BBox> {
    let all: Vec<TtPoint> = contours.concat();
    let point_box = |p: &TtPoint| BBox { x0: p.x, y0: p.y, x1: p.x, y1: p.y };
    let bbox = all.iter().map(point_box).reduce(BBox::union)?;
    glyf.i16(contours.len() as i16);
    [bbox.x0, bbox.y0, bbox.x1, bbox.y1].iter().for_each(|&v| glyf.i16(v as i16));
    let mut end = 0;
    for c in contours {
        end += c.len();
        glyf.u16((end - 1) as u16);
    }
    glyf.u16(0); // no instructions
    push_points(&all, false, glyf);
    Some(bbox)
}

/// Appends a simple glyph's flags and coordinates (the part after the instructions); `overlap`
/// sets the OVERLAP_SIMPLE flag on the first point.
fn push_points(all: &[TtPoint], overlap: bool, glyf: &mut Vec<u8>) {
    let (mut flags, mut xs, mut ys, mut prev) = (Vec::new(), Vec::new(), Vec::new(), (0, 0));
    for (i, p) in all.iter().enumerate() {
        let mut flag = u8::from(p.on) | if overlap && i == 0 { 0x40 } else { 0 };
        push_delta(p.x - prev.0, &mut flag, 0x02, 0x10, &mut xs);
        push_delta(p.y - prev.1, &mut flag, 0x04, 0x20, &mut ys);
        flags.push(flag);
        prev = (p.x, p.y);
    }
    let mut i = 0;
    while i < flags.len() {
        let run = flags[i..].iter().take(256).take_while(|&&f| f == flags[i]).count();
        if run > 2 {
            glyf.extend([flags[i] | 0x08, (run - 1) as u8]); // repeated flag
            i += run;
        } else {
            glyf.u8(flags[i]);
            i += 1;
        }
    }
    glyf.extend(xs);
    glyf.extend(ys);
}

/// Writes one coordinate delta in the shortest form and sets its flag bits.
fn push_delta(d: i32, flag: &mut u8, short: u8, same_or_positive: u8, out: &mut Vec<u8>) {
    if d == 0 {
        *flag |= same_or_positive;
    } else if d.abs() < 256 {
        *flag |= short | if d > 0 { same_or_positive } else { 0 };
        out.push(d.unsigned_abs() as u8);
    } else {
        out.i16(d as i16);
    }
}

// ── CFF outlines ────────────────────────────────────────────────────────────────────────────

type IPoint = (i32, i32);

enum CffSeg {
    Line(IPoint),
    Curve(IPoint, IPoint, IPoint),
}

/// A contour as integer cubic segments; the closing line is implicit. None when degenerate.
fn cff_contour(c: &[PathSeg]) -> Option<(IPoint, Vec<CffSeg>)> {
    let r = |p: Point| (p.x.round() as i32, p.y.round() as i32);
    let curve = |c: CubicBez| (r(c.p3), (!is_flat(c.p0, c.p3, &[c.p1, c.p2])).then_some((c.p1, c.p2)));
    let start = r(c.first()?.start());
    let (mut cur, mut segs) = (start, Vec::new());
    for seg in c {
        let (end, controls) = match *seg {
            PathSeg::Line(l) => (r(l.p1), None),
            PathSeg::Quad(q) => curve(q.raise()),
            PathSeg::Cubic(cubic) => curve(cubic),
        };
        match controls {
            Some((a, b)) if (r(a), r(b), end) != (cur, cur, cur) => segs.push(CffSeg::Curve(r(a), r(b), end)),
            _ if end != cur => segs.push(CffSeg::Line(end)),
            _ => continue,
        }
        cur = end;
    }
    if matches!(segs.last(), Some(CffSeg::Line(p)) if *p == start) {
        segs.pop();
    }
    (!segs.is_empty() && int_path(start, &segs).area().abs() > 1e-6).then_some((start, segs))
}

fn int_path(start: IPoint, segs: &[CffSeg]) -> BezPath {
    let p = |q: IPoint| Point::new(f64::from(q.0), f64::from(q.1));
    let mut path = BezPath::new();
    path.move_to(p(start));
    for s in segs {
        match *s {
            CffSeg::Line(e) => path.line_to(p(e)),
            CffSeg::Curve(a, b, e) => path.curve_to(p(a), p(b), p(e)),
        }
    }
    path.close_path();
    path
}

/// A Type 2 charstring (width first when given) and the glyph's bounding box.
fn charstring(contours: &[Contour], mut width: Option<i32>) -> Result<(Vec<u8>, Option<BBox>), String> {
    let (mut out, mut cur, mut bbox) = (Vec::new(), (0, 0), None::<BBox>);
    for (start, segs) in contours.iter().filter_map(|c| cff_contour(c)) {
        let b = int_path(start, &segs).bounding_box();
        let b = BBox { x0: b.x0.floor() as i32, y0: b.y0.floor() as i32, x1: b.x1.ceil() as i32, y1: b.y1.ceil() as i32 };
        bbox = Some(bbox.map_or(b, |a| a.union(b)));
        let mut args: Vec<i32> = width.take().into_iter().collect();
        args.extend([start.0 - cur.0, start.1 - cur.1]);
        emit(&mut out, &args, 21)?; // rmoveto
        cur = start;
        for run in segs.chunk_by(|a, b| matches!(a, CffSeg::Line(_)) == matches!(b, CffSeg::Line(_))) {
            let line = matches!(run[0], CffSeg::Line(_));
            for part in run.chunks(if line { 24 } else { 8 }) {
                let mut args = Vec::new(); // at most 48 arguments
                for seg in part {
                    match *seg {
                        CffSeg::Line(e) => args.extend([e.0 - cur.0, e.1 - cur.1]),
                        CffSeg::Curve(a, b, e) => {
                            args.extend([a.0 - cur.0, a.1 - cur.1, b.0 - a.0, b.1 - a.1, e.0 - b.0, e.1 - b.1]);
                        }
                    }
                    cur = match *seg {
                        CffSeg::Line(e) | CffSeg::Curve(_, _, e) => e,
                    };
                }
                emit(&mut out, &args, if line { 5 } else { 8 })?; // rlineto / rrcurveto
            }
        }
    }
    emit(&mut out, &width.into_iter().collect::<Vec<_>>(), 14)?; // endchar
    Ok((out, bbox))
}

fn emit(out: &mut Vec<u8>, args: &[i32], op: u8) -> Result<(), String> {
    for &v in args {
        match v {
            -107..=107 => out.push((v + 139) as u8),
            108..=1131 => out.extend([((v - 108) / 256 + 247) as u8, ((v - 108) % 256) as u8]),
            -1131..=-108 => out.extend([((-v - 108) / 256 + 251) as u8, ((-v - 108) % 256) as u8]),
            -32768..=32767 => {
                out.push(28);
                out.i16(v as i16);
            }
            _ => return Err(format!("El valor {v} no cabe en un trazado CFF.")),
        }
    }
    out.push(op);
    Ok(())
}

/// defaultWidthX (the most common advance) and nominalWidthX (the middle of the others).
fn cff_widths(advances: &[u16]) -> (i32, i32) {
    let mut counts: HashMap<u16, usize> = HashMap::new();
    advances.iter().for_each(|&a| *counts.entry(a).or_default() += 1);
    let default = counts.iter().max_by_key(|&(&a, &n)| (n, std::cmp::Reverse(a))).map_or(0, |(&a, _)| a);
    let others = advances.iter().filter(|&&a| a != default).map(|&a| i32::from(a));
    let nominal = others.clone().min().zip(others.max()).map_or(0, |(lo, hi)| (lo + hi) / 2);
    (i32::from(default), nominal)
}

/// SIDs for CFF strings: standard strings first, then the font's own.
struct CffStrings {
    standard: HashMap<&'static str, u16>,
    custom: Vec<Vec<u8>>,
    ids: HashMap<String, u16>,
}

impl CffStrings {
    fn sid(&mut self, s: &str) -> Result<u16, String> {
        if let Some(&id) = self.standard.get(s).or_else(|| self.ids.get(s)) {
            return Ok(id);
        }
        let id = u16::try_from(391 + self.custom.len()).ok().filter(|&id| id <= 64999);
        let id = id.ok_or("Hay demasiados nombres de glifo para una fuente CFF.")?;
        self.custom.push(s.as_bytes().to_vec());
        self.ids.insert(s.to_string(), id);
        Ok(id)
    }
}

/// The `CFF ` table: header, Name, Top DICT, String and Global Subr INDEXes, charset (format 0),
/// CharStrings and the Private DICT.
fn cff_table(p: &Prepared, charstrings: &[Vec<u8>], bbox: BBox, default_width: i32, nominal_width: i32) -> Result<Vec<u8>, String> {
    let info = &p.info;
    let standard = CFF_STD_STRINGS.split_whitespace().zip(0..).collect();
    let mut strings = CffStrings { standard, custom: Vec::new(), ids: HashMap::new() };
    let version = strings.sid(&cff_ascii(&info.version))?;
    let notice = match cff_ascii(info.copyright.trim()) {
        s if s.is_empty() => None,
        s => Some(strings.sid(&s)?),
    };
    let full = strings.sid(&cff_ascii(&p.style.full))?;
    let family = strings.sid(&cff_ascii(&info.family))?;
    let weight = strings.sid(weight_name(info.weight))?;
    let mut charset = vec![0u8]; // format 0: one SID per glyph after .notdef
    for name in &p.names[1..] {
        charset.u16(strings.sid(name)?);
    }
    let mut private = Vec::new();
    for (v, op) in [(default_width, 20), (nominal_width, 21)] {
        dict_int(&mut private, v);
        private.push(op);
    }

    let top = |charset_at: usize, charstrings_at: usize, private_at: usize| {
        let mut d = Vec::new();
        for (sid, op) in [(Some(version), 0), (notice, 1), (Some(full), 2), (Some(family), 3), (Some(weight), 4)] {
            if let Some(sid) = sid {
                dict_int(&mut d, i32::from(sid));
                d.push(op);
            }
        }
        if info.italic_angle != 0.0 {
            dict_real(&mut d, &info.italic_angle.to_string());
            d.extend([12, 2]);
        }
        for (v, op) in [(info.underline_position, 3), (info.underline_thickness, 4)] {
            dict_int(&mut d, v.into());
            d.extend([12, op]);
        }
        if info.upm != 1000 {
            let scale = (1.0 / f64::from(info.upm)).to_string();
            [scale.as_str(), "0", "0", scale.as_str(), "0", "0"].iter().for_each(|v| dict_real(&mut d, v));
            d.extend([12, 7]); // FontMatrix
        }
        [bbox.x0, bbox.y0, bbox.x1, bbox.y1].iter().for_each(|&v| dict_int(&mut d, v));
        d.push(5);
        // Offsets as five-byte integers, so the DICT keeps its size once they are known.
        for (values, op) in [(vec![charset_at], 15), (vec![charstrings_at], 17), (vec![private.len(), private_at], 18)] {
            for v in values {
                d.push(29);
                d.u32(v as u32);
            }
            d.push(op);
        }
        d
    };

    let names = cff_index(&[p.style.postscript.as_bytes()]);
    let string_index = cff_index(&strings.custom);
    let global_subrs = cff_index::<&[u8]>(&[]);
    let charstring_index = cff_index(charstrings);
    let charset_at = 4 + names.len() + cff_index(&[top(0, 0, 0)]).len() + string_index.len() + global_subrs.len();
    let charstrings_at = charset_at + charset.len();
    let top_index = cff_index(&[top(charset_at, charstrings_at, charstrings_at + charstring_index.len())]);
    let mut out = vec![1, 0, 4, 4]; // version 1.0, header size, offset size
    for part in [names, top_index, string_index, global_subrs, charset, charstring_index, private] {
        out.extend(part);
    }
    Ok(out)
}

fn cff_index<T: AsRef<[u8]>>(items: &[T]) -> Vec<u8> {
    let mut t = Vec::new();
    t.u16(items.len() as u16);
    if items.is_empty() {
        return t;
    }
    let last = 1 + items.iter().map(|i| i.as_ref().len()).sum::<usize>();
    let size = match last {
        0..=0xFF => 1,
        0x100..=0xFFFF => 2,
        0x1_0000..=0xFF_FFFF => 3,
        _ => 4,
    };
    t.u8(size as u8);
    let mut at = 1usize;
    t.extend_from_slice(&(at as u32).to_be_bytes()[4 - size..]);
    for i in items {
        at += i.as_ref().len();
        t.extend_from_slice(&(at as u32).to_be_bytes()[4 - size..]);
    }
    items.iter().for_each(|i| t.extend_from_slice(i.as_ref()));
    t
}

fn dict_int(d: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => d.push((v + 139) as u8),
        108..=1131 => d.extend([((v - 108) / 256 + 247) as u8, ((v - 108) % 256) as u8]),
        -1131..=-108 => d.extend([((-v - 108) / 256 + 251) as u8, ((-v - 108) % 256) as u8]),
        -32768..=32767 => {
            d.push(28);
            d.i16(v as i16);
        }
        _ => {
            d.push(29);
            d.u32(v as u32);
        }
    }
}

/// A real number written from its decimal text (digits, '.', '-').
fn dict_real(d: &mut Vec<u8>, text: &str) {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'.' => Some(0xA),
        b'-' => Some(0xE),
        _ => None,
    };
    let mut nibbles: Vec<u8> = text.bytes().filter_map(digit).collect();
    nibbles.push(0xF);
    if nibbles.len() % 2 == 1 {
        nibbles.push(0xF);
    }
    d.push(30);
    d.extend(nibbles.chunks(2).map(|p| (p[0] << 4) | p[1]));
}

// ── Shared tables ───────────────────────────────────────────────────────────────────────────

enum Outlines {
    Glyf { glyf: Vec<u8>, loca: Vec<u8>, long: bool, max_points: u16, max_contours: u16, names: bool },
    Cff(Vec<u8>),
}

fn build_font(p: &Prepared, boxes: &[Option<BBox>], outlines: Outlines) -> Result<Vec<u8>, String> {
    let font_box = union_all(boxes);
    let count = p.names.len() as u16;
    let (hmtx, long_metrics) = hmtx_table(p, boxes);
    let head = head_table(p, font_box, matches!(outlines, Outlines::Glyf { long: true, .. }));
    let (hhea, os2, cmap, name) = (hhea_table(p, boxes, long_metrics), os2_table(p, font_box), cmap_table(&p.cmap), name_table(p)?);
    let mut maxp = Vec::new();
    let (flavor, mut tables) = match outlines {
        Outlines::Glyf { glyf, loca, max_points, max_contours, names, .. } => {
            maxp.u32(0x0001_0000);
            for v in [count, max_points, max_contours, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
                maxp.u16(v); // no composites, no instructions; maxZones 2
            }
            let post = post_table(p, names);
            let tables = vec![
                (*b"head", head), (*b"hhea", hhea), (*b"maxp", maxp), (*b"OS/2", os2), (*b"hmtx", hmtx),
                (*b"cmap", cmap), (*b"loca", loca), (*b"glyf", glyf), (*b"name", name), (*b"post", post),
            ];
            (0x0001_0000, tables)
        }
        Outlines::Cff(cff) => {
            maxp.u32(0x0000_5000);
            maxp.u16(count);
            let post = post_table(p, false);
            let tables = vec![
                (*b"head", head), (*b"hhea", hhea), (*b"maxp", maxp), (*b"OS/2", os2), (*b"name", name),
                (*b"cmap", cmap), (*b"post", post), (*b"CFF ", cff), (*b"hmtx", hmtx),
            ];
            (u32::from_be_bytes(*b"OTTO"), tables)
        }
    };
    tables.extend(kern_table(&p.kerning).map(|t| (*b"kern", t)));
    tables.extend(gpos_table(&p.kerning).map(|t| (*b"GPOS", t)));
    tables.extend(gsub_table(&p.ligatures).map(|t| (*b"GSUB", t)));
    Ok(assemble(flavor, &tables))
}

/// The sfnt: directory sorted by tag, tables 4-byte aligned, checksums and checkSumAdjustment.
fn assemble(flavor: u32, tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let n = tables.len();
    let mut out = Vec::new();
    out.u32(flavor);
    let (range, selector, shift) = search_params(n, 16);
    [n as u16, range, selector, shift].iter().for_each(|&v| out.u16(v));
    let mut at = 12 + 16 * n;
    let mut records: Vec<([u8; 4], u32, usize, usize)> = Vec::with_capacity(n);
    for (tag, data) in tables {
        records.push((*tag, checksum(data), at, data.len()));
        at += pad4(data.len());
    }
    records.sort_by_key(|r| r.0);
    for r in &records {
        out.tag(&r.0);
        [r.1, r.2 as u32, r.3 as u32].iter().for_each(|&v| out.u32(v));
    }
    for (_, data) in tables {
        out.extend_from_slice(data);
        out.pad4();
    }
    if let Some(head) = records.iter().find(|r| &r.0 == b"head" && r.3 >= 12) {
        let adjust = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[head.2 + 8..head.2 + 12].copy_from_slice(&adjust.to_be_bytes());
    }
    out
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, c| {
        let mut word = [0u8; 4];
        word[..c.len()].copy_from_slice(c);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

fn pad4(n: usize) -> usize {
    (n + 3) & !3
}

/// searchRange, entrySelector and rangeShift for `n` entries of `unit` bytes.
fn search_params(n: usize, unit: usize) -> (u16, u16, u16) {
    let log = n.checked_ilog2().unwrap_or(0);
    let pow = if n == 0 { 0 } else { 1usize << log };
    ((pow * unit) as u16, log as u16, ((n - pow) * unit) as u16)
}

fn head_table(p: &Prepared, b: BBox, long_loca: bool) -> Vec<u8> {
    let num: String = p.info.version.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let num = num.match_indices('.').nth(1).map_or(num.as_str(), |(i, _)| &num[..i]);
    let revision = num.parse::<f64>().unwrap_or(1.0).clamp(0.0, 32767.0);
    let since_1970 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let now = since_1970 as i64 + 2_082_844_800; // LONGDATETIME counts from 1904
    let mut t = Vec::with_capacity(54);
    // version 1.0, fontRevision, checkSumAdjustment (set by assemble), magic number
    [0x0001_0000, (revision * 65536.0).round() as u32, 0, 0x5F0F_3CF5].iter().for_each(|&v| t.u32(v));
    t.u16(0b11); // baseline at y = 0, left sidebearing at x = 0
    t.u16(p.info.upm);
    t.extend_from_slice(&now.to_be_bytes()); // created
    t.extend_from_slice(&now.to_be_bytes()); // modified
    [b.x0, b.y0, b.x1, b.y1].iter().for_each(|&v| t.i16(clamp16(v)));
    t.u16(u16::from(p.style.bold) | (u16::from(p.style.italic) << 1)); // macStyle
    // lowestRecPPEM, fontDirectionHint, indexToLocFormat, glyphDataFormat
    [8, 2, i16::from(long_loca), 0].iter().for_each(|&v| t.i16(v));
    t
}

/// `hmtx` (trailing equal advances share one entry) and its numberOfHMetrics.
fn hmtx_table(p: &Prepared, boxes: &[Option<BBox>]) -> (Vec<u8>, u16) {
    let adv = &p.advances;
    let mut long = adv.len();
    while long > 1 && adv[long - 2] == adv[long - 1] {
        long -= 1;
    }
    let mut t = Vec::new();
    for (i, b) in boxes.iter().enumerate() {
        if i < long {
            t.u16(adv[i]);
        }
        t.i16(clamp16(b.map_or(0, |b| b.x0)));
    }
    (t, long as u16)
}

fn hhea_table(p: &Prepared, boxes: &[Option<BBox>], long_metrics: u16) -> Vec<u8> {
    let i = &p.info;
    let inked: Vec<(BBox, i32)> = boxes.iter().zip(&p.advances).filter_map(|(b, &a)| Some(((*b)?, i32::from(a)))).collect();
    let min_lsb = inked.iter().map(|(b, _)| b.x0).min().unwrap_or(0);
    let min_rsb = inked.iter().map(|(b, a)| a - b.x1).min().unwrap_or(0);
    let max_extent = inked.iter().map(|(b, _)| b.x1).max().unwrap_or(0);
    let slope = -f64::from(i.italic_angle).to_radians().tan() * f64::from(i.upm);
    let (rise, run) = if i.italic_angle == 0.0 { (1, 0) } else { (i.upm as i16, clamp16(slope.round() as i32)) };
    let mut t = Vec::with_capacity(36);
    t.u32(0x0001_0000);
    [i.ascender, i.descender, i.line_gap].iter().for_each(|&v| t.i16(v));
    t.u16(p.advances.iter().copied().max().unwrap_or(0));
    // minLeftSideBearing, minRightSideBearing, xMaxExtent, caret slope, caretOffset, reserved ×4,
    // metricDataFormat
    let fields = [clamp16(min_lsb), clamp16(min_rsb), clamp16(max_extent), rise, run, 0, 0, 0, 0, 0, 0];
    fields.iter().for_each(|&v| t.i16(v));
    t.u16(long_metrics);
    t
}

fn os2_table(p: &Prepared, font_box: BBox) -> Vec<u8> {
    let (i, s) = (&p.info, &p.style);
    let em = f64::from(i.upm);
    let r = |v: f64| clamp16(v.round() as i32);
    let inked: Vec<u64> = p.advances.iter().filter(|&&a| a > 0).map(|&a| u64::from(a)).collect();
    let average = inked.iter().sum::<u64>().checked_div(inked.len() as u64).unwrap_or(0);
    let slant = (-f64::from(i.italic_angle)).to_radians().tan();
    let (sub_y, sup_y) = (em * 0.075, em * 0.35);
    let cps: Vec<u32> = p.cmap.iter().map(|m| m.0).collect();
    // ITALIC, BOLD, REGULAR, USE_TYPO_METRICS, OBLIQUE
    let selection = u16::from(s.italic) | u16::from(s.bold) << 5 | u16::from(!s.italic && !s.bold) << 6 | 1 << 7
        | u16::from(s.oblique) << 9;
    let kern_context = (!p.kerning.is_empty()).then_some(2);
    let max_context = p.ligatures.iter().map(|l| l.0.len()).chain(kern_context).max().unwrap_or(0);

    let mut t = Vec::with_capacity(96);
    t.u16(4); // version
    t.i16(clamp16(average as i32));
    [i.weight, i.width, 0].iter().for_each(|&v| t.u16(v)); // fsType 0: installable
    // Subscript and superscript sizes and offsets, strikeout size and position, sFamilyClass.
    let strikeout = (f64::from(i.x_height) + f64::from(i.underline_thickness)) / 2.0;
    let fields = [em * 0.65, em * 0.6, -slant * sub_y, sub_y, em * 0.65, em * 0.6, slant * sup_y, sup_y];
    fields.iter().for_each(|&v| t.i16(r(v)));
    [i.underline_thickness, r(strikeout), 0].iter().for_each(|&v| t.i16(v));
    t.extend_from_slice(&[0; 10]); // PANOSE: any
    unicode_ranges(&cps).iter().for_each(|&v| t.u32(v));
    t.tag(b"NONE");
    let first_last = [cps.first(), cps.last()].map(|c| c.map_or(0, |&c| c.min(0xFFFF) as u16));
    [selection, first_last[0], first_last[1]].iter().for_each(|&v| t.u16(v));
    [i.ascender, i.descender, i.line_gap].iter().for_each(|&v| t.i16(v));
    t.u16(font_box.y1.max(i32::from(i.ascender)).clamp(0, 0xFFFF) as u16); // usWinAscent
    t.u16((-font_box.y0).max(-i32::from(i.descender)).clamp(0, 0xFFFF) as u16); // usWinDescent
    let pages = code_pages(&cps);
    [pages as u32, (pages >> 32) as u32].iter().for_each(|&v| t.u32(v));
    [i.x_height, i.cap_height].iter().for_each(|&v| t.i16(v));
    [0, 0x20, max_context.min(0xFFFF) as u16].iter().for_each(|&v| t.u16(v)); // default and break chars
    t
}

/// ulUnicodeRange1–4 from the mapped code points.
fn unicode_ranges(cps: &[u32]) -> [u32; 4] {
    let mut bits = [0u32; 4];
    for &cp in cps {
        let i = UNICODE_RANGES.partition_point(|r| r.0 <= cp);
        let range = i.checked_sub(1).and_then(|i| UNICODE_RANGES.get(i)).filter(|r| cp <= r.1);
        for bit in range.map(|r| r.2).into_iter().chain((cp > 0xFFFF).then_some(57)) {
            bits[usize::from(bit / 32)] |= 1 << (bit % 32);
        }
    }
    bits
}

/// ulCodePageRange1–2: a code page is claimed when its telltale character is present (Latin
/// pages also need all of printable ASCII); Latin 1 when none is.
fn code_pages(cps: &[u32]) -> u64 {
    const PAGES: [(u32, bool, u32); 16] = [
        (0, true, 0xDE), (1, true, 0x13D), (2, false, 0x411), (3, false, 0x386), (4, true, 0x130),
        (5, false, 0x5D0), (6, false, 0x631), (7, true, 0x157), (8, true, 0x20AB), (16, false, 0xE45),
        (17, false, 0x30A8), (18, false, 0x3105), (19, false, 0x3131), (20, false, 0x592E),
        (21, false, 0xACF4), (29, true, 0x2211),
    ];
    let has = |c: u32| cps.binary_search(&c).is_ok();
    let ascii = (0x20..0x7F).all(has);
    let bits = PAGES.iter().filter(|&&(_, latin, c)| has(c) && (ascii || !latin)).fold(0u64, |b, p| b | 1 << p.0);
    if bits == 0 { 1 } else { bits }
}

fn cmap_table(map: &[(u32, u16)]) -> Vec<u8> {
    let bmp: Vec<(u32, u16)> = map.iter().copied().filter(|m| m.0 < 0xFFFF).collect();
    let (format4, complete) = cmap_format4(&bmp);
    let format12 = (!complete || map.iter().any(|m| m.0 > 0xFFFF)).then(|| cmap_format12(map));
    let count: u16 = if format12.is_some() { 4 } else { 2 };
    let (at4, at12) = (4 + 8 * u32::from(count), 4 + 8 * u32::from(count) + format4.len() as u32);
    let mut records = vec![(0, 3, at4), (3, 1, at4)];
    if format12.is_some() {
        records.extend([(0, 4, at12), (3, 10, at12)]);
    }
    records.sort_unstable();
    let mut t = Vec::new();
    t.u16(0);
    t.u16(count);
    for (platform, encoding, at) in records {
        t.u16(platform);
        t.u16(encoding);
        t.u32(at);
    }
    t.extend(format4);
    t.extend(format12.unwrap_or_default());
    t
}

/// Runs of consecutive code points mapped to consecutive glyphs: (first code point, last, glyph).
fn cmap_runs(map: &[(u32, u16)]) -> Vec<(u32, u32, u16)> {
    let mut runs: Vec<(u32, u32, u16)> = Vec::new();
    for &(c, g) in map {
        match runs.last_mut() {
            Some(r) if r.1 + 1 == c && u32::from(r.2) + (c - r.0) == u32::from(g) => r.1 = c,
            _ => runs.push((c, c, g)),
        }
    }
    runs
}

/// Format 4 for BMP mappings (one idDelta segment per run); false when not every run fits.
fn cmap_format4(map: &[(u32, u16)]) -> (Vec<u8>, bool) {
    let mut runs = cmap_runs(map);
    let complete = runs.len() < 8000; // the subtable's 16-bit length caps it at about 8190
    runs.truncate(7999);
    runs.push((0xFFFF, 0xFFFF, 1));
    let n = runs.len();
    let (range, selector, shift) = search_params(n, 2);
    let mut t = Vec::new();
    [4, (16 + 8 * n) as u16, 0, (2 * n) as u16, range, selector, shift].iter().for_each(|&v| t.u16(v));
    runs.iter().for_each(|r| t.u16(r.1 as u16));
    t.u16(0); // reservedPad
    runs.iter().for_each(|r| t.u16(r.0 as u16));
    runs.iter().for_each(|r| t.u16(u32::from(r.2).wrapping_sub(r.0) as u16)); // idDelta
    runs.iter().for_each(|_| t.u16(0)); // idRangeOffset
    (t, complete)
}

fn cmap_format12(map: &[(u32, u16)]) -> Vec<u8> {
    let runs = cmap_runs(map);
    let mut t = Vec::new();
    t.u16(12);
    t.u16(0);
    [(16 + 12 * runs.len()) as u32, 0, runs.len() as u32].iter().for_each(|&v| t.u32(v));
    for (start, end, glyph) in runs {
        [start, end, u32::from(glyph)].iter().for_each(|&v| t.u32(v));
    }
    t
}

/// `name`: Windows (UTF-16BE) records, plus Mac Roman ones for text Mac Roman can hold.
fn name_table(p: &Prepared) -> Result<Vec<u8>, String> {
    let (i, s) = (&p.info, &p.style);
    let unique = format!("{};NONE;{}", i.version, s.postscript);
    let version = format!("Version {}", i.version);
    let entries: [(u16, &str); 12] = [
        (0, &i.copyright), (1, &s.family), (2, s.subfamily), (3, &unique), (4, &s.full), (5, &version),
        (6, &s.postscript), (9, &i.designer), (10, &i.description), (13, &i.license), (16, &i.family), (17, &i.style),
    ];
    let mut records: Vec<(u16, u16, u16, u16, Vec<u8>)> = Vec::new();
    for (id, text) in entries.iter().map(|(id, text)| (*id, text.trim())).filter(|e| !e.1.is_empty()) {
        if let Some(mac) = to_mac_roman(text) {
            records.push((1, 0, 0, id, mac));
        }
        records.push((3, 1, 0x409, id, text.encode_utf16().flat_map(u16::to_be_bytes).collect()));
    }
    records.sort_by_key(|r| (r.0, r.1, r.2, r.3));
    let mut t = Vec::new();
    [0, records.len() as u16, (6 + 12 * records.len()) as u16].iter().for_each(|&v| t.u16(v));
    let (mut storage, mut placed) = (Vec::new(), HashMap::new());
    for (platform, encoding, language, id, bytes) in &records {
        let at = *placed.entry(bytes.as_slice()).or_insert_with(|| {
            storage.extend_from_slice(bytes);
            storage.len() - bytes.len()
        });
        let (Ok(len), Ok(at)) = (u16::try_from(bytes.len()), u16::try_from(at)) else {
            return Err("Los nombres y textos de la fuente son demasiado largos.".into());
        };
        [*platform, *encoding, *language, *id, len, at].iter().for_each(|&v| t.u16(v));
    }
    t.extend(storage);
    Ok(t)
}

fn to_mac_roman(text: &str) -> Option<Vec<u8>> {
    let byte = |c: char| match c {
        '\0'..='\x7F' => Some(c as u8),
        _ => MAC_ROMAN.iter().position(|&m| u32::from(m) == c as u32).map(|i| 0x80 + i as u8),
    };
    text.chars().map(byte).collect()
}

fn from_mac_roman(bytes: &[u8]) -> String {
    let char_of = |b: u8| match b {
        0..=0x7F => char::from(b),
        _ => char::from_u32(u32::from(MAC_ROMAN[usize::from(b - 0x80)])).unwrap_or('?'),
    };
    bytes.iter().map(|&b| char_of(b)).collect()
}

/// `post`: version 2.0 with glyph names (TrueType) or 3.0 without (CFF, or too many names).
fn post_table(p: &Prepared, with_names: bool) -> Vec<u8> {
    let standard: HashMap<&str, u16> = MAC_GLYPH_NAMES.split_whitespace().zip(0..).collect();
    let custom = p.names.iter().filter(|n| !standard.contains_key(n.as_str())).count();
    let with_names = with_names && 258 + custom <= 0xFFFF;
    let mut t = Vec::new();
    t.u32(if with_names { 0x0002_0000 } else { 0x0003_0000 });
    t.u32((f64::from(p.info.italic_angle) * 65536.0).round() as i32 as u32);
    t.i16(p.info.underline_position);
    t.i16(p.info.underline_thickness);
    t.extend_from_slice(&[0; 20]); // isFixedPitch and the Type 42/Type 1 memory hints
    if with_names {
        t.u16(p.names.len() as u16);
        let mut extra: Vec<&str> = Vec::new();
        for name in &p.names {
            let index = standard.get(name.as_str()).copied().unwrap_or_else(|| {
                extra.push(name);
                (257 + extra.len()) as u16
            });
            t.u16(index);
        }
        for name in extra {
            t.u8(name.len() as u8);
            t.extend_from_slice(name.as_bytes());
        }
    }
    t
}

/// `kern` version 0 with one format 0 subtable (at most 10920 pairs fit one subtable).
fn kern_table(pairs: &[(u16, u16, i16)]) -> Option<Vec<u8>> {
    let pairs = &pairs[..pairs.len().min((0xFFFF - 14) / 6)];
    let (range, selector, shift) = search_params(pairs.len(), 6);
    let mut t = Vec::new();
    // version, nTables; subtable version, length, coverage (horizontal, format 0); search fields
    let header = [0, 1, 0, (14 + 6 * pairs.len()) as u16, 1, pairs.len() as u16, range, selector, shift];
    header.iter().for_each(|&v| t.u16(v));
    for &(l, r, v) in pairs {
        t.u16(l);
        t.u16(r);
        t.i16(v);
    }
    (!pairs.is_empty()).then_some(t)
}

// ── Layout tables ───────────────────────────────────────────────────────────────────────────

/// GPOS with a `kern` feature: one PairPos format 1 lookup (split into subtables as needed).
fn gpos_table(pairs: &[(u16, u16, i16)]) -> Option<Vec<u8>> {
    let groups: Vec<(u16, Vec<(u16, i16)>)> = pairs
        .chunk_by(|a, b| a.0 == b.0)
        .map(|run| (run[0].0, run.iter().map(|&(_, r, v)| (r, v)).collect()))
        .collect();
    let subtables = split_groups(&groups, |g| 2 + 4 * g.1.len(), pair_pos);
    (!subtables.is_empty()).then(|| layout_table(b"kern", 2, 9, subtables))
}

/// GSUB with a `liga` feature: one LigatureSubst lookup, longest ligatures first.
fn gsub_table(ligatures: &[(Vec<u16>, u16)]) -> Option<Vec<u8>> {
    let mut by_first: BTreeMap<u16, Vec<(Vec<u16>, u16)>> = BTreeMap::new();
    for (comps, lig) in ligatures {
        if let Some((&first, rest)) = comps.split_first() {
            by_first.entry(first).or_default().push((rest.to_vec(), *lig));
        }
    }
    let mut groups: Vec<(u16, Vec<(Vec<u16>, u16)>)> = by_first.into_iter().collect();
    groups.iter_mut().for_each(|g| g.1.sort_by(|a, b| b.0.len().cmp(&a.0.len())));
    let subtables = split_groups(&groups, lig_set_size, lig_subst);
    (!subtables.is_empty()).then(|| layout_table(b"liga", 4, 7, subtables))
}

/// Builds subtables from per-first-glyph groups, starting a new subtable before any group's data
/// would begin beyond a 16-bit offset.
fn split_groups<G>(groups: &[G], size: impl Fn(&G) -> usize, build: impl Fn(&[G]) -> Vec<u8>) -> Vec<Vec<u8>> {
    let (mut out, mut start) = (Vec::new(), 0);
    while start < groups.len() {
        let (mut end, mut before) = (start, 0);
        // Header, offsets and coverage take at most 14 + 4 bytes per group.
        while end < groups.len() && (end == start || 14 + 4 * (end - start + 1) + before <= 0xFFFF) {
            before += size(&groups[end]);
            end += 1;
        }
        out.push(build(&groups[start..end]));
        start = end;
    }
    out
}

fn pair_pos(groups: &[(u16, Vec<(u16, i16)>)]) -> Vec<u8> {
    let coverage = coverage_table(groups.iter().map(|g| g.0));
    let mut at = 10 + 2 * groups.len();
    let mut t = Vec::new();
    // format 1, coverage, valueFormat1 = XAdvance, valueFormat2 = none, pair set count
    [1, at as u16, 0x0004, 0, groups.len() as u16].iter().for_each(|&v| t.u16(v));
    at += coverage.len();
    for g in groups {
        t.u16(at as u16);
        at += 2 + 4 * g.1.len();
    }
    t.extend(coverage);
    for g in groups {
        t.u16(g.1.len() as u16);
        for &(second, v) in &g.1 {
            t.u16(second);
            t.i16(v);
        }
    }
    t
}

fn lig_set_size(g: &(u16, Vec<(Vec<u16>, u16)>)) -> usize {
    2 + g.1.iter().map(|l| 6 + 2 * l.0.len()).sum::<usize>()
}

fn lig_subst(groups: &[(u16, Vec<(Vec<u16>, u16)>)]) -> Vec<u8> {
    let coverage = coverage_table(groups.iter().map(|g| g.0));
    let mut at = 6 + 2 * groups.len();
    let mut t = Vec::new();
    [1, at as u16, groups.len() as u16].iter().for_each(|&v| t.u16(v));
    at += coverage.len();
    for g in groups {
        t.u16(at as u16);
        at += lig_set_size(g);
    }
    t.extend(coverage);
    for (_, ligs) in groups {
        t.u16(ligs.len() as u16);
        let mut lig_at = 2 + 2 * ligs.len();
        for (rest, _) in ligs {
            t.u16(lig_at as u16);
            lig_at += 4 + 2 * rest.len();
        }
        for (rest, glyph) in ligs {
            [*glyph, (rest.len() + 1) as u16].iter().chain(rest).for_each(|&v| t.u16(v));
        }
    }
    t
}

/// Coverage format 1 for sorted glyph ids.
fn coverage_table(glyphs: impl ExactSizeIterator<Item = u16>) -> Vec<u8> {
    let mut t = Vec::new();
    t.u16(1);
    t.u16(glyphs.len() as u16);
    glyphs.for_each(|g| t.u16(g));
    t
}

/// A GSUB/GPOS table with one feature for the DFLT and latn scripts and one lookup of `kind`;
/// subtables go through Extension lookups (`extension`) when 16-bit offsets would overflow.
fn layout_table(feature: &[u8; 4], kind: u16, extension: u16, subtables: Vec<Vec<u8>>) -> Vec<u8> {
    let mut t = Vec::new();
    [1, 0, 10, 48, 62].iter().for_each(|&v| t.u16(v)); // version 1.0, ScriptList, FeatureList, LookupList
    t.u16(2);
    for (tag, at) in [(b"DFLT", 14), (b"latn", 26)] {
        t.tag(tag);
        t.u16(at);
    }
    for _ in 0..2 {
        // Script: default LangSys at 4, no others; LangSys: no reordering, no required feature, feature 0.
        [4, 0, 0, 0xFFFF, 1, 0].iter().for_each(|&v| t.u16(v));
    }
    t.u16(1);
    t.tag(feature);
    [8, 0, 1, 0, 1, 4].iter().for_each(|&v| t.u16(v)); // Feature at 8 using lookup 0; one lookup at 4
    let n = subtables.len();
    let head = 6 + 2 * n;
    let direct = head + subtables[..n.saturating_sub(1)].iter().map(Vec::len).sum::<usize>() <= 0xFFFF;
    [if direct { kind } else { extension }, 0, n as u16].iter().for_each(|&v| t.u16(v));
    let mut at = if direct { head } else { head + 8 * n };
    if direct {
        for s in &subtables {
            t.u16(at as u16);
            at += s.len();
        }
    } else {
        (0..n).for_each(|k| t.u16((head + 8 * k) as u16));
        for (k, s) in subtables.iter().enumerate() {
            [1, kind].iter().for_each(|&v| t.u16(v));
            t.u32((at - (head + 8 * k)) as u32);
            at += s.len();
        }
    }
    subtables.into_iter().for_each(|s| t.extend(s));
    t
}

// ── Reading ─────────────────────────────────────────────────────────────────────────────────

/// Collects ttf-parser outlines into a [`BezPath`] (ignoring drawing before the first move).
struct PathSink(BezPath);

impl PathSink {
    fn push(&mut self, el: PathEl) {
        if !self.0.elements().is_empty() {
            self.0.push(el);
        }
    }
}

impl ttf_parser::OutlineBuilder for PathSink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(pt(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(PathEl::LineTo(pt(x, y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.push(PathEl::QuadTo(pt(x1, y1), pt(x, y)));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.push(PathEl::CurveTo(pt(x1, y1), pt(x2, y2), pt(x, y)));
    }
    fn close(&mut self) {
        self.push(PathEl::ClosePath);
    }
}

fn pt(x: f32, y: f32) -> Point {
    Point::new(f64::from(x), f64::from(y))
}

/// A name string, preferring Windows English, then Unicode, other Windows, Mac Roman.
fn read_name(face: &Face, id: u16) -> Option<String> {
    let mut best: Option<(u8, String)> = None;
    for record in face.names().into_iter().filter(|r| r.name_id == id) {
        let rank = match record.platform_id {
            PlatformId::Windows if record.language_id == 0x409 => 0,
            PlatformId::Unicode => 1,
            PlatformId::Windows => 2,
            PlatformId::Macintosh if record.encoding_id == 0 && record.language_id == 0 => 3,
            _ => continue,
        };
        if best.as_ref().is_some_and(|b| b.0 <= rank) {
            continue;
        }
        let text = match record.platform_id {
            PlatformId::Macintosh => Some(from_mac_roman(record.name)),
            _ => record.to_string(),
        };
        if let Some(text) = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
            best = Some((rank, text));
        }
    }
    best.map(|b| b.1)
}

/// The offset of cmap subtable `record`, if listing its code points is safe: formats 4, 12 and
/// 13 must span no more code points than Unicode has (the others are bounded by their size).
fn cmap_subtable_at(cmap: &[u8], record: u16) -> Option<usize> {
    let at = rd32(cmap, 8 + 8 * usize::from(record))? as usize;
    let span = |first: u64, last: u64| Some(last.saturating_sub(first) + 1);
    let (total, limit) = match rd16(cmap, at.min(cmap.len()))? {
        4 => {
            let segments = usize::from(rd16(cmap, at + 6)? / 2);
            let end_start = |i| Some((rd16(cmap, at + 14 + 2 * i)?, rd16(cmap, at + 16 + 2 * segments + 2 * i)?));
            ((0..segments).map(|i| end_start(i).and_then(|(e, s)| span(s.into(), e.into()))).sum::<Option<u64>>()?, 0x1_0000)
        }
        12 | 13 => {
            let groups = rd32(cmap, at + 12)? as usize;
            if groups > (cmap.len() - at) / 12 {
                return None; // more groups than bytes
            }
            let group = |g| span(rd32(cmap, g)?.into(), rd32(cmap, g + 4)?.into());
            ((0..groups).map(|i| group(at + 16 + 12 * i)).sum::<Option<u64>>()?, 0x11_0000)
        }
        _ => (0, 0),
    };
    (total <= limit).then_some(at)
}

/// Glyph names of a `post` table version 2.0, read in one pass (ttf-parser walks the name list
/// again for every glyph).
fn post_names(post: &[u8]) -> Option<Vec<String>> {
    if rd32(post, 0)? != 0x0002_0000 {
        return None;
    }
    let count = usize::from(rd16(post, 32)?);
    let indices = (0..count).map(|i| rd16(post, 34 + 2 * i)).collect::<Option<Vec<u16>>>()?;
    let (mut extra, mut at) = (Vec::new(), 34 + 2 * count);
    while let Some(&len) = post.get(at) {
        let Some(text) = post.get(at + 1..at + 1 + usize::from(len)) else { break };
        extra.push(String::from_utf8_lossy(text).into_owned());
        at += 1 + usize::from(len);
    }
    let standard: Vec<&str> = MAC_GLYPH_NAMES.split_whitespace().collect();
    let name = |i: usize| match i.checked_sub(258) {
        None => standard.get(i).map(|s| s.to_string()),
        Some(k) => extra.get(k).cloned(),
    };
    Some(indices.iter().map(|&i| name(usize::from(i)).unwrap_or_default()).collect())
}

/// "Version 1.000; extra" → "1.000".
fn clean_version(s: &str) -> String {
    let s = s.trim();
    let s = match s.get(..7) {
        Some(word) if word.eq_ignore_ascii_case("version") => &s[7..],
        _ => s,
    };
    s.split(';').next().unwrap_or_default().trim().to_string()
}

/// Kerning by glyph ids: GPOS `kern` lookups (pair values of several lookups add up), or the
/// `kern` table when GPOS has none.
fn read_kerning(face: &Face, count: u16) -> BTreeMap<(u16, u16), i16> {
    fn add(pairs: &mut BTreeMap<(u16, u16), i16>, pair: (u16, u16), v: i16) {
        let e = pairs.entry(pair).or_insert(0);
        *e = e.saturating_add(v);
    }
    let mut pairs = BTreeMap::new();
    if let Some(gpos) = face.raw_face().table(Tag::from_bytes(b"GPOS")) {
        let (mut listed, mut classed) = (MAX_LISTED_PAIRS, MAX_CLASS_PAIRS);
        for lookup in feature_lookups(gpos, b"kern") {
            let mut found = BTreeMap::new();
            for (_, at) in lookup_subtables(gpos, lookup, 9).into_iter().filter(|s| s.0 == 2) {
                let _ = read_pair_pos(gpos, at, count, (&mut listed, &mut classed), &mut found);
            }
            found.into_iter().for_each(|(k, v)| add(&mut pairs, k, v));
        }
    }
    let from_gpos = !pairs.is_empty();
    for sub in face.tables().kern.into_iter().flat_map(|k| k.subtables).filter(|_| !from_gpos) {
        if let (true, false, false, ttf_parser::kern::Format::Format0(f)) =
            (sub.horizontal, sub.variable, sub.has_cross_stream, &sub.format)
        {
            f.pairs.into_iter().for_each(|p| add(&mut pairs, (p.left().0, p.right().0), p.value));
        }
    }
    pairs.retain(|&(l, r), v| *v != 0 && l < count && r < count);
    pairs
}

/// Ligatures (component ids, ligature id) from the GSUB `liga` lookups.
fn read_ligatures(face: &Face) -> Vec<(Vec<u16>, u16)> {
    let Some(gsub) = face.raw_face().table(Tag::from_bytes(b"GSUB")) else { return Vec::new() };
    let mut out = Vec::new();
    for lookup in feature_lookups(gsub, b"liga") {
        for (_, at) in lookup_subtables(gsub, lookup, 7).into_iter().filter(|s| s.0 == 4) {
            let _ = read_ligature_subst(gsub, at, &mut out);
        }
    }
    let mut seen = HashSet::new();
    out.retain(|(comps, _)| seen.insert(comps.clone()));
    out
}

/// Indices (sorted) of the lookups used by `feature` in a GSUB/GPOS table.
fn feature_lookups(t: &[u8], feature: &[u8; 4]) -> Vec<u16> {
    let parse = || -> Option<BTreeSet<u16>> {
        let list = usize::from(rd16(t, 6)?);
        let mut out = BTreeSet::new();
        for record in (0..usize::from(rd16(t, list)?)).map(|i| list + 2 + 6 * i) {
            if t.get(record..record + 4)? == feature {
                let at = list + usize::from(rd16(t, record + 4)?);
                for k in 0..usize::from(rd16(t, at + 2)?) {
                    out.insert(rd16(t, at + 4 + 2 * k)?);
                }
            }
        }
        Some(out)
    };
    parse().map(|s| s.into_iter().collect()).unwrap_or_default()
}

/// (lookup type, absolute offset) of each subtable of a lookup, looking through Extension
/// subtables (lookup type `extension`).
fn lookup_subtables(t: &[u8], index: u16, extension: u16) -> Vec<(u16, usize)> {
    let parse = || -> Option<Vec<(u16, usize)>> {
        let list = usize::from(rd16(t, 8)?);
        if index >= rd16(t, list)? {
            return None;
        }
        let lookup = list + usize::from(rd16(t, list + 2 + 2 * usize::from(index))?);
        let kind = rd16(t, lookup)?;
        let mut out = Vec::new();
        for k in 0..usize::from(rd16(t, lookup + 4)?) {
            let at = lookup + usize::from(rd16(t, lookup + 6 + 2 * k)?);
            if kind == extension {
                out.push((rd16(t, at + 2)?, at.checked_add(rd32(t, at + 4)? as usize)?));
            } else {
                out.push((kind, at));
            }
        }
        Some(out)
    };
    parse().unwrap_or_default().into_iter().filter(|s| s.1 < t.len()).collect()
}

/// Reads a PairPos subtable's XAdvance values for the first glyph; the first value found for a
/// pair wins. Budgets: (pair records left to read, class pairs left to expand).
fn read_pair_pos(t: &[u8], at: usize, count: u16, budgets: (&mut usize, &mut usize), out: &mut BTreeMap<(u16, u16), i16>) -> Option<()> {
    let (listed, classed) = budgets;
    let coverage = coverage_glyphs(t, at + usize::from(rd16(t, at + 2)?))?;
    let (vf1, vf2) = (rd16(t, at + 4)?, rd16(t, at + 6)?);
    if vf1 & 0x4 == 0 {
        return Some(()); // no XAdvance on the first glyph
    }
    let record = 2 * (vf1 & 0xFF).count_ones() as usize + 2 * (vf2 & 0xFF).count_ones() as usize;
    let advance_at = 2 * (vf1 & 0x3).count_ones() as usize;
    match rd16(t, at)? {
        1 => {
            for (i, &first) in coverage.iter().enumerate().take(usize::from(rd16(t, at + 8)?)) {
                let set = at + usize::from(rd16(t, at + 10 + 2 * i)?);
                for rec in (0..usize::from(rd16(t, set)?)).map(|k| set + 2 + k * (2 + record)) {
                    *listed = listed.checked_sub(1)?;
                    let v = rd16(t, rec + 2 + advance_at)? as i16;
                    if v != 0 {
                        out.entry((first, rd16(t, rec)?)).or_insert(v);
                    }
                }
            }
        }
        2 => {
            let class1 = class_def(t, at + usize::from(rd16(t, at + 8)?), count)?;
            let class2 = class_def(t, at + usize::from(rd16(t, at + 10)?), count)?;
            let (n1, n2) = (usize::from(rd16(t, at + 12)?), usize::from(rd16(t, at + 14)?));
            if (at + 16).checked_add(n1.checked_mul(n2)?.checked_mul(record)?)? > t.len() {
                return None;
            }
            let mut firsts = vec![Vec::new(); n1];
            for &g in &coverage {
                if let Some(list) = class1.get(usize::from(g)).and_then(|&c| firsts.get_mut(usize::from(c))) {
                    list.push(g);
                }
            }
            let mut seconds = vec![Vec::new(); n2];
            for (g, &c) in class2.iter().enumerate().filter(|c| *c.1 != 0) {
                if let Some(list) = seconds.get_mut(usize::from(c)) {
                    list.push(g as u16);
                }
            }
            let mut found = Vec::new();
            for (c1, a) in firsts.iter().enumerate().filter(|f| !f.1.is_empty()) {
                for (c2, b) in seconds.iter().enumerate().filter(|s| !s.1.is_empty()) {
                    let v = rd16(t, at + 16 + (c1 * n2 + c2) * record + advance_at)? as i16;
                    if v != 0 {
                        found.push((a, b, v));
                    }
                }
            }
            let total: usize = found.iter().map(|(a, b, _)| a.len() * b.len()).sum();
            if total <= *classed {
                *classed -= total; // else too many to list as pairs
                for (a, b, v) in found {
                    for &l in a {
                        b.iter().for_each(|&r| {
                            out.entry((l, r)).or_insert(v);
                        });
                    }
                }
            }
        }
        _ => {}
    }
    Some(())
}

fn read_ligature_subst(t: &[u8], at: usize, out: &mut Vec<(Vec<u16>, u16)>) -> Option<()> {
    if rd16(t, at)? != 1 {
        return None;
    }
    let coverage = coverage_glyphs(t, at + usize::from(rd16(t, at + 2)?))?;
    for (i, &first) in coverage.iter().enumerate().take(usize::from(rd16(t, at + 4)?)) {
        let set = at + usize::from(rd16(t, at + 6 + 2 * i)?);
        for k in 0..usize::from(rd16(t, set)?) {
            if out.len() >= 100_000 {
                return None;
            }
            let lig = set + usize::from(rd16(t, set + 2 + 2 * k)?);
            let (glyph, n) = (rd16(t, lig)?, usize::from(rd16(t, lig + 2)?));
            if n >= 2 {
                let comps = std::iter::once(Some(first)).chain((1..n).map(|c| rd16(t, lig + 2 + 2 * c)));
                out.push((comps.collect::<Option<Vec<u16>>>()?, glyph));
            }
        }
    }
    Some(())
}

/// The glyphs of a Coverage table in coverage-index order.
fn coverage_glyphs(t: &[u8], at: usize) -> Option<Vec<u16>> {
    let n = usize::from(rd16(t, at + 2)?);
    match rd16(t, at)? {
        1 => (0..n).map(|i| rd16(t, at + 4 + 2 * i)).collect(),
        2 => {
            let mut out = Vec::new();
            for r in (0..n).map(|i| at + 4 + 6 * i) {
                let (start, end) = (rd16(t, r)?, rd16(t, r + 2)?);
                if end < start || out.len() + usize::from(end - start) > 0x1_0000 {
                    return None;
                }
                out.extend(start..=end);
            }
            Some(out)
        }
        _ => None,
    }
}

/// The class of every glyph below `count` from a ClassDef table.
fn class_def(t: &[u8], at: usize, count: u16) -> Option<Vec<u16>> {
    let mut classes = vec![0u16; usize::from(count)];
    match rd16(t, at)? {
        1 => {
            let start = usize::from(rd16(t, at + 2)?);
            for i in 0..usize::from(rd16(t, at + 4)?) {
                let c = rd16(t, at + 6 + 2 * i)?;
                if let Some(slot) = classes.get_mut(start + i) {
                    *slot = c;
                }
            }
        }
        2 => {
            let mut work = 0usize;
            for r in (0..usize::from(rd16(t, at + 2)?)).map(|i| at + 4 + 6 * i) {
                let (first, last, c) = (usize::from(rd16(t, r)?), usize::from(rd16(t, r + 2)?), rd16(t, r + 4)?);
                work += last.saturating_sub(first) + 1;
                if work > 0x4_0000 {
                    return None; // overlapping ranges in a hostile file
                }
                classes.iter_mut().take(last + 1).skip(first).for_each(|slot| *slot = c);
            }
        }
        _ => return None,
    }
    Some(classes)
}

// ── Reading any format ──────────────────────────────────────────────────────────────────────

/// Reads a font file of any supported format into editable glyphs. `ext` is the file's extension
/// (see [`FontFormat::detect`]). `index` picks the font inside a TTC or WOFF2 collection, or the
/// `<font>` of an SVG file; the other formats ignore it. A UFO folder is opened with
/// [`read_ufo_dir`]; a `.ufoz` goes through here. Errors are Spanish sentences for the person.
pub fn read_any(bytes: &[u8], ext: &str, index: u32) -> Result<FontData, String> {
    let format = FontFormat::detect(bytes, ext).ok_or("No reconozco el formato de esta fuente.")?;
    // Every reader checks its input; a panic anywhere must still not take the app down.
    std::panic::catch_unwind(AssertUnwindSafe(|| read_format(format, bytes, index)))
        .unwrap_or_else(|_| Err("El archivo de fuente está dañado.".into()))
}

fn read_format(format: FontFormat, bytes: &[u8], index: u32) -> Result<FontData, String> {
    match format {
        FontFormat::Ttf | FontFormat::Otf | FontFormat::Ttc => read_font(bytes, index),
        FontFormat::Woff => read_font(&unwrap_woff(bytes)?, 0),
        FontFormat::Woff2 => read_font(&unwrap_woff2(bytes, index)?, 0),
        FontFormat::Eot => read_font(&unwrap_eot(bytes)?, 0),
        FontFormat::Svg => read_svg_font(bytes, index),
        FontFormat::Type1 => read_type1(bytes),
        FontFormat::Ufo if bytes.starts_with(b"PK") => read_ufoz(bytes),
        FontFormat::Ufo => Err("Una carpeta .ufo se abre desde su ruta, no desde sus bytes.".into()),
    }
}

/// How many fonts a file holds: the faces of a TTC or WOFF2 collection, the `<font>` elements of an
/// SVG file, otherwise 1 (0 when the format is not recognised or the file is damaged).
pub fn font_count(bytes: &[u8], ext: &str) -> u32 {
    let counted = std::panic::catch_unwind(AssertUnwindSafe(|| match FontFormat::detect(bytes, ext) {
        Some(FontFormat::Ttc) => ttf_parser::fonts_in_collection(bytes).unwrap_or(0),
        Some(FontFormat::Woff2) => woff2_font_count(bytes).unwrap_or(0),
        Some(FontFormat::Svg) => svg_font_count(bytes),
        Some(_) => 1,
        None => 0,
    }));
    counted.unwrap_or(0)
}

/// The format a file's own bytes tell, if they tell.
fn format_by_content(b: &[u8]) -> Option<FontFormat> {
    match b.get(..4)? {
        [0, 1, 0, 0] | b"true" => return Some(FontFormat::Ttf),
        b"OTTO" => return Some(FontFormat::Otf),
        b"ttcf" => return Some(FontFormat::Ttc),
        b"wOFF" => return Some(FontFormat::Woff),
        b"wOF2" => return Some(FontFormat::Woff2),
        _ => {}
    }
    let eot_version = le32(b, 8);
    if b.len() >= 82 && le16(b, 34) == Some(0x504C) && matches!(eot_version, Some(0x0001_0000 | 0x0002_0001 | 0x0002_0002)) {
        return Some(FontFormat::Eot);
    }
    if b[0] == 0x80 && b[1] == 1 && b.get(6..8) == Some(b"%!".as_slice()) {
        return Some(FontFormat::Type1); // PFB: a text segment first
    }
    let text = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    let text = &text[text.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(text.len())..];
    if text.starts_with(b"%!PS-AdobeFont") || text.starts_with(b"%!FontType1") {
        return Some(FontFormat::Type1);
    }
    if text.first() == Some(&b'<') {
        let head = &text[..text.len().min(1 << 18)];
        let font_element = head.windows(6).any(|w| w.starts_with(b"<font") && matches!(w[5], b' ' | b'\t' | b'\r' | b'\n' | b'>'));
        if font_element {
            return Some(FontFormat::Svg);
        }
    }
    None
}

/// Whether a zip holds a UFO (its `metainfo.plist`, at the top or inside one folder).
fn zip_holds_ufo(bytes: &[u8]) -> bool {
    let Ok(zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return false };
    let names: Vec<String> = zip.file_names().filter_map(Result::ok).map(|n| n.into_owned()).collect();
    names.iter().any(|n| n == "metainfo.plist" || (n.ends_with(".ufo/metainfo.plist") && n.matches('/').count() == 1))
}

// ── Containers: shared pieces ───────────────────────────────────────────────────────────────

fn le16(d: &[u8], at: usize) -> Option<u16> {
    let b = d.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn le32(d: &[u8], at: usize) -> Option<u32> {
    let b = d.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// A bounds-checked cursor over big-endian data; every read answers None past the end.
struct Cur<'a> {
    d: &'a [u8],
    at: usize,
}

impl<'a> Cur<'a> {
    fn new(d: &'a [u8]) -> Self {
        Cur { d, at: 0 }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.d.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Option<i16> {
        self.u16().map(|v| v as i16)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// WOFF2's UIntBase128: up to 5 bytes of 7 bits, most significant first, no leading zeros.
    fn base128(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            if (i == 0 && b == 0x80) || value & 0xFE00_0000 != 0 {
                return None;
            }
            value = (value << 7) | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    /// WOFF2's 255UInt16.
    fn u255(&mut self) -> Option<u16> {
        match self.u8()? {
            253 => self.u16(),
            254 => self.u8().map(|b| u16::from(b) + 506),
            255 => self.u8().map(|b| u16::from(b) + 253),
            code => Some(u16::from(code)),
        }
    }
}

/// An sfnt file from loose tables: directory sorted by tag, a repeated tag dropped, checksums set.
fn sfnt_from_tables(flavor: u32, mut tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    tables.sort_by_key(|t| t.0);
    tables.dedup_by_key(|t| t.0);
    for (tag, data) in &mut tables {
        if tag == b"head" && data.len() >= 12 {
            data[8..12].fill(0); // assemble() sets the adjustment again
        }
    }
    assemble(flavor, &tables)
}

/// One table of an sfnt directory.
struct SfntTable {
    tag: [u8; 4],
    at: usize,
    len: usize,
}

/// The flavor and tables of a single (not collection) sfnt, offsets checked.
fn sfnt_directory(sfnt: &[u8]) -> Result<(u32, Vec<SfntTable>), String> {
    let short = || "La fuente está incompleta.".to_string();
    let flavor = rd32(sfnt, 0).ok_or_else(short)?;
    if !matches!(&flavor.to_be_bytes(), b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err("No es una fuente TrueType u OpenType suelta.".into());
    }
    let count = usize::from(rd16(sfnt, 4).ok_or_else(short)?);
    if count == 0 || count > MAX_TABLES {
        return Err("La fuente no tiene tablas válidas.".into());
    }
    let mut tables = Vec::with_capacity(count);
    for r in (0..count).map(|i| 12 + 16 * i) {
        let tag: [u8; 4] = sfnt.get(r..r + 4).and_then(|t| t.try_into().ok()).ok_or_else(short)?;
        let (at, len) = (rd32(sfnt, r + 8).ok_or_else(short)? as usize, rd32(sfnt, r + 12).ok_or_else(short)? as usize);
        at.checked_add(len).filter(|&end| end <= sfnt.len()).ok_or_else(short)?;
        tables.push(SfntTable { tag, at, len });
    }
    Ok((flavor, tables))
}

/// Brotli-compresses `data` with the font mode (the encoder WOFF2 files use).
fn brotli_encode(data: &[u8], quality: u8) -> Result<Vec<u8>, String> {
    let params = brotli::enc::BrotliEncoderParams {
        quality: i32::from(quality.min(11)),
        lgwin: 22,
        mode: brotli::enc::backward_references::BrotliEncoderMode::BROTLI_MODE_FONT,
        size_hint: data.len(),
        ..Default::default()
    };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut &data[..], &mut out, &params).map_err(|_| "No se pudo comprimir con Brotli.".to_string())?;
    Ok(out)
}

/// Brotli-decompresses `data`, which must unpack to exactly `size` bytes (never reads more).
fn brotli_decode(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size.min(1 << 24));
    let mut input = brotli::Decompressor::new(data, 1 << 16);
    input.by_ref().take(size as u64).read_to_end(&mut out).ok()?;
    (out.len() == size).then_some(out)
}

/// Escapes text for XML attributes and content, dropping characters XML cannot hold.
fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}' => o.push(c),
            _ => {}
        }
    }
    o
}

/// The extended metadata XML of a WOFF or WOFF2 file; None when nothing is filled in.
fn meta_xml(m: &WoffMeta) -> Option<String> {
    let mut x = String::new();
    let (vendor, vendor_url) = (m.vendor.trim(), m.vendor_url.trim());
    if !vendor.is_empty() || !vendor_url.is_empty() {
        x += &format!("  <vendor name=\"{}\"", xml_escape(vendor));
        if !vendor_url.is_empty() {
            x += &format!(" url=\"{}\"", xml_escape(vendor_url));
        }
        x += "/>\n";
    }
    if !m.description.trim().is_empty() {
        x += &format!("  <description>\n    <text>{}</text>\n  </description>\n", xml_escape(m.description.trim()));
    }
    let (license, license_url) = (m.license.trim(), m.license_url.trim());
    if !license.is_empty() || !license_url.is_empty() {
        x += "  <license";
        if !license_url.is_empty() {
            x += &format!(" url=\"{}\"", xml_escape(license_url));
        }
        x += ">\n";
        if !license.is_empty() {
            x += &format!("    <text>{}</text>\n", xml_escape(license));
        }
        x += "  </license>\n";
    }
    (!x.is_empty()).then(|| format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata version=\"1.0\">\n{x}</metadata>\n"))
}

// ── WOFF 1.0 ────────────────────────────────────────────────────────────────────────────────

/// The sfnt inside a WOFF 1.0 file (tables inflated, directory rebuilt).
fn unwrap_woff(b: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "El archivo WOFF está dañado o incompleto.".to_string();
    if b.get(..4) != Some(b"wOFF".as_slice()) {
        return Err(bad());
    }
    let flavor = rd32(b, 4).ok_or_else(bad)?;
    let length = rd32(b, 8).ok_or_else(bad)? as usize;
    let count = usize::from(rd16(b, 12).ok_or_else(bad)?);
    if count == 0 || count > MAX_TABLES || length > b.len() {
        return Err(bad());
    }
    let (mut tables, mut budget) = (Vec::with_capacity(count), MAX_FONT_BYTES);
    for r in (0..count).map(|i| 44 + 20 * i) {
        let tag: [u8; 4] = b.get(r..r + 4).and_then(|t| t.try_into().ok()).ok_or_else(bad)?;
        let field = |k: usize| rd32(b, r + k).map(|v| v as usize).ok_or_else(bad);
        let (at, packed, orig) = (field(4)?, field(8)?, field(12)?);
        let data = at.checked_add(packed).and_then(|end| b.get(at..end)).ok_or_else(bad)?;
        budget = budget.checked_sub(orig).ok_or("La fuente descomprimida es demasiado grande.")?;
        let table = match packed.cmp(&orig) {
            std::cmp::Ordering::Equal => data.to_vec(),
            std::cmp::Ordering::Less => {
                let table = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, orig).map_err(|_| bad())?;
                if table.len() != orig {
                    return Err(bad());
                }
                table
            }
            std::cmp::Ordering::Greater => return Err(bad()),
        };
        tables.push((tag, table));
    }
    Ok(sfnt_from_tables(flavor, tables))
}

// ── WOFF 2.0 ────────────────────────────────────────────────────────────────────────────────

/// The 63 table tags a WOFF2 directory entry can name with one number (flag 63: the tag follows).
const WOFF2_TAGS: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm", b"glyf", b"loca",
    b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern", b"LTSH", b"PCLT", b"VDMX", b"vhea",
    b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC", b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL",
    b"SVG ", b"sbix", b"acnt", b"avar", b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar",
    b"gvar", b"hsty", b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
    b"Gloc", b"Feat", b"Sill",
];

/// One table of a WOFF2 directory.
struct W2Table {
    tag: [u8; 4],
    /// Bytes it takes in the decompressed stream (the transformed size when transformed).
    stream_len: usize,
    /// glyf or loca with the outline transform, or hmtx with the metrics transform.
    transformed: bool,
}

/// A parsed WOFF2 header and directory.
struct W2File<'a> {
    tables: Vec<W2Table>,
    /// (flavor, directory indices) of each font; one entry unless the file is a collection.
    fonts: Vec<(u32, Vec<usize>)>,
    /// The Brotli stream.
    packed: &'a [u8],
}

fn parse_woff2(b: &[u8]) -> Result<W2File<'_>, String> {
    let bad = || "El archivo WOFF2 está dañado o incompleto.".to_string();
    let mut c = Cur::new(b);
    if c.take(4).ok_or_else(bad)? != b"wOF2" {
        return Err(bad());
    }
    let flavor = c.u32().ok_or_else(bad)?;
    let length = c.u32().ok_or_else(bad)? as usize;
    let count = usize::from(c.u16().ok_or_else(bad)?);
    c.skip(2 + 4).ok_or_else(bad)?; // reserved, totalSfntSize
    let packed_len = c.u32().ok_or_else(bad)? as usize;
    c.skip(4 + 12 + 8).ok_or_else(bad)?; // version, metadata block, private block
    if count == 0 || count > MAX_TABLES || length > b.len() {
        return Err(bad());
    }
    let (mut tables, mut total) = (Vec::with_capacity(count), 0usize);
    for _ in 0..count {
        let flags = c.u8().ok_or_else(bad)?;
        let tag = match flags & 63 {
            63 => <[u8; 4]>::try_from(c.take(4).ok_or_else(bad)?).map_err(|_| bad())?,
            known => *WOFF2_TAGS[usize::from(known)],
        };
        let orig = c.base128().ok_or_else(bad)? as usize;
        let version = flags >> 6;
        let outlines = &tag == b"glyf" || &tag == b"loca";
        let transformed = match (outlines, &tag == b"hmtx", version) {
            (true, _, 0) | (_, true, 1) => true,
            (true, _, 3) | (_, true, 0) | (false, false, 0) => false,
            _ => return Err(bad()), // a transform this reader does not know
        };
        let stream_len = if transformed { c.base128().ok_or_else(bad)? as usize } else { orig };
        total = total.checked_add(stream_len).filter(|&t| t <= MAX_FONT_BYTES).ok_or("La fuente descomprimida es demasiado grande.")?;
        tables.push(W2Table { tag, stream_len, transformed });
    }
    let mut fonts = Vec::new();
    if flavor == 0x7474_6366 {
        c.u32().ok_or_else(bad)?; // collection version
        let n = usize::from(c.u255().ok_or_else(bad)?);
        if n == 0 || n > 4096 {
            return Err(bad());
        }
        for _ in 0..n {
            let listed = usize::from(c.u255().ok_or_else(bad)?);
            let font_flavor = c.u32().ok_or_else(bad)?;
            let indices: Option<Vec<usize>> = (0..listed).map(|_| c.u255().map(usize::from).filter(|&i| i < count)).collect();
            fonts.push((font_flavor, indices.ok_or_else(bad)?));
        }
    } else {
        fonts.push((flavor, (0..count).collect()));
    }
    let packed = c.take(packed_len).ok_or_else(bad)?;
    Ok(W2File { tables, fonts, packed })
}

fn woff2_font_count(b: &[u8]) -> Option<u32> {
    parse_woff2(b).ok().map(|f| f.fonts.len() as u32)
}

/// The sfnt of font `index` inside a WOFF 2.0 file: Brotli stream unpacked, `glyf`/`loca`/`hmtx`
/// transforms undone, directory rebuilt.
fn unwrap_woff2(b: &[u8], index: u32) -> Result<Vec<u8>, String> {
    let bad = || "El archivo WOFF2 está dañado o incompleto.".to_string();
    let file = parse_woff2(b)?;
    let total: usize = file.tables.iter().map(|t| t.stream_len).sum();
    let raw = brotli_decode(file.packed, total).ok_or_else(bad)?;
    let mut streams = Vec::with_capacity(file.tables.len());
    let mut at = 0;
    for t in &file.tables {
        streams.push(&raw[at..at + t.stream_len]);
        at += t.stream_len;
    }
    let find = |tag: &[u8; 4]| file.tables.iter().position(|t| &t.tag == tag && t.transformed);
    let mut rebuilt: HashMap<usize, Vec<u8>> = HashMap::new();
    let mut glyphs = None;
    match (find(b"glyf"), find(b"loca")) {
        (Some(g), Some(l)) => {
            let r = rebuild_glyf(streams[g]).ok_or_else(bad)?;
            rebuilt.insert(g, r.glyf);
            rebuilt.insert(l, r.loca);
            glyphs = Some((r.x_mins, r.index_format));
        }
        (None, None) => {}
        _ => return Err(bad()),
    }
    let (flavor, listed) = file.fonts.get(index as usize).ok_or("Ese número de fuente no existe en el archivo.")?;
    let table_data = |tag: &[u8; 4]| listed.iter().find(|&&i| &file.tables[i].tag == tag).map(|&i| streams[i]);
    let mut out = Vec::with_capacity(listed.len());
    for &i in listed {
        let table = &file.tables[i];
        let data = if let Some(r) = rebuilt.get(&i) {
            r.clone()
        } else if table.transformed {
            let (x_mins, _) = glyphs.as_ref().ok_or_else(bad)?;
            let metrics = table_data(b"hhea").zip(table_data(b"maxp"));
            let (hhea, maxp) = metrics.ok_or_else(bad)?;
            rebuild_hmtx(streams[i], hhea, maxp, x_mins).ok_or_else(bad)?
        } else {
            streams[i].to_vec()
        };
        out.push((table.tag, data));
    }
    if let Some((_, format)) = &glyphs {
        if let Some((_, head)) = out.iter_mut().find(|t| &t.0 == b"head" && t.1.len() >= 52) {
            head[50..52].copy_from_slice(&format.to_be_bytes()); // indexToLocFormat follows the loca
        }
    }
    Ok(sfnt_from_tables(*flavor, out))
}

/// The `glyf` and `loca` tables rebuilt from WOFF2's transformed glyph data.
struct W2Glyphs {
    glyf: Vec<u8>,
    loca: Vec<u8>,
    /// Each glyph's xMin (0 for empty glyphs), which a transformed `hmtx` may rely on.
    x_mins: Vec<i16>,
    index_format: u16,
}

/// Undoes WOFF2's glyf transform: separate streams for contour counts, point counts, flags,
/// triplet-coded coordinates, composites, bounding boxes and instructions become a plain glyf.
fn rebuild_glyf(t: &[u8]) -> Option<W2Glyphs> {
    let mut h = Cur::new(t);
    h.u16()?; // reserved
    let options = h.u16()?;
    let count = usize::from(h.u16()?);
    let index_format = h.u16()?;
    if index_format > 1 {
        return None;
    }
    let mut sizes = [0usize; 7];
    for s in &mut sizes {
        *s = h.u32()? as usize;
    }
    let mut parts = Vec::with_capacity(7);
    for s in sizes {
        parts.push(h.take(s)?);
    }
    let overlap = if options & 1 != 0 { Some(h.take(count.div_ceil(8))?) } else { None };
    let bitmap_len = count.div_ceil(32) * 4;
    let bbox_stream = parts[5];
    let bitmap = bbox_stream.get(..bitmap_len)?;
    let bit = |map: &[u8], g: usize| map.get(g >> 3).is_some_and(|b| b & (0x80 >> (g & 7)) != 0);
    let (mut contours_in, mut points_in, mut flags_in, mut glyph_in) =
        (Cur::new(parts[0]), Cur::new(parts[1]), Cur::new(parts[2]), Cur::new(parts[3]));
    let (mut composite_in, mut bbox_in, mut instr_in) = (Cur::new(parts[4]), Cur::new(&bbox_stream[bitmap_len..]), Cur::new(parts[6]));

    let long = index_format == 1;
    let (mut glyf, mut offsets, mut x_mins) = (Vec::new(), Vec::with_capacity(count + 1), Vec::with_capacity(count));
    for g in 0..count {
        offsets.push(glyf.len());
        let contours = contours_in.i16()?;
        let explicit = bit(bitmap, g);
        if contours == 0 {
            if explicit {
                return None; // an empty glyph has no box to store
            }
            x_mins.push(0);
            continue;
        }
        if contours > 0 {
            let mut end_points = Vec::with_capacity(contours as usize);
            let mut total = 0usize;
            for _ in 0..contours {
                let n = usize::from(points_in.u255()?);
                total += n;
                if n == 0 || total > 0xFFFF {
                    return None;
                }
                end_points.push((total - 1) as u16);
            }
            let flags = flags_in.take(total)?;
            let mut points = Vec::with_capacity(total);
            let (mut x, mut y) = (0i32, 0i32);
            for &flag in flags {
                let (dx, dy) = decode_triplet(flag & 0x7F, &mut glyph_in)?;
                (x, y) = (x + dx, y + dy);
                let fits = |v: i32| (-0x8000..=0x7FFF).contains(&v);
                if !(fits(dx) && fits(dy) && fits(x) && fits(y)) {
                    return None;
                }
                points.push(TtPoint { x, y, on: flag & 0x80 == 0 });
            }
            let instructions_len = usize::from(glyph_in.u255()?);
            let instructions = instr_in.take(instructions_len)?;
            let bbox = if explicit {
                [bbox_in.i16()?, bbox_in.i16()?, bbox_in.i16()?, bbox_in.i16()?]
            } else {
                let xs = points.iter().map(|p| p.x);
                let ys = points.iter().map(|p| p.y);
                [xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?].map(|v| v as i16)
            };
            glyf.i16(contours);
            bbox.iter().for_each(|&v| glyf.i16(v));
            end_points.iter().for_each(|&e| glyf.u16(e));
            glyf.u16(instructions_len as u16);
            glyf.extend_from_slice(instructions);
            push_points(&points, overlap.is_some_and(|map| bit(map, g)), &mut glyf);
            x_mins.push(bbox[0]);
        } else if contours == -1 {
            let start = composite_in.at;
            let mut with_instructions = false;
            loop {
                let flags = composite_in.u16()?;
                composite_in.skip(2)?; // glyph index
                composite_in.skip(if flags & 0x0001 != 0 { 4 } else { 2 })?; // arguments
                composite_in.skip(match flags {
                    f if f & 0x0008 != 0 => 2,
                    f if f & 0x0040 != 0 => 4,
                    f if f & 0x0080 != 0 => 8,
                    _ => 0,
                })?;
                with_instructions |= flags & 0x0100 != 0;
                if flags & 0x0020 == 0 {
                    break;
                }
            }
            if !explicit {
                return None; // composites always carry their box
            }
            let bbox = [bbox_in.i16()?, bbox_in.i16()?, bbox_in.i16()?, bbox_in.i16()?];
            glyf.i16(-1);
            bbox.iter().for_each(|&v| glyf.i16(v));
            glyf.extend_from_slice(composite_in.d.get(start..composite_in.at)?);
            if with_instructions {
                let n = usize::from(glyph_in.u255()?);
                glyf.u16(n as u16);
                glyf.extend_from_slice(instr_in.take(n)?);
            }
            x_mins.push(bbox[0]);
        } else {
            return None;
        }
        glyf.resize(glyf.len().next_multiple_of(if long { 4 } else { 2 }), 0);
        if glyf.len() > MAX_FONT_BYTES {
            return None;
        }
    }
    offsets.push(glyf.len());
    let mut loca = Vec::with_capacity(offsets.len() * if long { 4 } else { 2 });
    for &o in &offsets {
        if long {
            loca.u32(u32::try_from(o).ok()?);
        } else {
            loca.u16(u16::try_from(o / 2).ok()?);
        }
    }
    Some(W2Glyphs { glyf, loca, x_mins, index_format })
}

/// One point's offsets from WOFF2's triplet coding (flag 0–127) read from the glyph stream.
fn decode_triplet(flag: u8, c: &mut Cur) -> Option<(i32, i32)> {
    let f = i32::from(flag);
    let sign = |bit: i32, v: i32| if bit & 1 != 0 { v } else { -v };
    let mut byte = || c.u8().map(i32::from);
    Some(if f < 10 {
        (0, sign(f, ((f & 14) << 7) + byte()?))
    } else if f < 20 {
        (sign(f, (((f - 10) & 14) << 7) + byte()?), 0)
    } else if f < 84 {
        let (b0, b1) = (f - 20, byte()?);
        (sign(f, 1 + (b0 & 0x30) + (b1 >> 4)), sign(f >> 1, 1 + ((b0 & 0x0C) << 2) + (b1 & 0x0F)))
    } else if f < 120 {
        let (b0, b1, b2) = (f - 84, byte()?, byte()?);
        (sign(f, 1 + ((b0 / 12) << 8) + b1), sign(f >> 1, 1 + (((b0 % 12) >> 2) << 8) + b2))
    } else if f < 124 {
        let (b1, b2, b3) = (byte()?, byte()?, byte()?);
        (sign(f, (b1 << 4) + (b2 >> 4)), sign(f >> 1, ((b2 & 0x0F) << 8) + b3))
    } else {
        let (b1, b2, b3, b4) = (byte()?, byte()?, byte()?, byte()?);
        (sign(f, (b1 << 8) + b2), sign(f >> 1, (b3 << 8) + b4))
    })
}

/// Undoes WOFF2's hmtx transform: left side bearings left out are the glyphs' xMin.
fn rebuild_hmtx(t: &[u8], hhea: &[u8], maxp: &[u8], x_mins: &[i16]) -> Option<Vec<u8>> {
    let flags = *t.first()?;
    let metrics = usize::from(rd16(hhea, 34)?);
    let count = usize::from(rd16(maxp, 4)?);
    if flags & 0xFC != 0 || metrics == 0 || metrics > count || x_mins.len() != count {
        return None;
    }
    let mut c = Cur::new(&t[1..]);
    let advances: Vec<u16> = (0..metrics).map(|_| c.u16()).collect::<Option<_>>()?;
    let mut bearings: Vec<i16> = Vec::with_capacity(count);
    for i in 0..count {
        let listed = if i < metrics { flags & 1 == 0 } else { flags & 2 == 0 };
        bearings.push(if listed { c.i16()? } else { x_mins[i] });
    }
    let mut out = Vec::with_capacity(4 * metrics + 2 * (count - metrics));
    for (i, &b) in bearings.iter().enumerate() {
        if let Some(&a) = advances.get(i) {
            out.u16(a);
        }
        out.i16(b);
    }
    Some(out)
}

fn push_base128(out: &mut Vec<u8>, v: u32) {
    let mut groups = vec![(v & 0x7F) as u8];
    let mut rest = v >> 7;
    while rest > 0 {
        groups.push((rest & 0x7F) as u8 | 0x80);
        rest >>= 7;
    }
    groups.reverse();
    out.extend(groups);
}

/// One point's offsets in WOFF2's triplet coding: appends its flag (bit 7 set for an off-curve
/// point) to `flags` and the coordinate bytes to `bytes`, in the smallest of the six size classes.
fn encode_triplet(dx: i32, dy: i32, on_curve: bool, flags: &mut Vec<u8>, bytes: &mut Vec<u8>) {
    let (ax, ay) = (dx.unsigned_abs(), dy.unsigned_abs());
    let signs = u8::from(dx > 0) | (u8::from(dy > 0) << 1);
    let flag = if dx == 0 && ay < 1280 {
        bytes.push(ay as u8);
        (((ay >> 8) as u8) << 1) | u8::from(dy > 0)
    } else if dy == 0 && ax < 1280 {
        bytes.push(ax as u8);
        10 + (((ax >> 8) as u8) << 1) + u8::from(dx > 0)
    } else if (1..=64).contains(&ax) && (1..=64).contains(&ay) {
        let (ex, ey) = (ax - 1, ay - 1);
        bytes.push((((ex & 0x0F) << 4) | (ey & 0x0F)) as u8);
        20 + ((ex & 0x30) | ((ey & 0x30) >> 2)) as u8 + signs
    } else if (1..=768).contains(&ax) && (1..=768).contains(&ay) {
        let (ex, ey) = (ax - 1, ay - 1);
        bytes.extend([ex as u8, ey as u8]);
        84 + 12 * (ex >> 8) as u8 + 4 * (ey >> 8) as u8 + signs
    } else if ax < 4096 && ay < 4096 {
        bytes.extend([(ax >> 4) as u8, (((ax & 0xF) << 4) | (ay >> 8)) as u8, ay as u8]);
        120 + signs
    } else {
        bytes.extend([(ax >> 8) as u8, ax as u8, (ay >> 8) as u8, ay as u8]);
        124 + signs
    };
    flags.push(flag | if on_curve { 0 } else { 0x80 });
}

fn push_255(out: &mut Vec<u8>, v: usize) {
    match v {
        0..=252 => out.push(v as u8),
        253..=505 => out.extend([255, (v - 253) as u8]),
        506..=761 => out.extend([254, (v - 506) as u8]),
        _ => {
            out.push(253);
            out.u16(v as u16);
        }
    }
}

/// WOFF2's glyf transform: the glyph data of `glyf` split into streams (contour counts, point
/// counts, flags, triplet-coded coordinates, composite records, boxes, instructions). None when
/// the glyph data does not parse, in which case the table is stored as it is.
fn transform_glyf(glyf: &[u8], loca: &[u8], head: &[u8], maxp: &[u8]) -> Option<Vec<u8>> {
    let count = usize::from(rd16(maxp, 4)?);
    let format = rd16(head, 50)?;
    let offset = |i: usize| match format {
        0 => rd16(loca, 2 * i).map(|v| usize::from(v) * 2),
        1 => rd32(loca, 4 * i).map(|v| v as usize),
        _ => None,
    };
    let (mut contours_out, mut points_out, mut flags_out, mut glyph_out) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut composite_out, mut bbox_values, mut instructions_out) = (Vec::new(), Vec::new(), Vec::new());
    let mut bitmap = vec![0u8; count.div_ceil(32) * 4];
    let mut overlap = vec![0u8; count.div_ceil(8)];
    let mut any_overlap = false;
    let explicit_box = |g: usize, bbox: [i16; 4], bitmap: &mut Vec<u8>, values: &mut Vec<u8>| {
        bitmap[g >> 3] |= 0x80 >> (g & 7);
        bbox.iter().for_each(|&v| values.i16(v));
    };
    for g in 0..count {
        let (start, end) = (offset(g)?, offset(g + 1)?);
        if end < start || end > glyf.len() {
            return None;
        }
        if end == start {
            contours_out.i16(0);
            continue;
        }
        let record = &glyf[start..end];
        let contours = rd16(record, 0)? as i16;
        let bbox = [rd16(record, 2)? as i16, rd16(record, 4)? as i16, rd16(record, 6)? as i16, rd16(record, 8)? as i16];
        let mut c = Cur::new(record.get(10..)?);
        if contours > 0 {
            let mut ends = Vec::with_capacity(contours as usize);
            for _ in 0..contours {
                ends.push(usize::from(c.u16()?));
            }
            if ends.windows(2).any(|w| w[1] <= w[0]) {
                return None;
            }
            let total = ends.last()? + 1;
            let instructions_len = usize::from(c.u16()?);
            let instructions = c.take(instructions_len)?;
            let mut flags = Vec::with_capacity(total);
            while flags.len() < total {
                let f = c.u8()?;
                flags.push(f);
                if f & 8 != 0 {
                    flags.extend(std::iter::repeat_n(f, usize::from(c.u8()?)));
                }
            }
            if flags.len() != total {
                return None;
            }
            let mut coords = [vec![0i32; total], vec![0i32; total]];
            for (axis, (short, same)) in [(0x02u8, 0x10u8), (0x04, 0x20)].into_iter().enumerate() {
                let mut at = 0i32;
                for (i, &f) in flags.iter().enumerate() {
                    at += if f & short != 0 {
                        let b = i32::from(c.u8()?);
                        if f & same != 0 { b } else { -b }
                    } else if f & same != 0 {
                        0
                    } else {
                        i32::from(c.i16()?)
                    };
                    coords[axis][i] = at;
                }
            }
            let (min_x, max_x) = (*coords[0].iter().min()?, *coords[0].iter().max()?);
            let (min_y, max_y) = (*coords[1].iter().min()?, *coords[1].iter().max()?);
            let fits = |v: i32| (-0x8000..=0x7FFF).contains(&v);
            let steps_fit = coords.iter().all(|axis| axis.windows(2).all(|w| fits(w[1] - w[0])) && fits(axis[0]));
            if !(fits(min_x) && fits(max_x) && fits(min_y) && fits(max_y) && steps_fit) {
                return None; // the format keeps coordinates and their steps in 16 bits
            }
            contours_out.i16(contours);
            let mut counted = 0;
            for &e in &ends {
                push_255(&mut points_out, e + 1 - counted);
                counted = e + 1;
            }
            let (mut x, mut y) = (0, 0);
            for (i, &f) in flags.iter().enumerate() {
                encode_triplet(coords[0][i] - x, coords[1][i] - y, f & 1 != 0, &mut flags_out, &mut glyph_out);
                (x, y) = (coords[0][i], coords[1][i]);
            }
            push_255(&mut glyph_out, instructions.len());
            instructions_out.extend_from_slice(instructions);
            let computed = [min_x, min_y, max_x, max_y].map(|v| v as i16);
            if computed != bbox {
                explicit_box(g, bbox, &mut bitmap, &mut bbox_values);
            }
            if flags[0] & 0x40 != 0 {
                overlap[g >> 3] |= 0x80 >> (g & 7);
                any_overlap = true;
            }
        } else if contours == -1 {
            let mut with_instructions = false;
            loop {
                let f = c.u16()?;
                c.skip(2 + if f & 0x0001 != 0 { 4 } else { 2 })?;
                c.skip(match f {
                    f if f & 0x0008 != 0 => 2,
                    f if f & 0x0040 != 0 => 4,
                    f if f & 0x0080 != 0 => 8,
                    _ => 0,
                })?;
                with_instructions |= f & 0x0100 != 0;
                if f & 0x0020 == 0 {
                    break;
                }
            }
            composite_out.extend_from_slice(record.get(10..10 + c.at)?);
            if with_instructions {
                let instructions_len = usize::from(c.u16()?);
                let instructions = c.take(instructions_len)?;
                push_255(&mut glyph_out, instructions.len());
                instructions_out.extend_from_slice(instructions);
            }
            contours_out.i16(-1);
            explicit_box(g, bbox, &mut bitmap, &mut bbox_values);
        } else if contours == 0 {
            contours_out.i16(0); // a header without contours is an empty glyph
        } else {
            return None;
        }
    }
    let mut out = Vec::new();
    for v in [0, u16::from(any_overlap), count as u16, format] {
        out.u16(v);
    }
    let bbox_stream = [bitmap, bbox_values].concat();
    let streams = [&contours_out, &points_out, &flags_out, &glyph_out, &composite_out, &bbox_stream, &instructions_out];
    for s in streams {
        out.u32(u32::try_from(s.len()).ok()?);
    }
    for s in streams {
        out.extend_from_slice(s);
    }
    if any_overlap {
        out.extend(overlap);
    }
    Some(out)
}

/// Wraps a TrueType or CFF font (not a collection) in WOFF 2.0: tables packed together as one
/// Brotli stream (`glyf` and `loca` transformed when [`Woff2Options::transform`] asks and the
/// glyph data allows, else stored as they are), with an optional Brotli-compressed metadata block.
pub fn write_woff2(sfnt: &[u8], opts: &Woff2Options) -> Result<Vec<u8>, String> {
    let (flavor, listed) = sfnt_directory(sfnt)?;
    let mut tables: Vec<(&SfntTable, Option<u8>)> = Vec::with_capacity(listed.len());
    let mut seen = HashSet::new();
    for t in listed.iter().filter(|t| seen.insert(t.tag)) {
        tables.push((t, WOFF2_TAGS.iter().position(|k| **k == t.tag).map(|i| i as u8)));
    }
    // Tag order, but loca right after glyf as the format asks.
    tables.sort_by_key(|(t, _)| t.tag);
    if let (Some(g), Some(l)) = (tables.iter().position(|t| &t.0.tag == b"glyf"), tables.iter().position(|t| &t.0.tag == b"loca")) {
        let loca = tables.remove(l);
        tables.insert(if l > g { g + 1 } else { g }, loca);
    }
    let data_of = |tag: &[u8; 4]| tables.iter().find(|t| &t.0.tag == tag).map(|t| &sfnt[t.0.at..t.0.at + t.0.len]);
    let transformed = match (opts.transform, data_of(b"glyf"), data_of(b"loca"), data_of(b"head"), data_of(b"maxp")) {
        (true, Some(glyf), Some(loca), Some(head), Some(maxp)) => transform_glyf(glyf, loca, head, maxp),
        _ => None,
    };
    let (mut directory, mut stream) = (Vec::new(), Vec::new());
    for (t, known) in &tables {
        let is_glyf = &t.tag == b"glyf" && transformed.is_some();
        let is_loca = &t.tag == b"loca" && transformed.is_some();
        // Transform 0 for transformed glyf and loca; 3 (none) for them untransformed; 0 for the rest.
        let version = if !(is_glyf || is_loca) && matches!(&t.tag, b"glyf" | b"loca") { 3 << 6 } else { 0 };
        directory.push(known.unwrap_or(63) | version);
        if known.is_none() {
            directory.extend_from_slice(&t.tag);
        }
        push_base128(&mut directory, t.len as u32);
        match (&transformed, is_glyf, is_loca) {
            (Some(packed), true, _) => {
                push_base128(&mut directory, packed.len() as u32);
                stream.extend_from_slice(packed);
            }
            (_, _, true) => push_base128(&mut directory, 0), // the loca is rebuilt from the glyf
            _ => stream.extend_from_slice(&sfnt[t.at..t.at + t.len]),
        }
    }
    let packed = brotli_encode(&stream, opts.quality)?;
    let meta = opts.meta.as_ref().and_then(meta_xml);
    let packed_meta = meta.as_ref().map(|xml| brotli_encode(xml.as_bytes(), opts.quality)).transpose()?;
    let to32 = |v: usize| u32::try_from(v).map_err(|_| "La fuente es demasiado grande para WOFF2.".to_string());
    let sfnt_size = 12 + 16 * tables.len() + tables.iter().map(|(t, _)| pad4(t.len)).sum::<usize>();
    let packed_at = 48 + directory.len();
    let meta_at = pad4(packed_at + packed.len());
    let total = meta_at + packed_meta.as_ref().map_or(0, |m| pad4(m.len()));
    let revision = tables.iter().find(|t| &t.0.tag == b"head").and_then(|t| rd32(sfnt, t.0.at + 4)).unwrap_or(0x0001_0000);
    let mut out = Vec::with_capacity(total);
    out.tag(b"wOF2");
    out.u32(flavor);
    out.u32(to32(total)?);
    out.u16(tables.len() as u16);
    out.u16(0);
    out.u32(to32(sfnt_size)?);
    out.u32(to32(packed.len())?);
    out.u32(revision); // major and minor version, as the head's fontRevision gives them
    match &packed_meta {
        Some(m) => [to32(meta_at)?, to32(m.len())?, to32(meta.as_ref().map_or(0, String::len))?].iter().for_each(|&v| out.u32(v)),
        None => [0, 0, 0].iter().for_each(|&v| out.u32(v)),
    }
    out.u32(0); // no private data
    out.u32(0);
    out.extend(directory);
    out.extend_from_slice(&packed);
    if let Some(m) = &packed_meta {
        out.resize(meta_at, 0);
        out.extend_from_slice(m);
    }
    out.pad4();
    Ok(out)
}

// ── EOT ─────────────────────────────────────────────────────────────────────────────────────

/// The sfnt inside an Embedded OpenType file. Fonts packed with MicroType Express are refused.
fn unwrap_eot(b: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "El archivo EOT está dañado o incompleto.".to_string();
    let (size, data_size) = (le32(b, 0).ok_or_else(bad)? as usize, le32(b, 4).ok_or_else(bad)? as usize);
    let (version, flags) = (le32(b, 8).ok_or_else(bad)?, le32(b, 12).ok_or_else(bad)?);
    if le16(b, 34) != Some(0x504C) || !matches!(version, 0x0001_0000 | 0x0002_0001 | 0x0002_0002) {
        return Err(bad());
    }
    if flags & 0x4 != 0 {
        return Err("Esta fuente EOT está comprimida con MicroType Express, un formato que PressCraft no abre. \
                    Conviértela antes a TTF o WOFF (por ejemplo con eot2ttf, de libeot, o con un conversor en línea) y vuelve a abrirla."
            .into());
    }
    if size > b.len() || data_size > size || data_size < 12 {
        return Err(bad());
    }
    // The font data are the last bytes of the file, whatever the header's version adds before them.
    let mut data = b[size - data_size..size].to_vec();
    if flags & 0x1000_0000 != 0 {
        data.iter_mut().for_each(|v| *v ^= 0x50); // XOR-obfuscated
    }
    if !matches!(&data[..4], b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err(bad());
    }
    Ok(data)
}

/// Wraps a TrueType or CFF font in Embedded OpenType, version 0x00020001 and uncompressed.
/// `root_urls` are the sites allowed to use it (empty: any).
pub fn write_eot(sfnt: &[u8], root_urls: &[String]) -> Result<Vec<u8>, String> {
    sfnt_directory(sfnt)?;
    let face = Face::parse(sfnt, 0).map_err(|_| "La fuente no es válida.".to_string())?;
    let table = |tag: &[u8; 4]| face.raw_face().table(Tag::from_bytes(tag)).unwrap_or_default();
    let (os2, head) = (table(b"OS/2"), table(b"head"));
    let text = |id| read_name(&face, id).unwrap_or_default();
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().take(0x7FFF).flat_map(u16::to_le_bytes).collect() };
    let mut roots = String::new();
    for (i, url) in root_urls.iter().map(|u| u.trim()).filter(|u| !u.is_empty()).enumerate() {
        if i > 0 {
            roots.push('\0'); // the sites are separated by a null character
        }
        roots.push_str(url);
    }
    let le = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    let mut h = Vec::new();
    le(&mut h, 0); // EOTSize, set below
    le(&mut h, u32::try_from(sfnt.len()).map_err(|_| "La fuente es demasiado grande para EOT.".to_string())?);
    le(&mut h, 0x0002_0001);
    le(&mut h, 0); // flags: not compressed, not obfuscated
    h.extend_from_slice(os2.get(32..42).unwrap_or(&[0; 10])); // PANOSE
    let italic = rd16(os2, 62).is_some_and(|s| s & 1 != 0) || rd16(head, 44).is_some_and(|m| m & 2 != 0);
    h.extend([1, u8::from(italic)]); // DEFAULT_CHARSET, italic
    le(&mut h, u32::from(rd16(os2, 4).unwrap_or(400)));
    h.extend_from_slice(&rd16(os2, 8).unwrap_or(0).to_le_bytes()); // fsType
    h.extend_from_slice(&0x504Cu16.to_le_bytes()); // magic number
    for k in 0..4 {
        le(&mut h, rd32(os2, 42 + 4 * k).unwrap_or(0)); // Unicode ranges
    }
    for k in 0..2 {
        le(&mut h, rd32(os2, 78 + 4 * k).unwrap_or(0)); // code page ranges
    }
    le(&mut h, rd32(head, 8).unwrap_or(0)); // checkSumAdjustment
    [0; 4].iter().for_each(|&v| le(&mut h, v)); // reserved
    for s in [text(1), text(2), text(5), text(4), roots] {
        let bytes = utf16(&s);
        h.extend_from_slice(&0u16.to_le_bytes()); // padding
        h.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        h.extend(bytes);
    }
    h.extend_from_slice(sfnt);
    let total = u32::try_from(h.len()).map_err(|_| "La fuente es demasiado grande para EOT.".to_string())?;
    h[..4].copy_from_slice(&total.to_le_bytes());
    Ok(h)
}

// ── Shared by the outline-based readers ─────────────────────────────────────────────────────

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// A number for SVG and XML output: three decimals at most, none when whole.
fn fmt_num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() {
        return format!("{}", r as i64);
    }
    let mut s = format!("{r:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    s
}

/// SVG path data of an outline.
fn path_data(path: &BezPath) -> String {
    let n = |v: f64| fmt_num(v);
    let mut d = String::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => d += &format!("M{} {}", n(p.x), n(p.y)),
            PathEl::LineTo(p) => d += &format!("L{} {}", n(p.x), n(p.y)),
            PathEl::QuadTo(a, p) => d += &format!("Q{} {} {} {}", n(a.x), n(a.y), n(p.x), n(p.y)),
            PathEl::CurveTo(a, b, p) => {
                d += &format!("C{} {} {} {} {} {}", n(a.x), n(a.y), n(b.x), n(b.y), n(p.x), n(p.y));
            }
            PathEl::ClosePath => d.push('Z'),
        }
    }
    d
}

/// The path with every sub-path closed, or an empty one when a coordinate is not a sane number.
fn tidy_outline(path: &BezPath) -> BezPath {
    let sane = |p: Point| p.x.is_finite() && p.y.is_finite() && p.x.abs() < 1e6 && p.y.abs() < 1e6;
    let mut out = BezPath::new();
    let mut open = false;
    for el in path.elements() {
        let ok = match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => sane(p),
            PathEl::QuadTo(a, p) => sane(a) && sane(p),
            PathEl::CurveTo(a, b, p) => sane(a) && sane(b) && sane(p),
            PathEl::ClosePath => true,
        };
        if !ok {
            return BezPath::new();
        }
        match *el {
            PathEl::MoveTo(_) if open => {
                out.close_path();
                out.push(*el);
            }
            PathEl::MoveTo(_) => {
                out.push(*el);
                open = true;
            }
            PathEl::ClosePath => {
                if open {
                    out.close_path();
                }
                open = false;
            }
            _ if !open => {} // drawing before any move is dropped
            _ => out.push(*el),
        }
    }
    if open {
        out.close_path();
    }
    out
}

/// The bounding box of the glyph mapped to `c`, if it has an outline.
fn glyph_box(glyphs: &[Glyph], c: char) -> Option<Rect> {
    let g = glyphs.iter().find(|g| g.unicodes.contains(&(c as u32)))?;
    g.outline.segments().next().map(|_| g.outline.bounding_box())
}

/// Fills the metrics a source format leaves out (x-height, cap height, ascender, descender, line
/// gap, underline, weight, width) from the glyphs, or the usual proportions of the em.
fn fill_metrics(info: &mut FontInfo, glyphs: &[Glyph]) {
    let em = f64::from(info.upm.max(16));
    let at = |k: f64| (em * k).round() as i16;
    let round = |v: f64| v.round().clamp(-32768.0, 32767.0) as i16;
    if info.x_height == 0 {
        info.x_height = glyph_box(glyphs, 'x').filter(|b| b.y1 > 0.0).map_or(at(0.5), |b| round(b.y1));
    }
    if info.cap_height == 0 {
        info.cap_height = glyph_box(glyphs, 'H').filter(|b| b.y1 > 0.0).map_or(at(0.7), |b| round(b.y1));
    }
    if info.ascender == 0 {
        let top = ['b', 'd', 'f', 'h', 'k', 'l'].iter().filter_map(|&c| glyph_box(glyphs, c)).map(|b| b.y1).reduce(f64::max);
        info.ascender = top.map_or(at(0.8), |t| round(t).max(at(0.8)));
    }
    if info.descender == 0 {
        let bottom = ['g', 'j', 'p', 'q', 'y'].iter().filter_map(|&c| glyph_box(glyphs, c)).map(|b| b.y0).reduce(f64::min);
        info.descender = bottom.map_or(at(-0.2), |b| round(b).min(at(-0.2)));
    }
    if info.line_gap == 0 {
        info.line_gap = (at(1.2) - (info.ascender - info.descender)).max(0);
    }
    if info.underline_thickness == 0 {
        info.underline_thickness = at(0.05).max(1);
    }
    if info.underline_position == 0 {
        info.underline_position = at(-0.1);
    }
    if info.weight == 0 {
        info.weight = weight_from_style(&info.style);
    }
    if info.width == 0 {
        info.width = 5;
    }
}

/// A number read from a file as a 16-bit advance width.
fn to_advance(v: f64) -> u16 {
    if v.is_finite() { v.round().clamp(0.0, 65535.0) as u16 } else { 0 }
}

// ── SVG fonts ───────────────────────────────────────────────────────────────────────────────

fn xml_options<'a>() -> roxmltree::ParsingOptions<'a> {
    roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 5_000_000, ..Default::default() }
}

fn xml_text(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

fn is_element(n: roxmltree::Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

fn svg_attr<'a>(n: roxmltree::Node<'a, '_>, key: &str) -> Option<&'a str> {
    n.attribute(key).map(str::trim).filter(|v| !v.is_empty())
}

fn svg_num(n: roxmltree::Node, key: &str) -> Option<f64> {
    svg_attr(n, key)?.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn svg_font_count(bytes: &[u8]) -> u32 {
    let text = xml_text(bytes);
    roxmltree::Document::parse_with_options(&text, xml_options())
        .map_or(0, |d| d.descendants().filter(|n| is_element(*n, "font")).count() as u32)
}

/// The outline of an SVG path (y already points up in SVG fonts); a damaged path gives none.
fn svg_outline(d: &str) -> BezPath {
    if d.len() > (1 << 20) {
        return BezPath::new();
    }
    BezPath::from_svg(d).map_or_else(|_| BezPath::new(), |p| tidy_outline(&p))
}

/// Glyph indices a kerning side names: `u` is a list of characters and `U+` ranges, `g` of glyph
/// names.
fn svg_kern_side(u: Option<&str>, g: Option<&str>, by_char: &HashMap<u32, usize>, by_name: &HashMap<String, usize>) -> Vec<usize> {
    let mut out = BTreeSet::new();
    for item in u.into_iter().flat_map(|u| if u.chars().count() == 1 { vec![u] } else { u.split(',').collect() }) {
        if let Some(range) = item.trim().strip_prefix("U+") {
            let (lo, hi) = range.split_once('-').unwrap_or((range, range));
            let parse = |s: &str, fill: char| u32::from_str_radix(&s.replace('?', &fill.to_string()), 16).ok();
            let (Some(lo), Some(hi)) = (parse(lo, '0'), parse(hi, 'F')) else { continue };
            if (hi.saturating_sub(lo) as usize) < by_char.len() {
                out.extend((lo..=hi).filter_map(|c| by_char.get(&c)));
            } else {
                out.extend(by_char.iter().filter(|(&c, _)| (lo..=hi).contains(&c)).map(|(_, i)| i));
            }
        } else {
            out.extend(item.chars().filter_map(|c| by_char.get(&(c as u32))));
        }
    }
    for name in g.into_iter().flat_map(|g| g.split(',')) {
        out.extend(by_name.get(name.trim()));
    }
    out.into_iter().collect()
}

/// Reads the `index`-th `<font>` of an SVG file: its `<font-face>` metrics, `<missing-glyph>`,
/// `<glyph>`s (several characters in `unicode` make a ligature) and `<hkern>`s.
fn read_svg_font(bytes: &[u8], index: u32) -> Result<FontData, String> {
    let text = xml_text(bytes);
    let doc = roxmltree::Document::parse_with_options(&text, xml_options()).map_err(|e| format!("El SVG está mal formado: {e}"))?;
    let font = doc.descendants().filter(|n| is_element(*n, "font")).nth(index as usize);
    let font = font.ok_or("Este SVG no contiene ninguna fuente (<font>).")?;
    let face = font.children().find(|n| is_element(*n, "font-face"));
    let face_num = |key: &str| face.and_then(|f| svg_num(f, key));
    let face_attr = |key: &str| face.and_then(|f| svg_attr(f, key));

    let upm = face_num("units-per-em").unwrap_or(1000.0).round().clamp(16.0, 16384.0) as u16;
    let ascent = face_num("ascent");
    let descent = face_num("descent").map(f64::abs).or_else(|| ascent.map(|a| (f64::from(upm) - a).max(0.0)));
    let weight = match face_attr("font-weight").and_then(|w| w.split([' ', ',']).next()) {
        None | Some("normal" | "all") => 400,
        Some("bold") => 700,
        Some(n) => n.parse::<u16>().unwrap_or(400).clamp(1, 1000),
    };
    let italic = face_attr("font-style").is_some_and(|s| s.contains("italic") || s.contains("oblique"));
    let style = match (weight, italic) {
        (400, true) => "Italic".to_string(),
        (_, true) => format!("{} Italic", weight_name(weight)),
        _ => weight_name(weight).to_string(),
    };
    let family = face_attr("font-family")
        .and_then(|f| f.split(',').next())
        .map(|f| f.trim().trim_matches(['"', '\'']).trim().to_string())
        .filter(|f| !f.is_empty())
        .or_else(|| svg_attr(font, "id").map(str::to_string))
        .unwrap_or_else(|| "Untitled".to_string());
    let width = match face_attr("font-stretch") {
        Some("ultra-condensed") => 1,
        Some("extra-condensed") => 2,
        Some("condensed") => 3,
        Some("semi-condensed") => 4,
        Some("semi-expanded") => 6,
        Some("expanded") => 7,
        Some("extra-expanded") => 8,
        Some("ultra-expanded") => 9,
        _ => 5,
    };
    let mut info = FontInfo {
        family,
        style,
        version: "1.000".to_string(),
        upm,
        ascender: ascent.map_or(0, |a| a.round().clamp(-32768.0, 32767.0) as i16),
        descender: descent.map_or(0, |d| -d.round().clamp(0.0, 32767.0) as i16),
        x_height: face_num("x-height").map_or(0, |v| v.round().clamp(0.0, 32767.0) as i16),
        cap_height: face_num("cap-height").map_or(0, |v| v.round().clamp(0.0, 32767.0) as i16),
        italic_angle: face_num("slope").map_or(0.0, |v| v.clamp(-89.0, 89.0) as f32),
        weight,
        width,
        underline_position: face_num("underline-position").map_or(0, |v| v.round().clamp(-32768.0, 32767.0) as i16),
        underline_thickness: face_num("underline-thickness").map_or(0, |v| v.round().clamp(0.0, 32767.0) as i16),
        ..Default::default()
    };

    let default_advance = svg_num(font, "horiz-adv-x");
    let advance_of = |n: roxmltree::Node| to_advance(svg_num(n, "horiz-adv-x").or(default_advance).unwrap_or(0.0));
    let mut notdef: Option<Glyph> = None;
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let (mut by_name, mut by_char): (HashMap<String, usize>, HashMap<u32, usize>) = (HashMap::new(), HashMap::new());
    let (mut sequences, mut kerns, mut used) = (Vec::<(Vec<u32>, usize)>::new(), Vec::new(), HashSet::new());
    for n in font.children().filter(|n| n.is_element()) {
        match n.tag_name().name() {
            "missing-glyph" if notdef.is_none() => {
                let outline = svg_outline(svg_attr(n, "d").unwrap_or(""));
                notdef = Some(Glyph { name: ".notdef".into(), unicodes: Vec::new(), advance: advance_of(n), outline });
            }
            "hkern" if kerns.len() < 200_000 => {
                let side = |k: &str| svg_attr(n, k).map(str::to_string);
                kerns.push((side("u1"), side("u2"), side("g1"), side("g2"), svg_num(n, "k").unwrap_or(0.0)));
            }
            "glyph" if glyphs.len() < MAX_GLYPHS && svg_attr(n, "orientation") != Some("v") => {
                let chars: Vec<u32> = n.attribute("unicode").map(|u| u.chars().map(|c| c as u32).collect()).unwrap_or_default();
                // Positional forms (initial, medial, final) are alternates: they claim no character.
                let claims = svg_attr(n, "arabic-form").is_none_or(|f| f == "isolated");
                let d = svg_attr(n, "d").unwrap_or("").to_string();
                let advance = advance_of(n);
                let name = match (svg_attr(n, "glyph-name"), chars.as_slice()) {
                    (Some(name), _) => name.to_string(),
                    (None, [c]) => char::from_u32(*c).map_or_else(String::new, glyph_name_for),
                    _ => String::new(),
                };
                if name == ".notdef" {
                    notdef.get_or_insert(Glyph { name, unicodes: Vec::new(), advance, outline: svg_outline(&d) });
                    continue;
                }
                // The same glyph under another character or as a ligature is one more mapping.
                let alias = by_name.get(&name).copied().filter(|&i| !name.is_empty() && paths[i] == d && glyphs[i].advance == advance);
                let i = match alias {
                    Some(i) => i,
                    None => {
                        let name = if name.is_empty() { format!("glyph{}", glyphs.len() + 1) } else { name };
                        let name = unique_name(&name, &mut used, usize::MAX);
                        by_name.insert(name.clone(), glyphs.len());
                        glyphs.push(Glyph { name, unicodes: Vec::new(), advance, outline: svg_outline(&d) });
                        paths.push(d);
                        glyphs.len() - 1
                    }
                };
                match chars.as_slice() {
                    [c] if claims && !by_char.contains_key(c) => {
                        by_char.insert(*c, i);
                        glyphs[i].unicodes.push(*c);
                    }
                    [_, _, ..] if claims => sequences.push((chars, i)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let mut ligatures = Vec::new();
    for (chars, i) in sequences {
        let parts: Option<Vec<String>> = chars.iter().map(|c| by_char.get(c).map(|&k| glyphs[k].name.clone())).collect();
        if let Some(parts) = parts {
            ligatures.push((parts, glyphs[i].name.clone()));
        }
    }
    let mut kerning = Vec::new();
    let mut seen = HashSet::new();
    let mut work = 0usize; // pairs looked at, so rules that add nothing cannot keep this busy
    'kerns: for (u1, u2, g1, g2, k) in &kerns {
        let value = (-k).round().clamp(-32768.0, 32767.0) as i16;
        if value == 0 {
            continue;
        }
        let left = svg_kern_side(u1.as_deref(), g1.as_deref(), &by_char, &by_name);
        let right = svg_kern_side(u2.as_deref(), g2.as_deref(), &by_char, &by_name);
        work += 1 + left.len().min(1 << 16) + right.len().min(1 << 16);
        for &l in &left {
            for &r in &right {
                work += 1;
                if kerning.len() >= MAX_EXPANDED_PAIRS || work > 20 * MAX_EXPANDED_PAIRS {
                    break 'kerns;
                }
                if seen.insert((l, r)) {
                    kerning.push((glyphs[l].name.clone(), glyphs[r].name.clone(), value));
                }
            }
        }
    }
    glyphs.insert(0, notdef.unwrap_or_else(|| Glyph { name: ".notdef".into(), advance: upm / 2, ..Glyph::default() }));
    fill_metrics(&mut info, &glyphs);
    Ok(FontData { info, glyphs, kerning, ligatures })
}

/// The `unicode` attribute text for code points: printable ASCII as is, the rest as references;
/// None when one cannot be written in XML.
fn svg_unicode(cps: &[u32]) -> Option<String> {
    let mut s = String::new();
    for &cp in cps {
        let c = char::from_u32(cp).filter(|&c| is_xml_char(c))?;
        if c.is_ascii_graphic() || c == ' ' {
            s += &xml_escape(&c.to_string());
        } else {
            s += &format!("&#x{cp:X};");
        }
    }
    (!s.is_empty()).then_some(s)
}

/// Writes the font as an SVG font (`<font>` with one `<glyph>` per glyph and character; a ligature
/// gets one more element whose `unicode` is its character sequence). `kerning` adds the pairs as
/// `<hkern g1 g2 k>` (k is positive when the glyphs come closer).
pub fn write_svg_font(f: &FontData, kerning: bool) -> String {
    let info = effective_info(f).unwrap_or_else(|_| FontInfo::new(&f.info.family, &f.info.style));
    let style = style_names(&info);
    let advances: Vec<u16> = f.glyphs.iter().map(|g| g.advance).collect();
    let default_advance = cff_widths(&advances).0;
    let mut s = String::from(
        "<?xml version=\"1.0\" standalone=\"no\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
         \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\">\n",
    );
    if !info.copyright.trim().is_empty() {
        s += &format!("<metadata>{}</metadata>\n", xml_escape(info.copyright.trim()));
    }
    s += &format!("<defs>\n<font id=\"{}\" horiz-adv-x=\"{default_advance}\">\n", xml_escape(&style.postscript));
    s += &format!(
        "<font-face font-family=\"{}\" font-weight=\"{}\" font-style=\"{}\" units-per-em=\"{}\" ascent=\"{}\" descent=\"{}\" \
         x-height=\"{}\" cap-height=\"{}\" underline-position=\"{}\" underline-thickness=\"{}\"",
        xml_escape(&info.family),
        info.weight,
        if style.oblique { "oblique" } else if style.italic { "italic" } else { "normal" },
        info.upm,
        info.ascender,
        info.descender,
        info.x_height,
        info.cap_height,
        info.underline_position,
        info.underline_thickness,
    );
    if info.italic_angle != 0.0 {
        s += &format!(" slope=\"{}\"", info.italic_angle);
    }
    s += " />\n";

    let blank = Glyph { name: ".notdef".into(), advance: info.upm / 2, ..Glyph::default() };
    let notdef = f.glyphs.iter().find(|g| g.name == ".notdef").unwrap_or(&blank);
    let d = path_data(&tidy_outline(&notdef.outline));
    s += &format!("<missing-glyph horiz-adv-x=\"{}\"{} />\n", notdef.advance, if d.is_empty() { String::new() } else { format!(" d=\"{d}\"") });

    let first_char: HashMap<&str, u32> = f.glyphs.iter().filter_map(|g| Some((g.name.as_str(), *g.unicodes.first()?))).collect();
    let mut sequences: HashMap<&str, Vec<String>> = HashMap::new();
    for (parts, lig) in &f.ligatures {
        let cps: Option<Vec<u32>> = parts.iter().map(|p| first_char.get(p.as_str()).copied()).collect();
        if let Some(u) = cps.filter(|c| c.len() >= 2).and_then(|c| svg_unicode(&c)) {
            sequences.entry(lig.as_str()).or_default().push(u);
        }
    }
    for g in f.glyphs.iter().filter(|g| g.name != ".notdef") {
        let mut uni: Vec<Option<String>> = g.unicodes.iter().filter_map(|&cp| svg_unicode(&[cp])).map(Some).collect();
        uni.extend(sequences.get(g.name.as_str()).into_iter().flatten().cloned().map(Some));
        if uni.is_empty() {
            uni.push(None);
        }
        let d = path_data(&tidy_outline(&g.outline));
        for u in uni {
            s += &format!("<glyph glyph-name=\"{}\"", xml_escape(&g.name));
            if let Some(u) = u {
                s += &format!(" unicode=\"{u}\"");
            }
            if i32::from(g.advance) != default_advance {
                s += &format!(" horiz-adv-x=\"{}\"", g.advance);
            }
            if !d.is_empty() {
                s += &format!(" d=\"{d}\"");
            }
            s += " />\n";
        }
    }
    if kerning {
        let names: HashSet<&str> = f.glyphs.iter().map(|g| g.name.as_str()).collect();
        for (l, r, v) in f.kerning.iter().filter(|k| k.2 != 0 && names.contains(k.0.as_str()) && names.contains(k.1.as_str())) {
            s += &format!("<hkern g1=\"{}\" g2=\"{}\" k=\"{}\" />\n", xml_escape(l), xml_escape(r), -i32::from(*v));
        }
    }
    s += "</font>\n</defs>\n</svg>\n";
    s
}

// ── PostScript Type 1 ───────────────────────────────────────────────────────────────────────

const T1_C1: u16 = 52845;
const T1_C2: u16 = 22719;
/// Key of the eexec cipher and of the charstring cipher.
const T1_EEXEC_KEY: u16 = 55665;
const T1_CHARSTRING_KEY: u16 = 4330;
/// Charstring instructions one glyph may run, against loops in damaged fonts.
const T1_MAX_STEPS: usize = 200_000;
/// Charstring instructions all the glyphs of a font may run together.
const T1_TOTAL_STEPS: usize = 40_000_000;

/// Decrypts Type 1 data (eexec or charstring cipher), dropping the first `skip` plain bytes.
fn t1_decrypt(data: &[u8], key: u16, skip: usize) -> Vec<u8> {
    let mut r = key;
    let mut out = Vec::with_capacity(data.len().saturating_sub(skip));
    for (i, &c) in data.iter().enumerate() {
        if i >= skip {
            out.push(c ^ (r >> 8) as u8);
        }
        r = u16::from(c).wrapping_add(r).wrapping_mul(T1_C1).wrapping_add(T1_C2);
    }
    out
}

/// Encrypts `prefix` (the filler bytes the cipher wants first) and `data`.
fn t1_encrypt(data: &[u8], key: u16, prefix: &[u8]) -> Vec<u8> {
    let mut r = key;
    let mut out = Vec::with_capacity(prefix.len() + data.len());
    for &p in prefix.iter().chain(data) {
        let c = p ^ (r >> 8) as u8;
        r = u16::from(c).wrapping_add(r).wrapping_mul(T1_C1).wrapping_add(T1_C2);
        out.push(c);
    }
    out
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The clear-text part and the encrypted part (raw bytes, from hex when written as hex) of a
/// Type 1 font file, PFA or PFB.
fn t1_split(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let bad = || "El archivo Type 1 está dañado o incompleto.".to_string();
    if bytes.first() == Some(&0x80) {
        // PFB: segments of 0x80, a type (1 text, 2 binary, 3 end) and a little-endian length.
        let (mut clear, mut secret, mut at) = (Vec::new(), Vec::new(), 0usize);
        while bytes.get(at) == Some(&0x80) {
            let kind = *bytes.get(at + 1).ok_or_else(bad)?;
            if kind == 3 {
                break;
            }
            let len = le32(bytes, at + 2).ok_or_else(bad)? as usize;
            let end = (at + 6).checked_add(len).ok_or_else(bad)?;
            let part = bytes.get(at + 6..end).ok_or_else(bad)?;
            match kind {
                1 if secret.is_empty() => clear.extend_from_slice(part),
                2 => secret.extend_from_slice(part),
                _ => {} // the trailer of zeros
            }
            at = end;
        }
        return Ok((clear, secret));
    }
    let word = find_bytes(bytes, b"currentfile eexec").map(|i| i + 17).or_else(|| find_bytes(bytes, b"eexec").map(|i| i + 5));
    let Some(mut at) = word else {
        return Ok((bytes.to_vec(), Vec::new())); // a font without an encrypted part
    };
    let clear = bytes[..at].to_vec();
    while bytes.get(at).is_some_and(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')) {
        at += 1;
    }
    let rest = &bytes[at..];
    if rest.len() >= 4 && rest[..4].iter().all(u8::is_ascii_hexdigit) {
        let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        let (mut secret, mut high) = (Vec::with_capacity(rest.len() / 2), None);
        for &c in rest {
            if let Some(d) = digit(c) {
                match high.take() {
                    Some(h) => secret.push(h << 4 | d),
                    None => high = Some(d),
                }
            } else if !matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
                break;
            }
        }
        return Ok((clear, secret));
    }
    Ok((clear, rest.to_vec()))
}

/// A token of PostScript text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok<'a> {
    /// `/name`, without the slash.
    Name(&'a [u8]),
    /// A bare word: an operator, a name or a number.
    Word(&'a [u8]),
    /// The raw text of a `(…)` or `<…>` string.
    Str(&'a [u8]),
    Open(u8),
    Close(u8),
}

struct Lex<'a> {
    d: &'a [u8],
    at: usize,
}

fn is_ps_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0)
}

fn is_ps_delimiter(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

impl<'a> Lex<'a> {
    fn new(d: &'a [u8]) -> Self {
        Lex { d, at: 0 }
    }

    fn next(&mut self) -> Option<Tok<'a>> {
        loop {
            let c = *self.d.get(self.at)?;
            if is_ps_space(c) {
                self.at += 1;
            } else if c == b'%' {
                while self.d.get(self.at).is_some_and(|&c| c != b'\n' && c != b'\r') {
                    self.at += 1;
                }
            } else {
                break;
            }
        }
        let c = self.d[self.at];
        let regular = |c: &u8| !is_ps_space(*c) && !is_ps_delimiter(*c);
        match c {
            b'/' => {
                let start = self.at + 1;
                self.at = start;
                while self.d.get(self.at).is_some_and(regular) {
                    self.at += 1;
                }
                Some(Tok::Name(&self.d[start..self.at]))
            }
            b'(' => {
                let (start, mut depth, mut i) = (self.at + 1, 1, self.at + 1);
                while i < self.d.len() {
                    match self.d[i] {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                let end = i.min(self.d.len());
                self.at = (i + 1).min(self.d.len());
                Some(Tok::Str(&self.d[start..end]))
            }
            b'<' if self.d.get(self.at + 1) == Some(&b'<') => {
                self.at += 2;
                Some(Tok::Word(b"<<"))
            }
            b'<' => {
                let start = self.at + 1;
                let end = self.d[start..].iter().position(|&c| c == b'>').map_or(self.d.len(), |p| start + p);
                self.at = (end + 1).min(self.d.len());
                Some(Tok::Str(&self.d[start..end]))
            }
            b'>' if self.d.get(self.at + 1) == Some(&b'>') => {
                self.at += 2;
                Some(Tok::Word(b">>"))
            }
            b'>' | b')' => {
                self.at += 1;
                self.next()
            }
            b'[' | b'{' => {
                self.at += 1;
                Some(Tok::Open(c))
            }
            b']' | b'}' => {
                self.at += 1;
                Some(Tok::Close(c))
            }
            _ => {
                let start = self.at;
                while self.d.get(self.at).is_some_and(regular) {
                    self.at += 1;
                }
                Some(Tok::Word(&self.d[start..self.at]))
            }
        }
    }

    /// The `n` bytes of binary data after an `RD` word (one separator byte comes first).
    fn binary(&mut self, n: usize) -> Option<&'a [u8]> {
        let start = self.at.checked_add(1)?;
        let data = self.d.get(start..start.checked_add(n)?)?;
        self.at = start + n;
        Some(data)
    }

    /// The next token as a number.
    fn number(&mut self) -> Option<f64> {
        match self.next()? {
            Tok::Word(w) => ps_number(w),
            _ => None,
        }
    }
}

fn ps_number(w: &[u8]) -> Option<f64> {
    let s = std::str::from_utf8(w).ok()?;
    if let Some((base, digits)) = s.split_once('#') {
        let base: u32 = base.parse().ok().filter(|b| (2..=36).contains(b))?;
        return i64::from_str_radix(digits, base).ok().map(|v| v as f64);
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The bytes of a PostScript string literal with its escapes resolved, read as Latin 1.
fn ps_string(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        let c = raw[i];
        i += 1;
        if c != b'\\' {
            out.push(char::from(c));
            continue;
        }
        let Some(&e) = raw.get(i) else { break };
        i += 1;
        match e {
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'\r' => {
                if raw.get(i) == Some(&b'\n') {
                    i += 1;
                }
            }
            b'\n' => {}
            b'0'..=b'7' => {
                let mut v = u32::from(e - b'0');
                for _ in 0..2 {
                    match raw.get(i) {
                        Some(&d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            i += 1;
                        }
                        _ => break,
                    }
                }
                out.push(char::from_u32(v & 0xFF).unwrap_or('?'));
            }
            other => out.push(char::from(other)),
        }
    }
    out
}

/// What the clear-text part of a Type 1 font says.
struct T1Head {
    family: String,
    full: String,
    weight: String,
    version: String,
    notice: String,
    angle: f64,
    underline_position: f64,
    underline_thickness: f64,
    matrix: [f64; 6],
    /// Code → glyph name from a custom Encoding array; None for StandardEncoding.
    encoding: Option<Vec<(u8, String)>>,
    /// The blend weights of a Multiple Master font (one per master); empty otherwise.
    weights: Vec<f64>,
}

fn t1_head(clear: &[u8]) -> T1Head {
    let mut h = T1Head {
        family: String::new(),
        full: String::new(),
        weight: String::new(),
        version: String::new(),
        notice: String::new(),
        angle: 0.0,
        underline_position: 0.0,
        underline_thickness: 0.0,
        matrix: [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
        encoding: None,
        weights: Vec::new(),
    };
    let mut lex = Lex::new(clear);
    while let Some(tok) = lex.next() {
        let Tok::Name(key) = tok else { continue };
        let text = |lex: &mut Lex| match lex.next() {
            Some(Tok::Str(s)) => ps_string(s).trim().to_string(),
            _ => String::new(),
        };
        match key {
            b"FamilyName" => h.family = text(&mut lex),
            b"FullName" => h.full = text(&mut lex),
            b"Weight" => h.weight = text(&mut lex),
            b"version" => h.version = text(&mut lex),
            b"Notice" => h.notice = text(&mut lex),
            b"ItalicAngle" => h.angle = lex.number().unwrap_or(0.0),
            b"UnderlinePosition" => h.underline_position = lex.number().unwrap_or(0.0),
            b"UnderlineThickness" => h.underline_thickness = lex.number().unwrap_or(0.0),
            b"WeightVector" => {
                if matches!(lex.next(), Some(Tok::Open(_))) {
                    h.weights = std::iter::from_fn(|| lex.number()).take(16).collect();
                }
            }
            b"FontMatrix" => {
                if matches!(lex.next(), Some(Tok::Open(_))) {
                    let values: Vec<f64> = (0..6).filter_map(|_| lex.number()).collect();
                    if let Ok(m) = <[f64; 6]>::try_from(values) {
                        if m[0] != 0.0 || m[1] != 0.0 {
                            h.matrix = m;
                        }
                    }
                }
            }
            b"Encoding" => match lex.next() {
                Some(Tok::Word(b"StandardEncoding")) => h.encoding = None,
                _ => {
                    let mut map = Vec::new();
                    while let Some(t) = lex.next() {
                        match t {
                            Tok::Word(b"dup") => {
                                let code = lex.number().filter(|c| (0.0..256.0).contains(c));
                                if let (Some(code), Some(Tok::Name(n))) = (code, lex.next()) {
                                    map.push((code as u8, String::from_utf8_lossy(n).into_owned()));
                                }
                            }
                            Tok::Word(b"def" | b"readonly") if !map.is_empty() => break,
                            _ => {}
                        }
                        if map.len() > 256 {
                            break;
                        }
                    }
                    h.encoding = Some(map);
                }
            },
            _ => {}
        }
    }
    h
}

/// The private dictionary of a Type 1 font: subroutines and glyph programs, decrypted.
struct T1Private {
    subrs: Vec<Vec<u8>>,
    chars: Vec<(String, Vec<u8>)>,
}

fn t1_private(d: &[u8]) -> Result<T1Private, String> {
    let bad = || "El archivo Type 1 está dañado o incompleto.".to_string();
    let mut lex = Lex::new(d);
    let (mut len_iv, mut raw_subrs, mut raw_chars) = (4i64, Vec::<(usize, &[u8])>::new(), Vec::<(String, &[u8])>::new());
    while let Some(tok) = lex.next() {
        match tok {
            Tok::Name(b"lenIV") => len_iv = lex.number().map_or(4, |v| v as i64),
            Tok::Name(b"Subrs") => {
                lex.next(); // the count
                lex.next(); // array
                loop {
                    let before = lex.at;
                    match lex.next() {
                        Some(Tok::Word(b"dup")) => {
                            // `dup 3 15 RD …` is a subroutine; a `dup` before a name (`dup /CharStrings`) ends the list.
                            let (Some(i), Some(n)) = (lex.number(), lex.number()) else {
                                lex.at = before;
                                break;
                            };
                            lex.next(); // RD
                            if !(0.0..65536.0).contains(&i) || !(0.0..65536.0).contains(&n) {
                                return Err(bad());
                            }
                            raw_subrs.push((i as usize, lex.binary(n as usize).ok_or_else(bad)?));
                        }
                        Some(Tok::Name(_)) | None => {
                            lex.at = before;
                            break;
                        }
                        Some(_) => {}
                    }
                }
            }
            Tok::Name(b"CharStrings") if raw_chars.is_empty() => {
                while let Some(t) = lex.next() {
                    match t {
                        Tok::Name(name) => {
                            let len = lex.number().filter(|n| (0.0..65536.0).contains(n)).ok_or_else(bad)?;
                            lex.next(); // RD
                            let data = lex.binary(len as usize).ok_or_else(bad)?;
                            raw_chars.push((String::from_utf8_lossy(name).into_owned(), data));
                            if raw_chars.len() > MAX_GLYPHS {
                                return Err(bad());
                            }
                        }
                        Tok::Word(b"end") => break,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let plain = |data: &[u8]| if len_iv < 0 { data.to_vec() } else { t1_decrypt(data, T1_CHARSTRING_KEY, len_iv as usize) };
    let mut subrs = Vec::new();
    for (i, data) in raw_subrs {
        if subrs.len() <= i {
            subrs.resize(i + 1, Vec::new());
        }
        subrs[i] = plain(data);
    }
    let chars = raw_chars.into_iter().map(|(n, data)| (n, plain(data))).collect();
    Ok(T1Private { subrs, chars })
}

/// The StandardEncoding name of a character code (the CFF standard strings list them in order).
fn standard_encoding_name(code: u8) -> Option<&'static str> {
    const HIGH: [u8; 54] = [
        161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 177, 178, 179, 180, 182, 183, 184, 185, 186, 187,
        188, 189, 191, 193, 194, 195, 196, 197, 198, 199, 200, 202, 203, 205, 206, 207, 208, 225, 227, 232, 233, 234, 235, 241,
        245, 248, 249, 250, 251,
    ];
    let sid = match code {
        32..=126 => usize::from(code) - 31,
        c => 96 + HIGH.iter().position(|&h| h == c)?,
    };
    CFF_STD_STRINGS.split_whitespace().nth(sid)
}

/// Runs one glyph's Type 1 charstring: moves, lines and curves become a path; flex, hint
/// replacement and `seac` accents are understood.
struct T1Run<'a> {
    chars: &'a HashMap<&'a str, &'a [u8]>,
    subrs: &'a [Vec<u8>],
    /// Multiple Master blend weights (empty for ordinary fonts).
    weights: &'a [f64],
    /// The transient array Multiple Master charstrings compute with.
    transient: [f64; 32],
    stack: Vec<f64>,
    /// Numbers handed over by `callothersubr` for `pop` to take back.
    postscript: Vec<f64>,
    x: f64,
    y: f64,
    sbx: f64,
    width: f64,
    path: BezPath,
    open: bool,
    /// The points of a flex in progress (the first is the reference point).
    flex: Option<Vec<(f64, f64)>>,
    flex_start: (f64, f64),
    /// Added to every point (the place of an accent).
    offset: (f64, f64),
    steps: usize,
    /// The program is damaged past this many steps.
    limit: usize,
    accent_depth: u8,
}

impl<'a> T1Run<'a> {
    fn new(chars: &'a HashMap<&'a str, &'a [u8]>, subrs: &'a [Vec<u8>], weights: &'a [f64]) -> Self {
        T1Run {
            chars,
            subrs,
            weights,
            transient: [0.0; 32],
            stack: Vec::new(),
            postscript: Vec::new(),
            x: 0.0,
            y: 0.0,
            sbx: 0.0,
            width: 0.0,
            path: BezPath::new(),
            open: false,
            flex: None,
            flex_start: (0.0, 0.0),
            offset: (0.0, 0.0),
            steps: 0,
            limit: T1_MAX_STEPS,
            accent_depth: 0,
        }
    }

    fn at(&self, x: f64, y: f64) -> Point {
        Point::new(x + self.offset.0, y + self.offset.1)
    }

    fn close(&mut self) {
        if self.open {
            self.path.close_path();
            self.open = false;
        }
    }

    /// Starts the sub-path a drawing command needs when none is open.
    fn ensure_open(&mut self) {
        if !self.open {
            let p = self.at(self.x, self.y);
            self.path.move_to(p);
            self.open = true;
        }
    }

    fn move_by(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
        if self.flex.is_some() {
            return; // inside a flex the moves only place its points
        }
        self.close();
        if matches!(self.path.elements().last(), Some(PathEl::MoveTo(_))) {
            self.path.pop(); // a move right after a move replaces it
        }
        let p = self.at(self.x, self.y);
        self.path.move_to(p);
        self.open = true;
    }

    fn line_by(&mut self, dx: f64, dy: f64) {
        self.ensure_open();
        self.x += dx;
        self.y += dy;
        let p = self.at(self.x, self.y);
        self.path.line_to(p);
    }

    fn curve_by(&mut self, d: [f64; 6]) {
        self.ensure_open();
        let a = self.at(self.x + d[0], self.y + d[1]);
        let b = self.at(self.x + d[0] + d[2], self.y + d[1] + d[3]);
        self.x += d[0] + d[2] + d[4];
        self.y += d[1] + d[3] + d[5];
        let c = self.at(self.x, self.y);
        self.path.curve_to(a, b, c);
    }

    fn pop(&mut self) -> Option<f64> {
        self.stack.pop()
    }

    /// The last `n` operands in order, removed from the stack.
    fn args<const N: usize>(&mut self) -> Option<[f64; N]> {
        let start = self.stack.len().checked_sub(N)?;
        let a: [f64; N] = self.stack[start..].try_into().ok()?;
        self.stack.clear();
        Some(a)
    }

    /// Runs a charstring; Some(true) when `endchar` or `seac` ended the glyph, Some(false) on
    /// `return`, None when the program is damaged.
    fn run(&mut self, code: &[u8], depth: usize) -> Option<bool> {
        if depth > 16 {
            return None;
        }
        let mut i = 0;
        while i < code.len() {
            self.steps += 1;
            if self.steps > self.limit || self.stack.len() > 96 {
                return None;
            }
            let b = code[i];
            i += 1;
            match b {
                32..=246 => self.stack.push(f64::from(b) - 139.0),
                247..=250 => {
                    let w = *code.get(i)?;
                    i += 1;
                    self.stack.push(f64::from((i32::from(b) - 247) * 256 + i32::from(w) + 108));
                }
                251..=254 => {
                    let w = *code.get(i)?;
                    i += 1;
                    self.stack.push(f64::from(-(i32::from(b) - 251) * 256 - i32::from(w) - 108));
                }
                255 => {
                    let v = i32::from_be_bytes(code.get(i..i + 4)?.try_into().ok()?);
                    i += 4;
                    self.stack.push(f64::from(v));
                }
                1 | 3 => self.stack.clear(), // hstem, vstem
                4 => {
                    let [dy] = self.args()?;
                    self.move_by(0.0, dy);
                }
                5 => {
                    let [dx, dy] = self.args()?;
                    self.line_by(dx, dy);
                }
                6 => {
                    let [dx] = self.args()?;
                    self.line_by(dx, 0.0);
                }
                7 => {
                    let [dy] = self.args()?;
                    self.line_by(0.0, dy);
                }
                8 => {
                    let d = self.args::<6>()?;
                    self.curve_by(d);
                }
                9 => self.close(),
                10 => {
                    let n = self.pop()?;
                    let sub = self.subrs.get(usize::try_from(n as i64).ok()?)?;
                    if self.run(sub, depth + 1)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                12 => {
                    let e = *code.get(i)?;
                    i += 1;
                    if self.escape(e)? {
                        return Some(true);
                    }
                }
                13 => {
                    let [sbx, wx] = self.args()?;
                    (self.sbx, self.width) = (sbx, wx);
                    (self.x, self.y) = (sbx, 0.0);
                }
                14 => {
                    self.close();
                    return Some(true);
                }
                21 => {
                    let [dx, dy] = self.args()?;
                    self.move_by(dx, dy);
                }
                22 => {
                    let [dx] = self.args()?;
                    self.move_by(dx, 0.0);
                }
                30 => {
                    let [dy1, dx2, dy2, dx3] = self.args()?;
                    self.curve_by([0.0, dy1, dx2, dy2, dx3, 0.0]);
                }
                31 => {
                    let [dx1, dx2, dy2, dy3] = self.args()?;
                    self.curve_by([dx1, 0.0, dx2, dy2, 0.0, dy3]);
                }
                _ => self.stack.clear(), // reserved codes
            }
        }
        Some(false)
    }

    /// The two-byte commands (12 n); Some(true) ends the glyph.
    fn escape(&mut self, e: u8) -> Option<bool> {
        match e {
            0..=2 => self.stack.clear(), // dotsection, vstem3, hstem3
            6 => {
                let [asb, adx, ady, base, accent] = self.args()?;
                self.accented(asb, adx, ady, base as u8, accent as u8)?;
                return Some(true);
            }
            7 => {
                let [sbx, sby, wx, _] = self.args()?;
                (self.sbx, self.width) = (sbx, wx);
                (self.x, self.y) = (sbx, sby);
            }
            12 => {
                let b = self.pop()?;
                let a = self.pop()?;
                self.stack.push(if b == 0.0 { 0.0 } else { a / b });
            }
            16 => {
                let number = self.pop()? as i64;
                let count = usize::try_from(self.pop()? as i64).ok()?;
                let start = self.stack.len().checked_sub(count)?;
                let args: Vec<f64> = self.stack.drain(start..).collect();
                match number {
                    1 => {
                        self.flex = Some(Vec::new());
                        self.flex_start = (self.x, self.y);
                    }
                    2 => {
                        let p = (self.x, self.y);
                        self.flex.as_mut()?.push(p);
                    }
                    0 => {
                        let points = self.flex.take()?;
                        if points.len() != 7 {
                            return None;
                        }
                        if !self.open {
                            let p = self.at(self.flex_start.0, self.flex_start.1);
                            self.path.move_to(p);
                            self.open = true;
                        }
                        let q = |k: usize| self.at(points[k].0, points[k].1);
                        let (a, b, c, d, e2, f) = (q(1), q(2), q(3), q(4), q(5), q(6));
                        self.path.curve_to(a, b, c);
                        self.path.curve_to(d, e2, f);
                        (self.x, self.y) = points[6];
                        // The result for the two `pop`s that set the current point.
                        let (x, y) = (args.get(1).copied().unwrap_or(self.x), args.get(2).copied().unwrap_or(self.y));
                        self.postscript = vec![y, x];
                    }
                    3 => self.postscript = vec![args.first().copied().unwrap_or(3.0)], // hint replacement
                    14..=18 => {
                        // Multiple Master blend: k values, each its base plus the weighted deltas.
                        let k = match number {
                            14 => 1,
                            15 => 2,
                            16 => 3,
                            17 => 4,
                            _ => 6,
                        };
                        let masters = self.weights.len().max(1);
                        if args.len() != k * masters {
                            return None;
                        }
                        let blended: Vec<f64> = (0..k)
                            .map(|i| (1..masters).fold(args[i], |v, m| v + args[k + i * (masters - 1) + m - 1] * self.weights[m]))
                            .collect();
                        self.postscript = blended.into_iter().rev().collect(); // the first `pop` gives the first
                    }
                    19 => {
                        let at = usize::try_from(*args.first()? as i64).ok()?;
                        let slots = self.transient.get_mut(at..at + self.weights.len())?;
                        slots.copy_from_slice(self.weights);
                    }
                    20..=23 => {
                        let (a, b) = (*args.first()?, *args.get(1)?);
                        let r = match number {
                            20 => a + b,
                            21 => a - b,
                            22 => a * b,
                            _ if b != 0.0 => a / b,
                            _ => 0.0,
                        };
                        self.postscript = vec![r];
                    }
                    24 => {
                        let at = usize::try_from(*args.get(1)? as i64).ok()?;
                        *self.transient.get_mut(at)? = *args.first()?;
                    }
                    25 => {
                        let at = usize::try_from(*args.first()? as i64).ok()?;
                        self.postscript = vec![*self.transient.get(at)?];
                    }
                    27 => {
                        // <res1> <res2> <val1> <val2>: res1 when val1 <= val2, else res2.
                        let (r1, r2, v1, v2) = (*args.first()?, *args.get(1)?, *args.get(2)?, *args.get(3)?);
                        self.postscript = vec![if v1 <= v2 { r1 } else { r2 }];
                    }
                    28 => self.postscript = vec![0.5], // a "random" number
                    _ => self.postscript.extend(args.iter().rev()),
                }
            }
            17 => {
                let v = self.postscript.pop()?;
                self.stack.push(v);
            }
            33 => {
                let [x, y] = self.args()?;
                (self.x, self.y) = (x, y);
            }
            _ => self.stack.clear(),
        }
        Some(false)
    }

    /// `seac`: an accented letter made of two other glyphs of the font, found by their
    /// StandardEncoding codes. The accent goes at (sbx + adx − asb, ady).
    fn accented(&mut self, asb: f64, adx: f64, ady: f64, base: u8, accent: u8) -> Option<()> {
        if self.accent_depth >= 2 {
            return None;
        }
        self.close();
        let (offset, sbx) = (self.offset, self.sbx);
        for (code, extra) in [(base, (0.0, 0.0)), (accent, (sbx + adx - asb, ady))] {
            let program = *self.chars.get(standard_encoding_name(code)?)?;
            let mut part = T1Run::new(self.chars, self.subrs, self.weights);
            part.offset = (offset.0 + extra.0, offset.1 + extra.1);
            part.steps = self.steps;
            part.limit = self.limit;
            part.accent_depth = self.accent_depth + 1;
            part.run(program, 0)?;
            self.steps = part.steps;
            self.path.extend(part.path.elements().iter().copied());
        }
        Some(())
    }
}

/// Reads a PFA or PFB file: names and metrics from the header, glyphs from the charstrings,
/// code points from glyph names (and a custom Encoding for names the Adobe list lacks).
fn read_type1(bytes: &[u8]) -> Result<FontData, String> {
    let bad = || "El archivo Type 1 está dañado o incompleto.".to_string();
    if bytes.len() > MAX_FONT_BYTES {
        return Err("El archivo es demasiado grande.".into());
    }
    let (clear, secret) = t1_split(bytes)?;
    let private_text = if secret.is_empty() { clear.clone() } else { t1_decrypt(&secret, T1_EEXEC_KEY, 4) };
    let head = t1_head(&clear);
    let private = t1_private(&private_text)?;
    if private.chars.is_empty() {
        return Err(bad());
    }
    let programs: HashMap<&str, &[u8]> = private.chars.iter().map(|(n, c)| (n.as_str(), c.as_slice())).collect();

    let m = head.matrix;
    let upm = (1.0 / m[0].abs().max(m[3].abs()).max(1e-9)).round().clamp(16.0, 16384.0);
    let k = upm; // from the font's own units to ours
    let plain = (m[0] * k - 1.0).abs() < 1e-9 && m[1].abs() < 1e-9 && m[2].abs() < 1e-9 && (m[3] * k - 1.0).abs() < 1e-9 && m[4] == 0.0 && m[5] == 0.0;
    let place = |p: Point| Point::new(k * (m[0] * p.x + m[2] * p.y + m[4]), k * (m[1] * p.x + m[3] * p.y + m[5]));

    let codes: HashMap<&str, u8> = head.encoding.iter().flatten().map(|(c, n)| (n.as_str(), *c)).collect();
    let (mut glyphs, mut used, mut mapped) = (Vec::with_capacity(private.chars.len() + 1), HashSet::new(), HashSet::new());
    let mut notdef = None;
    let mut budget = T1_TOTAL_STEPS;
    for (name, program) in &private.chars {
        let mut run = T1Run::new(&programs, &private.subrs, &head.weights);
        run.limit = budget.min(T1_MAX_STEPS);
        let finished = run.run(program, 0).is_some();
        budget = budget.saturating_sub(run.steps);
        let outline = if finished {
            let drawn = tidy_outline(&run.path);
            if plain { drawn } else { transform_path(&drawn, &place) }
        } else {
            BezPath::new() // a damaged program leaves the glyph empty
        };
        let advance = to_advance(run.width * m[0] * k);
        if name == ".notdef" {
            notdef.get_or_insert(Glyph { name: name.clone(), unicodes: Vec::new(), advance, outline });
            continue;
        }
        let unicode = unicode_for_name(name).or_else(|| codes.get(name.as_str()).map(|&c| 0xF000 + u32::from(c)));
        let unicodes = unicode.filter(|&u| mapped.insert(u)).into_iter().collect();
        glyphs.push(Glyph { name: unique_name(name, &mut used, usize::MAX), unicodes, advance, outline });
    }
    glyphs.insert(0, notdef.unwrap_or_else(|| Glyph { name: ".notdef".into(), advance: (upm as u16) / 2, ..Glyph::default() }));

    let family = if head.family.is_empty() { head.full.clone() } else { head.family.clone() };
    let italic = head.angle != 0.0;
    let style = match head.full.strip_prefix(family.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        Some(rest) => rest.to_string(),
        None => match (head.weight.as_str(), italic) {
            ("" | "Regular" | "Roman" | "Medium" | "Book", false) => "Regular".to_string(),
            ("" | "Regular" | "Roman" | "Medium" | "Book", true) => "Italic".to_string(),
            (w, true) => format!("{w} Italic"),
            (w, false) => w.to_string(),
        },
    };
    let underline = head.underline_thickness.round().clamp(0.0, 32767.0) as i16;
    let mut info = FontInfo {
        family: family.chars().take(200).collect(),
        weight: weight_from_style(&format!("{} {}", style, head.weight)),
        style,
        version: head.version.trim().to_string(),
        copyright: head.notice.clone(),
        upm: upm as u16,
        italic_angle: head.angle.clamp(-89.0, 89.0) as f32,
        underline_thickness: underline,
        // Type 1 gives the middle of the underline; the tables want its top.
        underline_position: (head.underline_position + f64::from(underline) / 2.0).round().clamp(-32768.0, 32767.0) as i16,
        ..Default::default()
    };
    fill_metrics(&mut info, &glyphs);
    Ok(FontData { info, glyphs, kerning: Vec::new(), ligatures: Vec::new() })
}

/// The path with `f` applied to every point.
fn transform_path(path: &BezPath, f: &impl Fn(Point) -> Point) -> BezPath {
    let mut out = BezPath::new();
    for el in path.elements() {
        out.push(match *el {
            PathEl::MoveTo(p) => PathEl::MoveTo(f(p)),
            PathEl::LineTo(p) => PathEl::LineTo(f(p)),
            PathEl::QuadTo(a, p) => PathEl::QuadTo(f(a), f(p)),
            PathEl::CurveTo(a, b, p) => PathEl::CurveTo(f(a), f(b), f(p)),
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    out
}

// ── Glyph names and code points ─────────────────────────────────────────────────────────────

/// Adobe Glyph List names beyond the tables above: Greek, mathematical signs, ligatures, and
/// the names the Latin tables leave out (they show "-").
const AGL_EXTRA: &[(&str, u32)] = &[
    ("nbspace", 0xA0), ("nonbreakingspace", 0xA0), ("sfthyphen", 0xAD), ("softhyphen", 0xAD), ("mu", 0xB5), ("middot", 0xB7),
    ("ff", 0xFB00), ("ffi", 0xFB03), ("ffl", 0xFB04), ("dotlessj", 0x237), ("Delta", 0x2206), ("Omega", 0x2126),
    ("mugreek", 0x3BC), ("Alpha", 0x391), ("Beta", 0x392), ("Gamma", 0x393), ("Epsilon", 0x395), ("Zeta", 0x396),
    ("Eta", 0x397), ("Theta", 0x398), ("Iota", 0x399), ("Kappa", 0x39A), ("Lambda", 0x39B), ("Mu", 0x39C), ("Nu", 0x39D),
    ("Xi", 0x39E), ("Omicron", 0x39F), ("Pi", 0x3A0), ("Rho", 0x3A1), ("Sigma", 0x3A3), ("Tau", 0x3A4), ("Upsilon", 0x3A5),
    ("Phi", 0x3A6), ("Chi", 0x3A7), ("Psi", 0x3A8), ("alpha", 0x3B1), ("beta", 0x3B2), ("gamma", 0x3B3), ("delta", 0x3B4),
    ("epsilon", 0x3B5), ("zeta", 0x3B6), ("eta", 0x3B7), ("theta", 0x3B8), ("iota", 0x3B9), ("kappa", 0x3BA),
    ("lambda", 0x3BB), ("nu", 0x3BD), ("xi", 0x3BE), ("omicron", 0x3BF), ("rho", 0x3C1), ("sigma1", 0x3C2), ("sigma", 0x3C3),
    ("tau", 0x3C4), ("upsilon", 0x3C5), ("phi", 0x3C6), ("chi", 0x3C7), ("psi", 0x3C8), ("omega", 0x3C9), ("theta1", 0x3D1),
    ("Upsilon1", 0x3D2), ("phi1", 0x3D5), ("omega1", 0x3D6), ("universal", 0x2200), ("existential", 0x2203),
    ("suchthat", 0x220B), ("asteriskmath", 0x2217), ("congruent", 0x2245), ("therefore", 0x2234), ("perpendicular", 0x22A5),
    ("similar", 0x223C), ("proportional", 0x221D), ("equivalence", 0x2261), ("aleph", 0x2135), ("emptyset", 0x2205),
    ("intersection", 0x2229), ("union", 0x222A), ("propersuperset", 0x2283), ("reflexsuperset", 0x2287),
    ("notsubset", 0x2284), ("propersubset", 0x2282), ("reflexsubset", 0x2286), ("element", 0x2208), ("notelement", 0x2209),
    ("angle", 0x2220), ("gradient", 0x2207), ("dotmath", 0x22C5), ("logicaland", 0x2227), ("logicalor", 0x2228),
    ("arrowdblboth", 0x21D4), ("arrowdblleft", 0x21D0), ("arrowdblup", 0x21D1), ("arrowdblright", 0x21D2),
    ("arrowdbldown", 0x21D3), ("angleleft", 0x2329), ("angleright", 0x232A), ("integraltp", 0x2320), ("integralbt", 0x2321),
    ("club", 0x2663), ("diamond", 0x2666), ("heart", 0x2665), ("spade", 0x2660), ("carriagereturn", 0x21B5),
    ("Ifraktur", 0x2111), ("Rfraktur", 0x211C), ("weierstrass", 0x2118), ("circlemultiply", 0x2297), ("circleplus", 0x2295),
    ("bulletoperator", 0x2219), ("openbullet", 0x25E6),
];

/// Glyph name → code point for the names the Adobe Glyph List defines (those of the tables above).
fn agl_map() -> &'static HashMap<&'static str, u32> {
    static MAP: OnceLock<HashMap<&'static str, u32>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        let tables: [(&'static str, u32); 3] = [(ASCII_NAMES, 0x20), (LATIN1_NAMES, 0xA0), (LATIN_EXT_A_NAMES, 0x100)];
        for (names, first) in tables {
            for (name, cp) in names.split_whitespace().zip(first..) {
                if name != "-" {
                    m.entry(name).or_insert(cp);
                }
            }
        }
        for &(cp, name) in EXTRA_NAMES {
            m.entry(name).or_insert(cp);
        }
        for &(name, cp) in AGL_EXTRA {
            m.entry(name).or_insert(cp);
        }
        m
    })
}

/// The code point a glyph name stands for: Adobe Glyph List names, `uniXXXX` and `uXXXX`–`uXXXXXX`.
/// Names with a suffix after a period ("a.sc") or joined with "_" (ligatures) stand for none.
fn unicode_for_name(name: &str) -> Option<u32> {
    if let Some(&cp) = agl_map().get(name) {
        return Some(cp);
    }
    let hex = |s: &str, len: std::ops::RangeInclusive<usize>| {
        let ok = len.contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit());
        ok.then(|| u32::from_str_radix(s, 16).ok()).flatten().filter(|&v| v <= 0x10FFFF && !(0xD800..=0xDFFF).contains(&v))
    };
    name.strip_prefix("uni").and_then(|h| hex(h, 4..=4)).or_else(|| name.strip_prefix('u').and_then(|h| hex(h, 4..=6)))
}

// ── Type 1 writing ──────────────────────────────────────────────────────────────────────────

fn t1_number(out: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => out.extend([((v - 108) / 256 + 247) as u8, ((v - 108) % 256) as u8]),
        -1131..=-108 => out.extend([((-v - 108) / 256 + 251) as u8, ((-v - 108) % 256) as u8]),
        _ => {
            out.push(255);
            out.extend_from_slice(&v.to_be_bytes());
        }
    }
}

fn t1_command(out: &mut Vec<u8>, args: &[i32], op: u8) {
    args.iter().for_each(|&a| t1_number(out, a));
    out.push(op);
}

/// A glyph's Type 1 charstring (`hsbw`, then moves, lines and curves, `closepath` per contour,
/// `endchar`) and its bounding box.
fn t1_charstring(contours: &[Contour], advance: u16) -> (Vec<u8>, Option<BBox>) {
    let shapes: Vec<(IPoint, Vec<CffSeg>)> = contours.iter().filter_map(|c| cff_contour(c)).collect();
    let mut bbox = None::<BBox>;
    for (start, segs) in &shapes {
        let b = int_path(*start, segs).bounding_box();
        let b = BBox { x0: b.x0.floor() as i32, y0: b.y0.floor() as i32, x1: b.x1.ceil() as i32, y1: b.y1.ceil() as i32 };
        bbox = Some(bbox.map_or(b, |a| a.union(b)));
    }
    let sbx = bbox.map_or(0, |b| b.x0);
    let mut out = Vec::new();
    t1_command(&mut out, &[sbx, i32::from(advance)], 13); // hsbw
    let mut cur = (sbx, 0);
    for (start, segs) in shapes {
        let (dx, dy) = (start.0 - cur.0, start.1 - cur.1);
        match (dx, dy) {
            (_, 0) => t1_command(&mut out, &[dx], 22), // hmoveto
            (0, _) => t1_command(&mut out, &[dy], 4),  // vmoveto
            _ => t1_command(&mut out, &[dx, dy], 21),  // rmoveto
        }
        cur = start;
        for seg in segs {
            match seg {
                CffSeg::Line(e) => {
                    let (dx, dy) = (e.0 - cur.0, e.1 - cur.1);
                    match (dx, dy) {
                        (_, 0) => t1_command(&mut out, &[dx], 6), // hlineto
                        (0, _) => t1_command(&mut out, &[dy], 7), // vlineto
                        _ => t1_command(&mut out, &[dx, dy], 5),  // rlineto
                    }
                    cur = e;
                }
                CffSeg::Curve(a, b, e) => {
                    let d = [a.0 - cur.0, a.1 - cur.1, b.0 - a.0, b.1 - a.1, e.0 - b.0, e.1 - b.1];
                    t1_command(&mut out, &d, 8); // rrcurveto
                    cur = e;
                }
            }
        }
        t1_command(&mut out, &[], 9); // closepath
    }
    t1_command(&mut out, &[], 14); // endchar
    (out, bbox)
}

/// A PostScript string literal, ASCII only.
fn ps_literal(s: &str) -> String {
    let mut out = String::from("(");
    for c in cff_ascii(s).chars().filter(|c| !c.is_ascii_control()) {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out + ")"
}

/// Writes a PostScript Type 1 font as PFA text: a clear header, then the eexec-encrypted private
/// dictionary (hex) with Type 1 charstrings (`lenIV` 4), the standard flex and hint-replacement
/// subroutines, and the 512 zeros with `cleartomark`. Glyph names stay; only code points that
/// are in the Adobe Glyph List, or that Latin 1 can encode, survive reading it back.
pub fn write_type1(f: &FontData) -> Result<Vec<u8>, String> {
    let p = prepare(f)?;
    let info = &p.info;
    let mut programs = Vec::with_capacity(p.names.len());
    let mut boxes = Vec::with_capacity(p.names.len());
    for (contours, &advance) in p.outlines.iter().zip(&p.advances) {
        let (program, bbox) = t1_charstring(contours, advance);
        programs.push(program);
        boxes.push(bbox);
    }
    let font_box = union_all(&boxes);

    let mut head = String::new();
    head += &format!("%!PS-AdobeFont-1.0: {} {}\n", p.style.postscript, info.version);
    head += &format!("%%Title: {}\n%Version: {}\n", p.style.postscript, info.version);
    if !info.copyright.trim().is_empty() {
        head += &format!("% {}\n", cff_ascii(info.copyright.trim()).replace(['\n', '\r'], " "));
    }
    head += "11 dict begin\n/FontInfo 10 dict dup begin\n";
    head += &format!("/version {} readonly def\n", ps_literal(&info.version));
    if !info.copyright.trim().is_empty() {
        head += &format!("/Notice {} readonly def\n", ps_literal(info.copyright.trim()));
    }
    head += &format!("/FullName {} readonly def\n/FamilyName {} readonly def\n", ps_literal(&p.style.full), ps_literal(&info.family));
    head += &format!("/Weight {} readonly def\n", ps_literal(weight_name(info.weight)));
    head += &format!("/ItalicAngle {} def\n/isFixedPitch false def\n", info.italic_angle);
    // The tables give the top of the underline; Type 1 wants its middle.
    let middle = i32::from(info.underline_position) - i32::from(info.underline_thickness) / 2;
    head += &format!("/UnderlinePosition {middle} def\n/UnderlineThickness {} def\nend readonly def\n", info.underline_thickness);
    head += &format!("/FontName /{} def\n/PaintType 0 def\n/FontType 1 def\n", p.style.postscript);
    head += &format!("/FontMatrix [{0} 0 0 {0} 0 0] readonly def\n", 1.0 / f64::from(info.upm));
    head += "/Encoding 256 array\n0 1 255 {1 index exch /.notdef put} for\n";
    for &(cp, gid) in p.cmap.iter().filter(|&&(cp, _)| matches!(cp, 0x20..=0x7E | 0xA0..=0xFF)) {
        head += &format!("dup {cp} /{} put\n", p.names[usize::from(gid)]);
    }
    head += "readonly def\n";
    head += &format!("/FontBBox {{{} {} {} {}}} readonly def\ncurrentdict end\ncurrentfile eexec\n", font_box.x0, font_box.y0, font_box.x1, font_box.y1);

    let glyph_programs: Vec<(&str, &[u8])> = p.names.iter().map(String::as_str).zip(programs.iter().map(Vec::as_slice)).collect();
    Ok(t1_pfa(&head, &t1_private_dict(&glyph_programs)))
}

/// The private dictionary of a Type 1 font before encryption: `lenIV` 4, the standard flex and
/// hint-replacement subroutines (0–3), then the glyph programs.
fn t1_private_dict(programs: &[(&str, &[u8])]) -> Vec<u8> {
    let mut private: Vec<u8> = Vec::new();
    private.extend_from_slice(b"dup /Private 16 dict dup begin\n");
    private.extend_from_slice(b"/RD {string currentfile exch readstring pop} executeonly def\n");
    private.extend_from_slice(b"/ND {noaccess def} executeonly def\n/NP {noaccess put} executeonly def\n");
    private.extend_from_slice(b"/MinFeature {16 16} def\n/password 5839 def\n/lenIV 4 def\n");
    // End flex, start flex, add flex point, and the hint replacement no-op.
    let subrs: [&[u8]; 4] = [&[142, 139, 12, 16, 12, 17, 12, 17, 12, 33, 11], &[139, 140, 12, 16, 11], &[139, 141, 12, 16, 11], &[11]];
    private.extend_from_slice(format!("/Subrs {} array\n", subrs.len()).as_bytes());
    for (i, code) in subrs.iter().enumerate() {
        let sealed = t1_encrypt(code, T1_CHARSTRING_KEY, &[0; 4]);
        private.extend_from_slice(format!("dup {i} {} RD ", sealed.len()).as_bytes());
        private.extend_from_slice(&sealed);
        private.extend_from_slice(b" NP\n");
    }
    private.extend_from_slice(format!("ND\n2 index /CharStrings {} dict dup begin\n", programs.len()).as_bytes());
    for (name, code) in programs {
        let sealed = t1_encrypt(code, T1_CHARSTRING_KEY, &[0; 4]);
        private.extend_from_slice(format!("/{name} {} RD ", sealed.len()).as_bytes());
        private.extend_from_slice(&sealed);
        private.extend_from_slice(b" ND\n");
    }
    private.extend_from_slice(b"end\nend\nreadonly put\nnoaccess put\ndup /FontName get exch definefont pop\nmark currentfile closefile\n");
    private
}

/// A PFA file: the clear text `head` (ending with `currentfile eexec`), the private dictionary
/// encrypted and written as hex lines, and the trailer of 512 zeros and `cleartomark`.
fn t1_pfa(head: &str, private: &[u8]) -> Vec<u8> {
    let sealed = t1_encrypt(private, T1_EEXEC_KEY, &[0; 4]);
    let mut out = head.as_bytes().to_vec();
    for line in sealed.chunks(32) {
        for b in line {
            out.extend_from_slice(format!("{b:02x}").as_bytes());
        }
        out.push(b'\n');
    }
    for _ in 0..8 {
        out.extend_from_slice(&[b'0'; 64]);
        out.push(b'\n');
    }
    out.extend_from_slice(b"cleartomark\n");
    out
}

// ── UFO ─────────────────────────────────────────────────────────────────────────────────────

/// Most bytes one file inside a UFO may have.
const UFO_MAX_FILE: usize = 64 << 20;
/// Most path elements the components of a font's glyphs may add together, against loops and bombs.
const UFO_MAX_COMPONENT_ELEMENTS: usize = 20_000_000;

/// A property-list value (the XML plists UFO uses).
#[derive(Clone, Debug, PartialEq)]
enum Plist {
    Dict(Vec<(String, Plist)>),
    Array(Vec<Plist>),
    Str(String),
    Int(i64),
    Real(f64),
    Bool(bool),
}

impl Plist {
    fn get(&self, key: &str) -> Option<&Plist> {
        match self {
            Plist::Dict(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn number(&self) -> Option<f64> {
        match self {
            Plist::Int(i) => Some(*i as f64),
            Plist::Real(r) if r.is_finite() => Some(*r),
            _ => None,
        }
    }
    fn text(&self) -> Option<&str> {
        match self {
            Plist::Str(s) => Some(s),
            _ => None,
        }
    }
}

fn plist_parse(bytes: &[u8]) -> Option<Plist> {
    let text = xml_text(bytes);
    let doc = roxmltree::Document::parse_with_options(&text, xml_options()).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "plist" {
        return None;
    }
    plist_value(root.children().find(|n| n.is_element())?, 0)
}

fn plist_value(n: roxmltree::Node, depth: usize) -> Option<Plist> {
    if depth > 24 {
        return None;
    }
    let text: String = n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect();
    Some(match n.tag_name().name() {
        "dict" => {
            let mut items = Vec::new();
            let mut kids = n.children().filter(|c| c.is_element());
            while let Some(k) = kids.next() {
                if k.tag_name().name() != "key" {
                    continue;
                }
                let key: String = k.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect();
                items.push((key, plist_value(kids.next()?, depth + 1)?));
            }
            Plist::Dict(items)
        }
        "array" => Plist::Array(n.children().filter(|c| c.is_element()).filter_map(|c| plist_value(c, depth + 1)).collect()),
        "string" | "date" | "data" => Plist::Str(text),
        "integer" => Plist::Int(text.trim().parse().ok()?),
        "real" => Plist::Real(text.trim().parse().ok()?),
        "true" => Plist::Bool(true),
        "false" => Plist::Bool(false),
        _ => return None,
    })
}

fn plist_write(v: &Plist, depth: usize, s: &mut String) {
    let pad = "\t".repeat(depth);
    match v {
        Plist::Dict(items) if items.is_empty() => *s += &format!("{pad}<dict/>\n"),
        Plist::Dict(items) => {
            *s += &format!("{pad}<dict>\n");
            for (k, v) in items {
                *s += &format!("{pad}\t<key>{}</key>\n", xml_escape(k));
                plist_write(v, depth + 1, s);
            }
            *s += &format!("{pad}</dict>\n");
        }
        Plist::Array(items) if items.is_empty() => *s += &format!("{pad}<array/>\n"),
        Plist::Array(items) => {
            *s += &format!("{pad}<array>\n");
            items.iter().for_each(|v| plist_write(v, depth + 1, s));
            *s += &format!("{pad}</array>\n");
        }
        Plist::Str(t) => *s += &format!("{pad}<string>{}</string>\n", xml_escape(t)),
        Plist::Int(i) => *s += &format!("{pad}<integer>{i}</integer>\n"),
        Plist::Real(r) => *s += &format!("{pad}<real>{}</real>\n", fmt_num(*r)),
        Plist::Bool(b) => *s += &format!("{pad}<{b}/>\n"),
    }
}

fn plist_bytes(v: &Plist) -> Vec<u8> {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n",
    );
    plist_write(v, 0, &mut s);
    s += "</plist>\n";
    s.into_bytes()
}

/// How a point of a GLIF contour joins the segment that ends at it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PointKind {
    Move,
    Line,
    Curve,
    QCurve,
}

struct GlifPoint {
    p: Point,
    /// None for an off-curve point.
    kind: Option<PointKind>,
}

struct Glif {
    advance: f64,
    unicodes: Vec<u32>,
    contours: Vec<Vec<GlifPoint>>,
    /// (base glyph name, [xScale, xyScale, yxScale, yScale, xOffset, yOffset]).
    components: Vec<(String, [f64; 6])>,
}

fn parse_glif(bytes: &[u8]) -> Option<Glif> {
    let text = xml_text(bytes);
    let doc = roxmltree::Document::parse_with_options(&text, xml_options()).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "glyph" {
        return None;
    }
    let num = |n: roxmltree::Node, key: &str, default: f64| n.attribute(key).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(default);
    let mut g = Glif { advance: 0.0, unicodes: Vec::new(), contours: Vec::new(), components: Vec::new() };
    for child in root.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "advance" => g.advance = num(child, "width", 0.0),
            "unicode" => {
                let cp = child.attribute("hex").and_then(|h| u32::from_str_radix(h.trim(), 16).ok());
                g.unicodes.extend(cp.filter(|&c| c <= 0x10FFFF && !(0xD800..=0xDFFF).contains(&c)));
            }
            "outline" => {
                for item in child.children().filter(|c| c.is_element()) {
                    match item.tag_name().name() {
                        "contour" => {
                            let mut points = Vec::new();
                            for p in item.children().filter(|c| is_element(*c, "point")) {
                                let kind = match p.attribute("type") {
                                    Some("move") => Some(PointKind::Move),
                                    Some("line") => Some(PointKind::Line),
                                    Some("curve") => Some(PointKind::Curve),
                                    Some("qcurve") => Some(PointKind::QCurve),
                                    _ => None, // "offcurve", or no type at all
                                };
                                points.push(GlifPoint { p: Point::new(num(p, "x", 0.0), num(p, "y", 0.0)), kind });
                                if points.len() > 100_000 {
                                    return None;
                                }
                            }
                            g.contours.push(points);
                        }
                        "component" => {
                            let base = item.attribute("base")?.to_string();
                            let m = [num(item, "xScale", 1.0), num(item, "xyScale", 0.0), num(item, "yxScale", 0.0), num(item, "yScale", 1.0), num(item, "xOffset", 0.0), num(item, "yOffset", 0.0)];
                            g.components.push((base, m));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(g)
}

/// Appends a GLIF contour to `path`: the segment ending at each on-curve point takes that
/// point's type; off-curve points before it are its control points (quadratic ones imply
/// on-curve points halfway between). Open contours are closed.
fn glif_contour(pts: &[GlifPoint], path: &mut BezPath) {
    let n = pts.len();
    let open = pts.first().is_some_and(|p| p.kind == Some(PointKind::Move));
    if n < 2 {
        return; // empty, or a lone point (an anchor in old files)
    }
    let mid = |a: Point, b: Point| a.midpoint(b);
    let Some(first) = (if open { Some(0) } else { pts.iter().position(|p| p.kind.is_some()) }) else {
        // Quadratic contour without on-curve points: all midpoints are implied.
        path.move_to(mid(pts[n - 1].p, pts[0].p));
        for i in 0..n {
            path.quad_to(pts[i].p, mid(pts[i].p, pts[(i + 1) % n].p));
        }
        path.close_path();
        return;
    };
    path.move_to(pts[first].p);
    let steps = if open { n - 1 } else { n };
    let mut offs: Vec<Point> = Vec::new();
    for k in 1..=steps {
        let point = &pts[(first + k) % n];
        let Some(kind) = point.kind else {
            offs.push(point.p);
            continue;
        };
        let closing = !open && k == steps; // this segment comes back to the start
        match kind {
            PointKind::Curve if offs.len() >= 2 => path.curve_to(offs[0], offs[1], point.p),
            PointKind::Curve | PointKind::QCurve if offs.len() == 1 => path.quad_to(offs[0], point.p),
            PointKind::QCurve if offs.len() > 1 => {
                for (i, &c) in offs.iter().enumerate() {
                    let end = offs.get(i + 1).map_or(point.p, |&next| mid(c, next));
                    path.quad_to(c, end);
                }
            }
            _ if closing => {} // a closing line is the path's close
            _ => path.line_to(point.p),
        }
        offs.clear();
    }
    path.close_path();
}

/// A glyph's outline with its components (recursively) replaced by their outlines.
fn glif_outline(name: &str, glifs: &HashMap<String, Glif>, depth: usize, budget: &mut usize) -> BezPath {
    let mut path = BezPath::new();
    let Some(glif) = glifs.get(name) else { return path };
    glif.contours.iter().for_each(|c| glif_contour(c, &mut path));
    if depth >= 16 {
        return path;
    }
    for (base, m) in &glif.components {
        if *budget == 0 {
            break;
        }
        let mut part = glif_outline(base, glifs, depth + 1, budget);
        *budget = budget.saturating_sub(1 + part.elements().len());
        part.apply_affine(kurbo::Affine::new(*m));
        path.extend(part.elements().iter().copied());
    }
    path
}

/// Where a UFO's files come from.
enum UfoSource {
    Dir(std::path::PathBuf),
    Files(HashMap<String, Vec<u8>>),
}

impl UfoSource {
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        match self {
            UfoSource::Files(files) => files.get(rel).cloned(),
            UfoSource::Dir(root) => {
                if !rel.split('/').all(plain_name) {
                    return None;
                }
                let path = root.join(rel);
                let size = std::fs::metadata(&path).ok()?.len();
                if size > UFO_MAX_FILE as u64 {
                    return None;
                }
                std::fs::read(&path).ok()
            }
        }
    }

    fn plist(&self, rel: &str) -> Option<Plist> {
        plist_parse(&self.read(rel)?)
    }
}

/// A file or folder name from inside a UFO that is safe to join to a path.
fn plain_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0', ':'])
}

/// Kerning pairs from `kerning.plist` and `groups.plist`: groups are expanded into pairs, the
/// more specific rule (glyph–glyph, then glyph–group and group–glyph) winning over the broader.
fn ufo_kerning(kerning: &Plist, groups: Option<&Plist>, known: &HashSet<&str>) -> Vec<(String, String, i16)> {
    let Plist::Dict(rows) = kerning else { return Vec::new() };
    let members = |key: &str| -> Option<Vec<String>> {
        let Plist::Array(list) = groups?.get(key)? else { return None };
        Some(list.iter().filter_map(|v| v.text().map(str::to_string)).collect())
    };
    let first_group = |k: &str| k.starts_with("public.kern1.") || k.starts_with("@MMK_L_");
    let second_group = |k: &str| k.starts_with("public.kern2.") || k.starts_with("@MMK_R_");
    let mut pairs: BTreeMap<(String, String), i16> = BTreeMap::new();
    let mut work = 0usize; // pairs looked at, so rules that add nothing cannot keep this busy
    // Broad rules first, so narrower ones overwrite them.
    for priority in 0..3 {
        'rows: for (first, row) in rows {
            let Plist::Dict(seconds) = row else { continue };
            for (second, value) in seconds {
                let Some(v) = value.number().map(|v| v.round().clamp(-32768.0, 32767.0) as i16) else { continue };
                let (fg, sg) = (first_group(first), second_group(second));
                let rank = match (fg, sg) {
                    (true, true) => 0,
                    (false, false) => 2,
                    _ => 1,
                };
                if rank != priority {
                    continue;
                }
                let lefts = if fg { members(first).unwrap_or_default() } else { vec![first.clone()] };
                let rights = if sg { members(second).unwrap_or_default() } else { vec![second.clone()] };
                let lefts: Vec<&String> = lefts.iter().filter(|l| known.contains(l.as_str())).collect();
                let rights: Vec<&String> = rights.iter().filter(|r| known.contains(r.as_str())).collect();
                for l in &lefts {
                    for r in &rights {
                        work += 1;
                        if priority < 2 && (pairs.len() >= MAX_EXPANDED_PAIRS || work > 20 * MAX_EXPANDED_PAIRS) {
                            break 'rows; // the broad rules have used the budget; exceptions still follow
                        }
                        pairs.insert(((*l).clone(), (*r).clone()), v);
                    }
                }
            }
        }
    }
    pairs.into_iter().filter(|(_, v)| *v != 0).map(|((l, r), v)| (l, r, v)).collect()
}

/// `sub a b by c;` rules inside `feature liga { … } liga;` of a features.fea file.
fn fea_ligatures(text: &str) -> Vec<(Vec<String>, String)> {
    let cleaned: String = text.lines().map(|l| l.split('#').next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let mut out = Vec::new();
    let mut rest = cleaned.as_str();
    while let Some(at) = rest.find("feature") {
        rest = &rest[at + 7..];
        let tag = rest.trim_start().split(|c: char| c.is_whitespace() || c == '{').next().unwrap_or("");
        let Some(open) = rest.find('{') else { break };
        if tag != "liga" {
            continue;
        }
        let body = &rest[open + 1..];
        let end = body.find("} liga").or_else(|| body.find('}')).unwrap_or(body.len());
        for statement in body[..end].split(';') {
            let words: Vec<&str> = statement.split_whitespace().collect();
            let by = words.iter().position(|w| *w == "by");
            if let (Some(&("sub" | "substitute")), Some(by)) = (words.first(), by) {
                let (from, to) = (&words[1..by], &words[by + 1..]);
                let plain = |w: &&str| !w.contains(['[', ']', '@', '\'', '(', ')', '<', '>']);
                if from.len() >= 2 && to.len() == 1 && from.iter().chain(to).all(plain) {
                    out.push((from.iter().map(|w| w.trim_start_matches('\\').to_string()).collect(), to[0].trim_start_matches('\\').to_string()));
                }
            }
        }
        rest = &body[end..];
    }
    out
}

fn ufo_info(fontinfo: Option<&Plist>) -> FontInfo {
    let get = |k: &str| fontinfo.and_then(|f| f.get(k));
    let num = |k: &str| get(k).and_then(Plist::number);
    let text = |k: &str| get(k).and_then(Plist::text).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let int = |v: Option<f64>| v.map_or(0, |v| v.round().clamp(-32768.0, 32767.0) as i16);
    let style = text("styleName").or_else(|| {
        let s = text("styleMapStyleName")?;
        Some(s.split(' ').map(|w| w.chars().next().map_or(String::new(), |c| c.to_uppercase().chain(w.chars().skip(1)).collect())).collect::<Vec<_>>().join(" "))
    });
    let version = match (text("openTypeNameVersion"), num("versionMajor")) {
        (Some(v), _) => clean_version(&v),
        (None, Some(major)) => format!("{}.{:03}", major as i64, num("versionMinor").unwrap_or(0.0) as i64),
        _ => String::new(),
    };
    let descender = num("descender").or(num("openTypeHheaDescender")).or(num("openTypeOS2TypoDescender"));
    FontInfo {
        family: text("familyName").or_else(|| text("styleMapFamilyName")).unwrap_or_default(),
        style: style.unwrap_or_else(|| "Regular".to_string()),
        version,
        designer: text("openTypeNameDesigner").unwrap_or_default(),
        copyright: text("copyright").unwrap_or_default(),
        license: text("openTypeNameLicense").unwrap_or_default(),
        description: text("openTypeNameDescription").unwrap_or_default(),
        upm: num("unitsPerEm").unwrap_or(1000.0).round().clamp(16.0, 16384.0) as u16,
        ascender: int(num("ascender").or(num("openTypeHheaAscender")).or(num("openTypeOS2TypoAscender"))),
        descender: int(descender.map(|d| -d.abs())),
        line_gap: int(num("openTypeHheaLineGap").or(num("openTypeOS2TypoLineGap"))),
        x_height: int(num("xHeight")),
        cap_height: int(num("capHeight")),
        italic_angle: num("italicAngle").map_or(0.0, |a| a.clamp(-89.0, 89.0) as f32),
        weight: num("openTypeOS2WeightClass").map_or(0, |w| w.round().clamp(1.0, 1000.0) as u16),
        width: num("openTypeOS2WidthClass").map_or(0, |w| w.round().clamp(1.0, 9.0) as u16),
        underline_position: int(num("postscriptUnderlinePosition")),
        underline_thickness: int(num("postscriptUnderlineThickness")),
    }
}

/// Reads a UFO 2 or 3: the default layer's glyphs (components decomposed), `fontinfo.plist`,
/// kerning with groups, the glyph order of `lib.plist` and `liga` rules of `features.fea`.
fn read_ufo(src: &UfoSource) -> Result<FontData, String> {
    let bad = || "El archivo UFO está dañado o incompleto.".to_string();
    src.plist("metainfo.plist").ok_or("Esto no parece un UFO (falta metainfo.plist).")?;
    let layer = src
        .plist("layercontents.plist")
        .and_then(|lc| {
            let Plist::Array(layers) = lc else { return None };
            let pairs: Vec<(String, String)> = layers
                .iter()
                .filter_map(|l| match l {
                    Plist::Array(p) => Some((p.first()?.text()?.to_string(), p.get(1)?.text()?.to_string())),
                    _ => None,
                })
                .collect();
            pairs.iter().find(|p| p.0 == "public.default").or(pairs.first()).map(|p| p.1.clone())
        })
        .filter(|dir| plain_name(dir))
        .unwrap_or_else(|| "glyphs".to_string());
    let Some(Plist::Dict(contents)) = src.plist(&format!("{layer}/contents.plist")) else { return Err(bad()) };

    let mut files: Vec<(String, Glif)> = Vec::new();
    for (name, file) in contents.iter().take(MAX_GLYPHS) {
        let Some(file) = file.text().filter(|f| plain_name(f)) else { continue };
        if let Some(glif) = src.read(&format!("{layer}/{file}")).and_then(|b| parse_glif(&b)) {
            files.push((name.clone(), glif));
        }
    }
    if files.is_empty() {
        return Err("Este UFO no tiene glifos.".into());
    }
    let lib = src.plist("lib.plist");
    let order: Vec<String> = match lib.as_ref().and_then(|l| l.get("public.glyphOrder")) {
        Some(Plist::Array(names)) => names.iter().filter_map(|n| n.text().map(str::to_string)).collect(),
        _ => Vec::new(),
    };
    let rank: HashMap<&str, usize> = order.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    // Listed glyphs first, in the listed order; then the rest in the order of contents.plist.
    let mut names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    names.sort_by_key(|n| rank.get(n.as_str()).copied().unwrap_or(usize::MAX));
    let by_name: HashMap<String, Glif> = files.into_iter().collect();
    let (mut budget, mut mapped) = (UFO_MAX_COMPONENT_ELEMENTS, HashSet::new());
    let mut glyphs = Vec::with_capacity(names.len() + 1);
    for name in names {
        let Some(glif) = by_name.get(&name) else { continue };
        let outline = tidy_outline(&glif_outline(&name, &by_name, 0, &mut budget));
        let unicodes = glif.unicodes.iter().copied().filter(|&u| mapped.insert(u)).collect();
        glyphs.push(Glyph { name, unicodes, advance: to_advance(glif.advance), outline });
    }
    let mut info = ufo_info(src.plist("fontinfo.plist").as_ref());
    match glyphs.iter().position(|g| g.name == ".notdef") {
        Some(0) => {}
        Some(i) => {
            let g = glyphs.remove(i);
            glyphs.insert(0, g);
        }
        None => glyphs.insert(0, Glyph { name: ".notdef".into(), advance: info.upm / 2, ..Glyph::default() }),
    }
    let known: HashSet<&str> = glyphs.iter().map(|g| g.name.as_str()).collect();
    let kerning = match src.plist("kerning.plist") {
        Some(k) => ufo_kerning(&k, src.plist("groups.plist").as_ref(), &known),
        None => Vec::new(),
    };
    let ligatures = match src.read("features.fea") {
        Some(fea) => fea_ligatures(&String::from_utf8_lossy(&fea)).into_iter().filter(|(c, l)| known.contains(l.as_str()) && c.iter().all(|n| known.contains(n.as_str()))).collect(),
        None => Vec::new(),
    };
    fill_metrics(&mut info, &glyphs);
    Ok(FontData { info, glyphs, kerning, ligatures })
}

/// Reads a `.ufoz` (a zipped UFO, with or without its `.ufo` folder inside).
fn read_ufoz(bytes: &[u8]) -> Result<FontData, String> {
    let bad = || "El archivo UFOZ está dañado.".to_string();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| bad())?;
    if zip.len() > 300_000 {
        return Err(bad());
    }
    let (mut files, mut total) = (HashMap::new(), 0usize);
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|_| bad())?;
        if entry.is_dir() {
            continue;
        }
        let name = String::from_utf8_lossy(entry.name_raw()).replace('\\', "/");
        let mut data = Vec::new();
        (&mut entry).take(UFO_MAX_FILE as u64 + 1).read_to_end(&mut data).map_err(|_| bad())?;
        total += data.len();
        if data.len() > UFO_MAX_FILE || total > MAX_FONT_BYTES {
            return Err("El UFO descomprimido es demasiado grande.".into());
        }
        files.insert(name, data);
    }
    let meta = files.keys().filter(|k| *k == "metainfo.plist" || k.ends_with("/metainfo.plist")).min_by_key(|k| k.len()).ok_or("Esto no parece un UFO (falta metainfo.plist).")?;
    let prefix = meta[..meta.len() - "metainfo.plist".len()].to_string();
    let files = files.into_iter().filter_map(|(k, v)| k.strip_prefix(prefix.as_str()).map(|rest| (rest.to_string(), v))).collect();
    read_ufo(&UfoSource::Files(files))
}

/// Reads a `.ufo` folder (UFO 2 or 3).
pub fn read_ufo_dir(path: &Path) -> Result<FontData, String> {
    if !path.is_dir() {
        return Err("Esto no es una carpeta UFO.".into());
    }
    std::panic::catch_unwind(AssertUnwindSafe(|| read_ufo(&UfoSource::Dir(path.to_path_buf())))).unwrap_or_else(|_| Err("El UFO está dañado.".into()))
}

// ── UFO writing ─────────────────────────────────────────────────────────────────────────────

/// The file name UFO 3 gives a glyph: illegal characters and a leading period become "_",
/// capital letters get a "_" after them, device names are protected, clashes (compared without
/// regard to case) get a 15-digit counter. `taken` holds the lower-cased names in use.
fn ufo_file_name(name: &str, taken: &mut HashSet<String>) -> String {
    const MAX: usize = 255 - 5; // room for ".glif"
    const RESERVED: [&str; 23] = [
        "con", "prn", "aux", "clock$", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4",
        "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    let name = match name.strip_prefix('.') {
        Some(rest) => format!("_{rest}"),
        None => name.to_string(),
    };
    let mut filtered = String::new();
    for c in name.chars() {
        if matches!(c, '"' | '*' | '+' | '/' | ':' | '<' | '>' | '?' | '[' | '\\' | ']' | '|') || (c as u32) < 32 || c as u32 == 127 {
            filtered.push('_');
        } else {
            filtered.push(c);
            let mut lower = c.to_lowercase();
            if lower.next() != Some(c) || lower.next().is_some() {
                filtered.push('_'); // an uppercase letter
            }
        }
    }
    let clipped: String = filtered.chars().take(MAX).collect();
    let protected: Vec<String> = clipped
        .split('.')
        .map(|part| if RESERVED.contains(&part.to_lowercase().as_str()) { format!("_{part}") } else { part.to_string() })
        .collect();
    let base = protected.join(".");
    let mut full = format!("{base}.glif");
    if taken.contains(&full.to_lowercase()) {
        let room = MAX.saturating_sub(15);
        let short: String = base.chars().take(room).collect();
        let mut counter = 1u64;
        loop {
            full = format!("{short}{counter:015}.glif");
            if !taken.contains(&full.to_lowercase()) || counter >= 999_999_999_999_999 {
                break;
            }
            counter += 1;
        }
    }
    taken.insert(full.to_lowercase());
    full
}

/// The `<contour>` elements of an outline as GLIF points.
fn glif_contours(path: &BezPath) -> String {
    /// One segment of a contour: control points, end point, and the type of the end point.
    struct Seg {
        offs: Vec<Point>,
        end: Point,
        kind: &'static str,
    }
    let mut out = String::new();
    let mut flush = |start: Option<Point>, mut segs: Vec<Seg>| {
        let Some(start) = start else { return };
        if segs.last().is_none_or(|s| s.end != start) {
            segs.push(Seg { offs: Vec::new(), end: start, kind: "line" }); // the closing line
        }
        if segs.len() < 2 {
            return;
        }
        // The start point comes first, typed by the segment that returns to it; that segment's
        // control points end the list.
        let last = segs.pop().unwrap_or(Seg { offs: Vec::new(), end: start, kind: "line" });
        let point = |p: Point, kind: Option<&str>| {
            let t = kind.map_or(String::new(), |k| format!(" type=\"{k}\""));
            format!("\t\t\t<point x=\"{}\" y=\"{}\"{t}/>\n", fmt_num(p.x), fmt_num(p.y))
        };
        out += "\t\t<contour>\n";
        out += &point(start, Some(last.kind));
        for s in &segs {
            s.offs.iter().for_each(|&o| out += &point(o, None));
            out += &point(s.end, Some(s.kind));
        }
        last.offs.iter().for_each(|&o| out += &point(o, None));
        out += "\t\t</contour>\n";
    };
    let (mut start, mut segs) = (None, Vec::new());
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(start.take(), std::mem::take(&mut segs));
                start = Some(p);
            }
            PathEl::LineTo(p) => segs.push(Seg { offs: Vec::new(), end: p, kind: "line" }),
            PathEl::QuadTo(a, p) => segs.push(Seg { offs: vec![a], end: p, kind: "qcurve" }),
            PathEl::CurveTo(a, b, p) => segs.push(Seg { offs: vec![a, b], end: p, kind: "curve" }),
            PathEl::ClosePath => flush(start.take(), std::mem::take(&mut segs)),
        }
    }
    flush(start.take(), segs);
    out
}

fn ufo_dict(items: Vec<(&str, Plist)>) -> Plist {
    Plist::Dict(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// Writes the font as a UFO 3: the files, with their paths inside the `.ufo` folder (the
/// `metainfo.plist`, `fontinfo.plist`, `layercontents.plist`, `lib.plist` with the glyph order,
/// `glyphs/contents.plist` and one `.glif` per glyph, `kerning.plist`, and a `features.fea` for
/// ligatures when there are any).
pub fn write_ufo(f: &FontData) -> Vec<(String, Vec<u8>)> {
    let info = effective_info(f).unwrap_or_else(|_| FontInfo::new(&f.info.family, &f.info.style));
    let style = style_names(&info);
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let s = |v: &str| Plist::Str(v.to_string());
    let i = |v: i64| Plist::Int(v);
    files.push(("metainfo.plist".into(), plist_bytes(&ufo_dict(vec![("creator", s("com.presscraft.fontmode")), ("formatVersion", i(3)), ("formatVersionMinor", i(0))]))));

    let (major, minor) = {
        let numeric: String = info.version.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let (a, b) = numeric.split_once('.').unwrap_or((numeric.as_str(), ""));
        (a.parse::<i64>().unwrap_or(1), b.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<i64>().unwrap_or(0))
    };
    let mut fi: Vec<(&str, Plist)> = vec![
        ("familyName", s(&info.family)),
        ("styleName", s(&info.style)),
        ("styleMapFamilyName", s(&style.family)),
        ("styleMapStyleName", s(match style.subfamily { "Bold Italic" => "bold italic", "Bold" => "bold", "Italic" => "italic", _ => "regular" })),
        ("versionMajor", i(major)),
        ("versionMinor", i(minor)),
        ("unitsPerEm", i(i64::from(info.upm))),
        ("ascender", i(i64::from(info.ascender))),
        ("descender", i(i64::from(info.descender))),
        ("xHeight", i(i64::from(info.x_height))),
        ("capHeight", i(i64::from(info.cap_height))),
        ("italicAngle", Plist::Real(f64::from(info.italic_angle))),
        ("openTypeHheaAscender", i(i64::from(info.ascender))),
        ("openTypeHheaDescender", i(i64::from(info.descender))),
        ("openTypeHheaLineGap", i(i64::from(info.line_gap))),
        ("openTypeOS2WeightClass", i(i64::from(info.weight))),
        ("openTypeOS2WidthClass", i(i64::from(info.width))),
        ("postscriptUnderlinePosition", i(i64::from(info.underline_position))),
        ("postscriptUnderlineThickness", i(i64::from(info.underline_thickness))),
        ("postscriptFontName", s(&style.postscript)),
        ("postscriptFullName", s(&style.full)),
        ("postscriptWeightName", s(weight_name(info.weight))),
        ("openTypeNameVersion", s(&format!("Version {}", info.version))),
    ];
    for (key, value) in [
        ("copyright", &info.copyright),
        ("openTypeNameDesigner", &info.designer),
        ("openTypeNameLicense", &info.license),
        ("openTypeNameDescription", &info.description),
    ] {
        if !value.trim().is_empty() {
            fi.push((key, s(value.trim())));
        }
    }
    files.push(("fontinfo.plist".into(), plist_bytes(&ufo_dict(fi))));
    files.push(("layercontents.plist".into(), plist_bytes(&Plist::Array(vec![Plist::Array(vec![s("public.default"), s("glyphs")])]))));

    // Glyphs: .notdef first, unique names.
    let blank = Glyph { name: ".notdef".into(), advance: info.upm / 2, ..Glyph::default() };
    let notdef = f.glyphs.iter().find(|g| g.name == ".notdef").unwrap_or(&blank);
    let ordered: Vec<&Glyph> = std::iter::once(notdef).chain(f.glyphs.iter().filter(|g| g.name != ".notdef")).collect();
    let (mut used, mut final_names, mut taken) = (HashSet::new(), HashMap::new(), HashSet::new());
    let mut contents = Vec::new();
    let mut order = Vec::new();
    for g in ordered {
        let name = unique_name(if g.name.is_empty() { "glyph" } else { &g.name }, &mut used, usize::MAX);
        final_names.entry(g.name.clone()).or_insert_with(|| name.clone());
        let file = ufo_file_name(&name, &mut taken);
        let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        x += &format!("<glyph name=\"{}\" format=\"2\">\n\t<advance width=\"{}\"/>\n", xml_escape(&name), g.advance);
        for &u in &g.unicodes {
            x += &format!("\t<unicode hex=\"{u:04X}\"/>\n");
        }
        let contours = glif_contours(&tidy_outline(&g.outline));
        if !contours.is_empty() {
            x += &format!("\t<outline>\n{contours}\t</outline>\n");
        }
        x += "</glyph>\n";
        files.push((format!("glyphs/{file}"), x.into_bytes()));
        contents.push((name.clone(), Plist::Str(file)));
        order.push(Plist::Str(name));
    }
    files.push(("glyphs/contents.plist".into(), plist_bytes(&Plist::Dict(contents))));
    files.push(("lib.plist".into(), plist_bytes(&ufo_dict(vec![("public.glyphOrder", Plist::Array(order))]))));

    let mut kerning: BTreeMap<String, BTreeMap<String, i16>> = BTreeMap::new();
    for (l, r, v) in f.kerning.iter().filter(|k| k.2 != 0) {
        if let (Some(l), Some(r)) = (final_names.get(l), final_names.get(r)) {
            kerning.entry(l.clone()).or_default().entry(r.clone()).or_insert(*v);
        }
    }
    if !kerning.is_empty() {
        let rows = kerning.into_iter().map(|(l, row)| (l, Plist::Dict(row.into_iter().map(|(r, v)| (r, Plist::Int(i64::from(v)))).collect()))).collect();
        files.push(("kerning.plist".into(), plist_bytes(&Plist::Dict(rows))));
    }

    let fea_name = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') && !n.starts_with(|c: char| c.is_ascii_digit());
    let mut fea = String::new();
    for (parts, lig) in &f.ligatures {
        let names: Option<Vec<&String>> = parts.iter().map(|p| final_names.get(p)).collect();
        if let (Some(names), Some(lig)) = (names, final_names.get(lig)) {
            if names.len() >= 2 && names.iter().all(|n| fea_name(n)) && fea_name(lig) {
                fea += &format!("    sub {} by {lig};\n", names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(" "));
            }
        }
    }
    if !fea.is_empty() {
        files.push(("features.fea".into(), format!("feature liga {{\n{fea}}} liga;\n").into_bytes()));
    }
    files
}

/// Writes the font as a `.ufoz`: the UFO of [`write_ufo`] zipped inside one `.ufo` folder.
pub fn write_ufoz(f: &FontData) -> Result<Vec<u8>, String> {
    let info = effective_info(f).unwrap_or_else(|_| FontInfo::new(&f.info.family, &f.info.style));
    let folder = format!("{}.ufo", style_names(&info).postscript);
    let fail = |_| "No se pudo crear el archivo UFOZ.".to_string();
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.add_directory(format!("{folder}/"), options).map_err(fail)?;
    z.add_directory(format!("{folder}/glyphs/"), options).map_err(fail)?;
    for (path, data) in write_ufo(f) {
        z.start_file(format!("{folder}/{path}"), options).map_err(fail)?;
        z.write_all(&data).map_err(|_| "No se pudo crear el archivo UFOZ.".to_string())?;
    }
    Ok(z.finish().map_err(fail)?.into_inner())
}

// (stubs removed: Type 1 and UFO live in 30_type1.rs and 40_ufo.rs)
// ── Bytes ───────────────────────────────────────────────────────────────────────────────────

fn rd16(d: &[u8], at: usize) -> Option<u16> {
    let b = d.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn rd32(d: &[u8], at: usize) -> Option<u32> {
    let b = d.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Big-endian writing.
trait Put {
    fn u8(&mut self, v: u8);
    fn u16(&mut self, v: u16);
    fn i16(&mut self, v: i16);
    fn u32(&mut self, v: u32);
    fn tag(&mut self, t: &[u8; 4]);
    fn pad4(&mut self);
}

impl Put for Vec<u8> {
    fn u8(&mut self, v: u8) {
        self.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.extend_from_slice(&v.to_be_bytes());
    }
    fn tag(&mut self, t: &[u8; 4]) {
        self.extend_from_slice(t);
    }
    fn pad4(&mut self) {
        self.resize(pad4(self.len()), 0);
    }
}

// ── Data ────────────────────────────────────────────────────────────────────────────────────

/// AGL names for U+0020–U+007E.
const ASCII_NAMES: &str = "space exclam quotedbl numbersign dollar percent ampersand quotesingle parenleft \
    parenright asterisk plus comma hyphen period slash zero one two three four five six seven eight nine colon \
    semicolon less equal greater question at A B C D E F G H I J K L M N O P Q R S T U V W X Y Z bracketleft \
    backslash bracketright asciicircum underscore grave a b c d e f g h i j k l m n o p q r s t u v w x y z \
    braceleft bar braceright asciitilde";

/// AGL names for U+00A0–U+00FF ("-": use uniXXXX).
const LATIN1_NAMES: &str = "- exclamdown cent sterling currency yen brokenbar section dieresis copyright \
    ordfeminine guillemotleft logicalnot - registered macron degree plusminus twosuperior threesuperior acute - \
    paragraph periodcentered cedilla onesuperior ordmasculine guillemotright onequarter onehalf threequarters \
    questiondown Agrave Aacute Acircumflex Atilde Adieresis Aring AE Ccedilla Egrave Eacute Ecircumflex \
    Edieresis Igrave Iacute Icircumflex Idieresis Eth Ntilde Ograve Oacute Ocircumflex Otilde Odieresis \
    multiply Oslash Ugrave Uacute Ucircumflex Udieresis Yacute Thorn germandbls agrave aacute acircumflex \
    atilde adieresis aring ae ccedilla egrave eacute ecircumflex edieresis igrave iacute icircumflex idieresis \
    eth ntilde ograve oacute ocircumflex otilde odieresis divide oslash ugrave uacute ucircumflex udieresis \
    yacute thorn ydieresis";

/// AGL names for U+0100–U+017F.
const LATIN_EXT_A_NAMES: &str = "Amacron amacron Abreve abreve Aogonek aogonek Cacute cacute Ccircumflex \
    ccircumflex Cdotaccent cdotaccent Ccaron ccaron Dcaron dcaron Dcroat dcroat Emacron emacron Ebreve ebreve \
    Edotaccent edotaccent Eogonek eogonek Ecaron ecaron Gcircumflex gcircumflex Gbreve gbreve Gdotaccent \
    gdotaccent Gcommaaccent gcommaaccent Hcircumflex hcircumflex Hbar hbar Itilde itilde Imacron imacron Ibreve \
    ibreve Iogonek iogonek Idotaccent dotlessi IJ ij Jcircumflex jcircumflex Kcommaaccent kcommaaccent \
    kgreenlandic Lacute lacute Lcommaaccent lcommaaccent Lcaron lcaron Ldot ldot Lslash lslash Nacute nacute \
    Ncommaaccent ncommaaccent Ncaron ncaron napostrophe Eng eng Omacron omacron Obreve obreve Ohungarumlaut \
    ohungarumlaut OE oe Racute racute Rcommaaccent rcommaaccent Rcaron rcaron Sacute sacute Scircumflex \
    scircumflex Scedilla scedilla Scaron scaron Tcedilla tcedilla Tcaron tcaron Tbar tbar Utilde utilde Umacron \
    umacron Ubreve ubreve Uring uring Uhungarumlaut uhungarumlaut Uogonek uogonek Wcircumflex wcircumflex \
    Ycircumflex ycircumflex Ydieresis Zacute zacute Zdotaccent zdotaccent Zcaron zcaron longs";

/// AGL names for other common characters.
const EXTRA_NAMES: &[(u32, &str)] = &[
    (0x0192, "florin"), (0x0218, "Scommaaccent"), (0x0219, "scommaaccent"), (0x02C6, "circumflex"), (0x02C7, "caron"),
    (0x02D8, "breve"), (0x02D9, "dotaccent"), (0x02DA, "ring"), (0x02DB, "ogonek"), (0x02DC, "tilde"),
    (0x02DD, "hungarumlaut"), (0x0300, "gravecomb"), (0x0301, "acutecomb"), (0x0303, "tildecomb"),
    (0x0309, "hookabovecomb"), (0x0323, "dotbelowcomb"), (0x03C0, "pi"), (0x1E80, "Wgrave"), (0x1E81, "wgrave"),
    (0x1E82, "Wacute"), (0x1E83, "wacute"), (0x1E84, "Wdieresis"), (0x1E85, "wdieresis"), (0x1EF2, "Ygrave"),
    (0x1EF3, "ygrave"), (0x2012, "figuredash"), (0x2013, "endash"), (0x2014, "emdash"), (0x2018, "quoteleft"),
    (0x2019, "quoteright"), (0x201A, "quotesinglbase"), (0x201B, "quotereversed"), (0x201C, "quotedblleft"),
    (0x201D, "quotedblright"), (0x201E, "quotedblbase"), (0x2020, "dagger"), (0x2021, "daggerdbl"),
    (0x2022, "bullet"), (0x2024, "onedotenleader"), (0x2025, "twodotenleader"), (0x2026, "ellipsis"),
    (0x2030, "perthousand"), (0x2032, "minute"), (0x2033, "second"), (0x2039, "guilsinglleft"),
    (0x203A, "guilsinglright"), (0x203C, "exclamdbl"), (0x2044, "fraction"), (0x20A1, "colonmonetary"),
    (0x20A3, "franc"), (0x20A4, "lira"), (0x20A7, "peseta"), (0x20AB, "dong"), (0x20AC, "Euro"),
    (0x2122, "trademark"), (0x2153, "onethird"), (0x2154, "twothirds"), (0x215B, "oneeighth"),
    (0x215C, "threeeighths"), (0x215D, "fiveeighths"), (0x215E, "seveneighths"), (0x2190, "arrowleft"),
    (0x2191, "arrowup"), (0x2192, "arrowright"), (0x2193, "arrowdown"), (0x2194, "arrowboth"), (0x2195, "arrowupdn"),
    (0x2202, "partialdiff"), (0x220F, "product"), (0x2211, "summation"), (0x2212, "minus"), (0x221A, "radical"),
    (0x221E, "infinity"), (0x222B, "integral"), (0x2248, "approxequal"), (0x2260, "notequal"),
    (0x2264, "lessequal"), (0x2265, "greaterequal"), (0x25CA, "lozenge"), (0xFB01, "fi"), (0xFB02, "fl"),
];

/// Accented Latin letters and their ASCII base letters, for PostScript names.
const FOLD_FROM: &str = "ÀÁÂÃÄÅàáâãäåÇçÈÉÊËèéêëÌÍÎÏìíîïÑñÒÓÔÕÖØòóôõöøÙÚÛÜùúûüÝýÿ";
const FOLD_TO: &str = "AAAAAAaaaaaaCcEEEEeeeeIIIIiiiiNnOOOOOOooooooUUUUuuuuYyy";

/// Unicode values of Mac Roman bytes 0x80–0xFF.
const MAC_ROMAN: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7,
    0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5,
    0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9,
    0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8, 0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211,
    0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248,
    0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D,
    0x2018, 0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0x00B7,
    0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC, 0x00D3, 0x00D4,
    0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD,
    0x02DB, 0x02C7,
];

/// The 258 standard Macintosh glyph names used by `post` format 2.0.
const MAC_GLYPH_NAMES: &str = ".notdef .null nonmarkingreturn space exclam quotedbl numbersign dollar percent \
    ampersand quotesingle parenleft parenright asterisk plus comma hyphen period slash zero one two three four five \
    six seven eight nine colon semicolon less equal greater question at A B C D E F G H I J K L M N O P Q R S T U \
    V W X Y Z bracketleft backslash bracketright asciicircum underscore grave a b c d e f g h i j k l m n o p q r \
    s t u v w x y z braceleft bar braceright asciitilde Adieresis Aring Ccedilla Eacute Ntilde Odieresis Udieresis \
    aacute agrave acircumflex adieresis atilde aring ccedilla eacute egrave ecircumflex edieresis iacute igrave \
    icircumflex idieresis ntilde oacute ograve ocircumflex odieresis otilde uacute ugrave ucircumflex udieresis \
    dagger degree cent sterling section bullet paragraph germandbls registered copyright trademark acute dieresis \
    notequal AE Oslash infinity plusminus lessequal greaterequal yen mu partialdiff summation product pi integral \
    ordfeminine ordmasculine Omega ae oslash questiondown exclamdown logicalnot radical florin approxequal Delta \
    guillemotleft guillemotright ellipsis nonbreakingspace Agrave Atilde Otilde OE oe endash emdash quotedblleft \
    quotedblright quoteleft quoteright divide lozenge ydieresis Ydieresis fraction currency guilsinglleft \
    guilsinglright fi fl daggerdbl periodcentered quotesinglbase quotedblbase perthousand Acircumflex Ecircumflex \
    Aacute Edieresis Egrave Iacute Icircumflex Idieresis Igrave Oacute Ocircumflex apple Ograve Uacute Ucircumflex \
    Ugrave dotlessi circumflex tilde macron breve dotaccent ring cedilla hungarumlaut ogonek caron Lslash lslash \
    Scaron scaron Zcaron zcaron brokenbar Eth eth Yacute yacute Thorn thorn minus multiply onesuperior twosuperior \
    threesuperior onehalf onequarter threequarters franc Gbreve gbreve Idotaccent Scedilla scedilla Cacute cacute \
    Ccaron ccaron dcroat";

/// The 391 CFF standard strings (SIDs 0–390).
const CFF_STD_STRINGS: &str = ".notdef space exclam quotedbl numbersign dollar percent ampersand quoteright \
    parenleft parenright asterisk plus comma hyphen period slash zero one two three four five six seven eight nine \
    colon semicolon less equal greater question at A B C D E F G H I J K L M N O P Q R S T U V W X Y Z bracketleft \
    backslash bracketright asciicircum underscore quoteleft a b c d e f g h i j k l m n o p q r s t u v w x y z \
    braceleft bar braceright asciitilde exclamdown cent sterling fraction yen florin section currency quotesingle \
    quotedblleft guillemotleft guilsinglleft guilsinglright fi fl endash dagger daggerdbl periodcentered paragraph \
    bullet quotesinglbase quotedblbase quotedblright guillemotright ellipsis perthousand questiondown grave acute \
    circumflex tilde macron breve dotaccent dieresis ring cedilla hungarumlaut ogonek caron emdash AE ordfeminine \
    Lslash Oslash OE ordmasculine ae dotlessi lslash oslash oe germandbls onesuperior logicalnot mu trademark Eth \
    onehalf plusminus Thorn onequarter divide brokenbar degree thorn threequarters twosuperior registered minus eth \
    multiply threesuperior copyright Aacute Acircumflex Adieresis Agrave Aring Atilde Ccedilla Eacute Ecircumflex \
    Edieresis Egrave Iacute Icircumflex Idieresis Igrave Ntilde Oacute Ocircumflex Odieresis Ograve Otilde Scaron \
    Uacute Ucircumflex Udieresis Ugrave Yacute Ydieresis Zcaron aacute acircumflex adieresis agrave aring atilde \
    ccedilla eacute ecircumflex edieresis egrave iacute icircumflex idieresis igrave ntilde oacute ocircumflex \
    odieresis ograve otilde scaron uacute ucircumflex udieresis ugrave yacute ydieresis zcaron exclamsmall \
    Hungarumlautsmall dollaroldstyle dollarsuperior ampersandsmall Acutesmall parenleftsuperior parenrightsuperior \
    twodotenleader onedotenleader zerooldstyle oneoldstyle twooldstyle threeoldstyle fouroldstyle fiveoldstyle \
    sixoldstyle sevenoldstyle eightoldstyle nineoldstyle commasuperior threequartersemdash periodsuperior \
    questionsmall asuperior bsuperior centsuperior dsuperior esuperior isuperior lsuperior msuperior nsuperior \
    osuperior rsuperior ssuperior tsuperior ff ffi ffl parenleftinferior parenrightinferior Circumflexsmall \
    hyphensuperior Gravesmall Asmall Bsmall Csmall Dsmall Esmall Fsmall Gsmall Hsmall Ismall Jsmall Ksmall Lsmall \
    Msmall Nsmall Osmall Psmall Qsmall Rsmall Ssmall Tsmall Usmall Vsmall Wsmall Xsmall Ysmall Zsmall \
    colonmonetary onefitted rupiah Tildesmall exclamdownsmall centoldstyle Lslashsmall Scaronsmall Zcaronsmall \
    Dieresissmall Brevesmall Caronsmall Dotaccentsmall Macronsmall figuredash hypheninferior Ogoneksmall Ringsmall \
    Cedillasmall questiondownsmall oneeighth threeeighths fiveeighths seveneighths onethird twothirds zerosuperior \
    foursuperior fivesuperior sixsuperior sevensuperior eightsuperior ninesuperior zeroinferior oneinferior \
    twoinferior threeinferior fourinferior fiveinferior sixinferior seveninferior eightinferior nineinferior \
    centinferior dollarinferior periodinferior commainferior Agravesmall Aacutesmall Acircumflexsmall Atildesmall \
    Adieresissmall Aringsmall AEsmall Ccedillasmall Egravesmall Eacutesmall Ecircumflexsmall Edieresissmall \
    Igravesmall Iacutesmall Icircumflexsmall Idieresissmall Ethsmall Ntildesmall Ogravesmall Oacutesmall \
    Ocircumflexsmall Otildesmall Odieresissmall OEsmall Oslashsmall Ugravesmall Uacutesmall Ucircumflexsmall \
    Udieresissmall Yacutesmall Thornsmall Ydieresissmall 001.000 001.001 001.002 001.003 Black Bold Book Light \
    Medium Regular Roman Semibold";

/// OS/2 ulUnicodeRange bits: (first code point, last code point, bit), sorted.
const UNICODE_RANGES: &[(u32, u32, u8)] = &[
    (0x0000, 0x007F, 0), (0x0080, 0x00FF, 1), (0x0100, 0x017F, 2), (0x0180, 0x024F, 3), (0x0250, 0x02AF, 4),
    (0x02B0, 0x02FF, 5), (0x0300, 0x036F, 6), (0x0370, 0x03FF, 7), (0x0400, 0x052F, 9), (0x0530, 0x058F, 10),
    (0x0590, 0x05FF, 11), (0x0600, 0x06FF, 13), (0x0700, 0x074F, 71), (0x0750, 0x077F, 13), (0x0780, 0x07BF, 72),
    (0x07C0, 0x07FF, 14), (0x0900, 0x097F, 15), (0x0980, 0x09FF, 16), (0x0A00, 0x0A7F, 17), (0x0A80, 0x0AFF, 18),
    (0x0B00, 0x0B7F, 19), (0x0B80, 0x0BFF, 20), (0x0C00, 0x0C7F, 21), (0x0C80, 0x0CFF, 22), (0x0D00, 0x0D7F, 23),
    (0x0D80, 0x0DFF, 73), (0x0E00, 0x0E7F, 24), (0x0E80, 0x0EFF, 25), (0x0F00, 0x0FFF, 70), (0x1000, 0x109F, 74),
    (0x10A0, 0x10FF, 26), (0x1100, 0x11FF, 28), (0x1200, 0x139F, 75), (0x13A0, 0x13FF, 76), (0x1400, 0x167F, 77),
    (0x1680, 0x169F, 78), (0x16A0, 0x16FF, 79), (0x1700, 0x177F, 84), (0x1780, 0x17FF, 80), (0x1800, 0x18AF, 81),
    (0x1900, 0x194F, 93), (0x1950, 0x197F, 94), (0x1980, 0x19DF, 95), (0x19E0, 0x19FF, 80), (0x1A00, 0x1A1F, 96),
    (0x1B00, 0x1B7F, 27), (0x1B80, 0x1BBF, 112), (0x1C00, 0x1C4F, 113), (0x1C50, 0x1C7F, 114), (0x1D00, 0x1DBF, 4),
    (0x1DC0, 0x1DFF, 6), (0x1E00, 0x1EFF, 29), (0x1F00, 0x1FFF, 30), (0x2000, 0x206F, 31), (0x2070, 0x209F, 32),
    (0x20A0, 0x20CF, 33), (0x20D0, 0x20FF, 34), (0x2100, 0x214F, 35), (0x2150, 0x218F, 36), (0x2190, 0x21FF, 37),
    (0x2200, 0x22FF, 38), (0x2300, 0x23FF, 39), (0x2400, 0x243F, 40), (0x2440, 0x245F, 41), (0x2460, 0x24FF, 42),
    (0x2500, 0x257F, 43), (0x2580, 0x259F, 44), (0x25A0, 0x25FF, 45), (0x2600, 0x26FF, 46), (0x2700, 0x27BF, 47),
    (0x27C0, 0x27EF, 38), (0x27F0, 0x27FF, 37), (0x2800, 0x28FF, 82), (0x2900, 0x297F, 37), (0x2980, 0x2AFF, 38),
    (0x2B00, 0x2BFF, 37), (0x2C00, 0x2C5F, 97), (0x2C60, 0x2C7F, 29), (0x2C80, 0x2CFF, 8), (0x2D00, 0x2D2F, 26),
    (0x2D30, 0x2D7F, 98), (0x2D80, 0x2DDF, 75), (0x2DE0, 0x2DFF, 9), (0x2E00, 0x2E7F, 31), (0x2E80, 0x2FFF, 59),
    (0x3000, 0x303F, 48), (0x3040, 0x309F, 49), (0x30A0, 0x30FF, 50), (0x3100, 0x312F, 51), (0x3130, 0x318F, 52),
    (0x3190, 0x319F, 59), (0x31A0, 0x31BF, 51), (0x31C0, 0x31EF, 61), (0x31F0, 0x31FF, 50), (0x3200, 0x32FF, 54),
    (0x3300, 0x33FF, 55), (0x3400, 0x4DBF, 59), (0x4DC0, 0x4DFF, 99), (0x4E00, 0x9FFF, 59), (0xA000, 0xA4CF, 83),
    (0xA500, 0xA63F, 12), (0xA640, 0xA69F, 9), (0xA700, 0xA71F, 5), (0xA720, 0xA7FF, 29), (0xA800, 0xA82F, 100),
    (0xA840, 0xA87F, 53), (0xA880, 0xA8DF, 115), (0xA900, 0xA92F, 116), (0xA930, 0xA95F, 117), (0xAA00, 0xAA5F, 118),
    (0xAC00, 0xD7AF, 56), (0xD800, 0xDFFF, 57), (0xE000, 0xF8FF, 60), (0xF900, 0xFAFF, 61), (0xFB00, 0xFB4F, 62),
    (0xFB50, 0xFDFF, 63), (0xFE00, 0xFE0F, 91), (0xFE10, 0xFE1F, 65), (0xFE20, 0xFE2F, 64), (0xFE30, 0xFE4F, 65),
    (0xFE50, 0xFE6F, 66), (0xFE70, 0xFEFF, 67), (0xFF00, 0xFFEF, 68), (0xFFF0, 0xFFFF, 69), (0x10000, 0x1013F, 101),
    (0x10140, 0x1018F, 102), (0x10190, 0x101CF, 119), (0x101D0, 0x101FF, 120), (0x10280, 0x102DF, 121),
    (0x10300, 0x1032F, 85), (0x10330, 0x1034F, 86), (0x10380, 0x1039F, 103), (0x103A0, 0x103DF, 104),
    (0x10400, 0x1044F, 87), (0x10450, 0x1047F, 105), (0x10480, 0x104AF, 106), (0x10800, 0x1083F, 107),
    (0x10900, 0x1091F, 58), (0x10920, 0x1093F, 121), (0x10A00, 0x10A5F, 108), (0x12000, 0x1247F, 110),
    (0x1D000, 0x1D24F, 88), (0x1D300, 0x1D35F, 109), (0x1D360, 0x1D37F, 111), (0x1D400, 0x1D7FF, 89),
    (0x1F000, 0x1F09F, 122), (0x20000, 0x2A6DF, 59), (0x2F800, 0x2FA1F, 61), (0xE0000, 0xE007F, 92),
    (0xE0100, 0xE01EF, 91), (0xF0000, 0x10FFFD, 90),
];

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Circle;
    use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
    use ttf_parser::gsub::SubstitutionSubtable;

    pub(super) fn polygon(points: &[(f64, f64)]) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(points[0]);
        for &p in &points[1..] {
            path.line_to(p);
        }
        path.close_path();
        path
    }

    pub(super) fn glyph(name: &str, cp: Option<u32>, advance: u16, outline: BezPath) -> Glyph {
        Glyph { name: name.into(), unicodes: cp.into_iter().collect(), advance, outline }
    }

    /// Holes drawn the same way round as their outer contours, ".notdef" out of place, a
    /// supplementary-plane glyph made of quadratics, a kerning pair naming a missing glyph.
    pub(super) fn sample() -> FontData {
        let mut a = polygon(&[(0., 0.), (600., 0.), (300., 700.)]);
        a.extend(polygon(&[(200., 150.), (400., 150.), (300., 450.)]));
        let mut o = Circle::new((350., 350.), 300.).to_path(0.1);
        o.extend(Circle::new((350., 350.), 200.).to_path(0.1));
        let mut notdef = polygon(&[(50., 0.), (450., 0.), (450., 700.), (50., 700.)]);
        notdef.extend(polygon(&[(100., 50.), (400., 50.), (400., 650.), (100., 650.)]));
        let f = [(50., 0.), (150., 0.), (150., 400.), (280., 400.), (280., 480.), (150., 480.), (150., 700.), (50., 700.)];
        let stem = |x: f64| {
            let mut p = polygon(&[(x, 0.), (x + 100., 0.), (x + 100., 480.), (x, 480.)]);
            p.extend(polygon(&[(x, 560.), (x + 100., 560.), (x + 100., 660.), (x, 660.)]));
            p
        };
        let mut fi = polygon(&f);
        fi.extend(stem(330.));
        let mut smile = BezPath::new();
        smile.move_to((100., 400.));
        smile.quad_to((100., 100.), (400., 100.));
        smile.quad_to((700., 100.), (700., 400.));
        smile.quad_to((700., 700.), (400., 700.));
        smile.quad_to((100., 700.), (100., 400.));
        smile.close_path();
        FontData {
            info: FontInfo {
                version: "1.002".into(),
                designer: "Estudio Ñandú".into(),
                copyright: "© 2026 Estudio Ñandú".into(),
                license: "Uso libre".into(),
                description: "Fuente de prueba".into(),
                line_gap: 90,
                x_height: 480,
                underline_position: -120,
                underline_thickness: 60,
                ..FontInfo::new("Mi Fuente Ñ", "Regular")
            },
            glyphs: vec![
                glyph("A", Some(0x41), 600, a),
                glyph("V", Some(0x56), 600, polygon(&[(0., 700.), (300., 0.), (600., 700.)])),
                glyph(".notdef", None, 500, notdef),
                glyph("space", Some(0x20), 250, BezPath::new()),
                glyph("O", Some(0x4F), 700, o),
                glyph("f", Some(0x66), 300, polygon(&f)),
                glyph("i", Some(0x69), 200, stem(50.)),
                glyph("fi", Some(0xFB01), 480, fi),
                glyph("smile", Some(0x1F600), 800, smile),
            ],
            kerning: vec![("A".into(), "V".into(), -80), ("V".into(), "A".into(), -60), ("A".into(), "nope".into(), -9)],
            ligatures: vec![(vec!["f".into(), "i".into()], "fi".into())],
        }
    }

    /// (tag, checksum, offset, length) of each table.
    pub(super) fn directory(font: &[u8]) -> Vec<([u8; 4], u32, usize, usize)> {
        (0..usize::from(rd16(font, 4).unwrap()))
            .map(|i| {
                let r = 12 + 16 * i;
                let field = |k| rd32(font, r + k).unwrap();
                (font[r..r + 4].try_into().unwrap(), field(4), field(8) as usize, field(12) as usize)
            })
            .collect()
    }

    pub(super) fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> &'a [u8] {
        let (_, _, at, len) = directory(font).into_iter().find(|t| &t.0 == tag).unwrap();
        &font[at..at + len]
    }

    fn outline(face: &Face, c: char) -> BezPath {
        let mut sink = PathSink(BezPath::new());
        face.outline_glyph(face.glyph_index(c).unwrap(), &mut sink).unwrap();
        sink.0
    }

    #[test]
    fn tables_are_sorted_aligned_and_checksummed() {
        let ttf_tags = "GPOS GSUB OS/2 cmap glyf head hhea hmtx kern loca maxp name post";
        let otf_tags = "CFF  GPOS GSUB OS/2 cmap head hhea hmtx kern maxp name post";
        for (font, tags) in [(write_ttf(&sample()).unwrap(), ttf_tags), (write_otf(&sample()).unwrap(), otf_tags)] {
            let dir = directory(&font);
            let listed: Vec<String> = dir.iter().map(|t| String::from_utf8_lossy(&t.0).into_owned()).collect();
            assert_eq!(listed.join(" "), tags);
            for (tag, sum, at, len) in &dir {
                assert_eq!(at % 4, 0);
                let mut data = font[*at..at + len].to_vec();
                if tag == b"head" {
                    data[8..12].fill(0);
                }
                assert_eq!(checksum(&data), *sum, "{}", String::from_utf8_lossy(tag));
            }
            assert_eq!(checksum(&font), 0xB1B0_AFBA);
            assert_eq!(font.len() % 4, 0);
        }
    }

    fn check_face(font: &[u8], cff: bool) {
        let face = Face::parse(font, 0).unwrap();
        assert_eq!(face.number_of_glyphs(), 9);
        assert_eq!(face.glyph_name(GlyphId(0)), Some(".notdef"));
        assert_eq!(face.glyph_hor_advance(GlyphId(0)), Some(500));
        let gid = |c| face.glyph_index(c).unwrap();
        let expected = [('A', "A", 600), ('V', "V", 600), (' ', "space", 250), ('O', "O", 700), ('f', "f", 300),
            ('i', "i", 200), ('\u{FB01}', "fi", 480), ('\u{1F600}', "smile", 800)];
        for (c, name, advance) in expected {
            assert_eq!(face.glyph_name(gid(c)), Some(name));
            assert_eq!(face.glyph_hor_advance(gid(c)), Some(advance));
        }
        for (c, want) in [('A', [0, 0, 600, 700]), ('O', [50, 50, 650, 650]), ('\u{1F600}', [100, 100, 700, 700])] {
            let b = face.glyph_bounding_box(gid(c)).unwrap();
            let got = [b.x_min, b.y_min, b.x_max, b.y_max];
            assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 1), "{c}: {got:?}");
        }
        assert_eq!(face.glyph_bounding_box(gid(' ')), None);

        // Kerning through the `kern` table and through GPOS, both read by ttf-parser.
        let kern = face.tables().kern.unwrap().subtables.into_iter().next().unwrap();
        assert_eq!(kern.glyphs_kerning(gid('A'), gid('V')), Some(-80));
        assert_eq!(kern.glyphs_kerning(gid('V'), gid('A')), Some(-60));
        let gpos = face.tables().gpos.unwrap();
        let feature = gpos.features.find(Tag::from_bytes(b"kern")).unwrap();
        let lookup = gpos.lookups.get(feature.lookup_indices.get(0).unwrap()).unwrap();
        let Some(PositioningSubtable::Pair(PairAdjustment::Format1 { coverage, sets })) = lookup.subtables.get(0) else {
            panic!("no pair adjustment");
        };
        let set = sets.get(coverage.get(gid('A')).unwrap()).unwrap();
        assert_eq!(set.get(gid('V')).unwrap().0.x_advance, -80);

        // The fi ligature.
        let gsub = face.tables().gsub.unwrap();
        let feature = gsub.features.find(Tag::from_bytes(b"liga")).unwrap();
        let lookup = gsub.lookups.get(feature.lookup_indices.get(0).unwrap()).unwrap();
        let Some(SubstitutionSubtable::Ligature(lig)) = lookup.subtables.get(0) else { panic!("no ligature") };
        let ligature = lig.ligature_sets.get(lig.coverage.get(gid('f')).unwrap()).unwrap().get(0).unwrap();
        assert_eq!(ligature.glyph, gid('\u{FB01}'));
        assert_eq!(ligature.components.get(0), Some(gid('i')));

        // Holes stay empty under the nonzero rule; outer contours turn the format's way.
        for (c, hole, ink) in [('A', (300., 250.), (100., 50.)), ('O', (350., 350.), (350., 100.))] {
            let path = outline(&face, c);
            assert_eq!(path.winding(hole.into()), 0, "{c}: the hole is filled");
            assert_ne!(path.winding(ink.into()), 0, "{c}: the ink is empty");
            let areas: Vec<f64> = contours_of(&path).unwrap().iter().map(|c| area(c)).collect();
            assert_eq!(areas.len(), 2);
            let (outer, inner) = if areas[0].abs() > areas[1].abs() { (areas[0], areas[1]) } else { (areas[1], areas[0]) };
            assert!(if cff { outer > 0.0 && inner < 0.0 } else { outer < 0.0 && inner > 0.0 }, "{c}: {areas:?}");
        }
        let fi = outline(&face, '\u{FB01}');
        assert!([(100., 200.), (380., 200.), (380., 600.)].iter().all(|&p| fi.winding(p.into()) != 0));

        // Names in both encodings, metrics and style bits.
        assert_eq!(read_name(&face, 1).as_deref(), Some("Mi Fuente Ñ"));
        assert_eq!(read_name(&face, 4).as_deref(), Some("Mi Fuente Ñ Regular"));
        assert_eq!(read_name(&face, 6).as_deref(), Some("MiFuenteN-Regular"));
        let mac: Vec<String> = face
            .names()
            .into_iter()
            .filter(|n| n.platform_id == PlatformId::Macintosh && n.name_id == 1)
            .map(|n| from_mac_roman(n.name))
            .collect();
        assert_eq!(mac, ["Mi Fuente Ñ"]);
        let os2 = table(font, b"OS/2");
        assert_eq!(rd16(os2, 62).unwrap() & 0xE1, 0xC0); // Regular + USE_TYPO_METRICS
        assert_eq!((face.ascender(), face.descender(), face.line_gap()), (800, -200, 90));
        assert_eq!((face.x_height(), face.capital_height()), (Some(480), Some(700)));
        assert_eq!(rd16(os2, 74).unwrap(), 800); // usWinAscent
        assert_eq!(rd16(os2, 76).unwrap(), 200); // usWinDescent
        assert_eq!(rd32(os2, 42).unwrap() & 1, 1); // Basic Latin
        assert_ne!(rd32(os2, 46).unwrap() & (1 << 25), 0); // non-BMP characters
        assert_eq!(rd16(os2, 94).unwrap(), 2); // usMaxContext
    }

    #[test]
    fn truetype_reads_back() {
        check_face(&write_ttf(&sample()).unwrap(), false);
    }

    #[test]
    fn cff_reads_back() {
        check_face(&write_otf(&sample()).unwrap(), true);
    }

    #[test]
    fn round_trip_through_read_font() {
        let src = sample();
        for font in [write_ttf(&src).unwrap(), write_otf(&src).unwrap()] {
            let back = read_font(&font, 0).unwrap();
            assert_eq!(back.info, src.info);
            let names: Vec<&str> = back.glyphs.iter().map(|g| g.name.as_str()).collect();
            assert_eq!(names, [".notdef", "A", "V", "space", "O", "f", "i", "fi", "smile"]);
            for g in &src.glyphs {
                let b = back.glyphs.iter().find(|b| b.name == g.name).unwrap();
                assert_eq!((&b.unicodes, b.advance), (&g.unicodes, g.advance), "{}", g.name);
                if g.outline.segments().next().is_some() {
                    let (x, y) = (g.outline.bounding_box(), b.outline.bounding_box());
                    let d = [x.x0 - y.x0, x.y0 - y.y0, x.x1 - y.x1, x.y1 - y.y1];
                    assert!(d.iter().all(|d| d.abs() <= 1.0), "{}: {x:?} vs {y:?}", g.name);
                }
            }
            let kerning = [("A", "V", -80), ("V", "A", -60)].map(|(l, r, v)| (l.to_string(), r.to_string(), v));
            assert_eq!(back.kerning, kerning);
            assert_eq!(back.ligatures, [(vec!["f".to_string(), "i".to_string()], "fi".to_string())]);
            // Writing what was read gives the same font again.
            let again = read_font(&write_ttf(&back).unwrap(), 0).unwrap();
            assert_eq!((again.info, again.kerning, again.ligatures), (back.info, back.kerning, back.ligatures));
        }
    }

    #[test]
    fn quadratics_stay_close_to_the_cubics() {
        let face_data = write_ttf(&sample()).unwrap();
        let face = Face::parse(&face_data, 0).unwrap();
        let (mut worst, mut quads) = (0f64, 0);
        for seg in outline(&face, 'O').segments() {
            quads += usize::from(matches!(seg, PathSeg::Quad(_)));
            for k in 0..=10 {
                let d = seg.eval(f64::from(k) / 10.0).distance(Point::new(350., 350.));
                worst = worst.max((d - 300.).abs().min((d - 200.).abs()));
            }
        }
        assert!(worst < 1.0, "off by {worst}");
        assert!(quads <= 40, "{quads} quadratics for two circles");
    }

    #[test]
    fn woff_wraps_every_table() {
        let ttf = write_ttf(&sample()).unwrap();
        let woff = write_woff(&ttf).unwrap();
        assert_eq!(&woff[..4], b"wOFF");
        assert_eq!(rd32(&woff, 4), rd32(&ttf, 0));
        assert_eq!(rd32(&woff, 8).unwrap() as usize, woff.len());
        assert_eq!(rd32(&woff, 16).unwrap() as usize, ttf.len());
        assert!(woff.len() < ttf.len());
        let dir = directory(&ttf);
        assert_eq!(usize::from(rd16(&woff, 12).unwrap()), dir.len());
        for (i, (tag, sum, at, len)) in dir.iter().enumerate() {
            let e = 44 + 20 * i;
            assert_eq!(&woff[e..e + 4], tag);
            let field = |k| rd32(&woff, e + k).unwrap() as usize;
            let (offset, stored, original) = (field(4), field(8), field(12));
            assert_eq!(offset % 4, 0);
            let data = &woff[offset..offset + stored];
            let data = if stored < original { miniz_oxide::inflate::decompress_to_vec_zlib(data).unwrap() } else { data.to_vec() };
            assert_eq!(data, &ttf[*at..at + len]);
            assert_eq!(field(16) as u32, *sum);
        }
        assert!(write_woff(b"not a font").is_err());
        assert!(write_woff(&[b"ttcf".as_slice(), &ttf].concat()).is_err());
    }

    #[test]
    fn defaults_style_names_and_missing_notdef() {
        let x = polygon(&[(0., 0.), (500., 0.), (500., 450.), (0., 450.)]);
        let f = FontData {
            info: FontInfo { family: "Prueba".into(), style: "Light Italic".into(), italic_angle: -12.0, ..Default::default() },
            glyphs: vec![glyph("x", Some(0x78), 500, x), glyph("ñ", Some(0xF1), 500, BezPath::new())],
            ..Default::default()
        };
        for font in [write_ttf(&f).unwrap(), write_otf(&f).unwrap()] {
            let face = Face::parse(&font, 0).unwrap();
            assert_eq!(face.number_of_glyphs(), 3);
            assert_eq!(face.glyph_name(GlyphId(0)), Some(".notdef"));
            assert_eq!(face.glyph_hor_advance(GlyphId(0)), Some(500));
            assert_eq!(face.glyph_name(face.glyph_index('ñ').unwrap()), Some("ntilde"));
            assert_eq!((face.units_per_em(), face.weight().to_number()), (1000, 300));
            assert_eq!((face.ascender(), face.descender(), face.x_height()), (800, -200, Some(450)));
            assert!(face.is_italic());
            let names: Vec<Option<String>> = [1, 2, 4, 6, 16, 17].iter().map(|&id| read_name(&face, id)).collect();
            let expected = ["Prueba Light", "Italic", "Prueba Light Italic", "Prueba-LightItalic", "Prueba", "Light Italic"];
            assert_eq!(names, expected.map(|s| Some(s.to_string())));
            let back = read_font(&font, 0).unwrap();
            assert_eq!((back.info.family.as_str(), back.info.style.as_str(), back.info.italic_angle), ("Prueba", "Light Italic", -12.0));
        }
        // CFF fonts on other ems carry a FontMatrix.
        let big = FontData { info: FontInfo { upm: 2048, ..f.info.clone() }, ..f.clone() };
        let font = write_otf(&big).unwrap();
        let matrix = Face::parse(&font, 0).unwrap().tables().cff.unwrap().matrix();
        assert!((matrix.sx - 1.0 / 2048.0).abs() < 1e-9 && matrix.ky == 0.0);
    }

    #[test]
    fn many_kerning_pairs_use_extension_lookups() {
        let mut f = FontData::default();
        let triangle = polygon(&[(0., 0.), (100., 0.), (0., 100.)]);
        for k in 0..400 {
            f.glyphs.push(glyph(&format!("g{k}"), Some(0xE000 + k), 500, triangle.clone()));
            for b in 0..100 {
                f.kerning.push((format!("g{k}"), format!("g{}", (k + b) % 400), -((b % 50) as i16 + 1)));
            }
        }
        let font = write_ttf(&f).unwrap();
        assert_eq!(read_font(&font, 0).unwrap().kerning.len(), 40_000);
        let face = Face::parse(&font, 0).unwrap();
        let lookup = face.tables().gpos.unwrap().lookups.get(0).unwrap();
        assert!(lookup.subtables.len() > 1);
        let g = |k: u32| face.glyph_index(char::from_u32(0xE000 + k).unwrap()).unwrap();
        let found = lookup.subtables.into_iter::<PositioningSubtable>().find_map(|sub| match sub {
            PositioningSubtable::Pair(PairAdjustment::Format1 { coverage, sets }) => {
                sets.get(coverage.get(g(399))?)?.get(g(4)).map(|v| v.0.x_advance)
            }
            _ => None,
        });
        assert_eq!(found, Some(-6));
        let kern = face.tables().kern.unwrap().subtables.into_iter().next().unwrap();
        assert_eq!(kern.glyphs_kerning(g(0), g(1)), Some(-2));
    }

    #[test]
    fn collections_and_bad_input() {
        let (ttf, otf) = (write_ttf(&sample()).unwrap(), write_otf(&sample()).unwrap());
        // A two-font collection: header, then both fonts with their offsets moved.
        let mut ttc = Vec::new();
        ttc.tag(b"ttcf");
        ttc.u32(0x0001_0000);
        ttc.u32(2);
        ttc.u32(20);
        ttc.u32(20 + ttf.len() as u32);
        for font in [&ttf, &otf] {
            let base = ttc.len() as u32;
            let mut font = font.to_vec();
            for i in 0..usize::from(rd16(&font, 4).unwrap()) {
                let r = 12 + 16 * i + 8;
                let moved = rd32(&font, r).unwrap() + base;
                font[r..r + 4].copy_from_slice(&moved.to_be_bytes());
            }
            ttc.extend(font);
        }
        let second = read_font(&ttc, 1).unwrap();
        assert_eq!((second.glyphs.len(), second.glyphs[1].name.as_str()), (9, "A"));
        assert!(read_font(&ttc, 2).is_err());

        assert!(read_font(&[], 0).is_err());
        assert!(read_font(b"wOFF and more bytes", 0).is_err());
        let mut nan = sample();
        nan.glyphs[0].outline.line_to((f64::NAN, 0.0));
        assert!(write_ttf(&nan).is_err() && write_otf(&nan).is_err());
        let mut far = sample();
        far.glyphs[0].outline.line_to((0.0, 40000.0));
        assert!(write_ttf(&far).is_err());
        assert!(write_ttf(&FontData { info: FontInfo { upm: 5, ..Default::default() }, ..Default::default() }).is_err());

        // Damaged files: cut short anywhere, or bytes scrambled inside each table.
        let mut seed = 0x2545_F491u32;
        for font in [&ttf, &otf] {
            for cut in (0..font.len()).step_by(53) {
                let _ = read_font(&font[..cut], 0);
                let _ = write_woff(&font[..cut]);
            }
            let directory_size = 12 + 16 * directory(font).len();
            for (at, len) in std::iter::once((0, directory_size)).chain(directory(font).into_iter().map(|t| (t.2, t.3))) {
                for _ in 0..12 {
                    let mut bytes = font.to_vec();
                    for _ in 0..6 {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        bytes[at + seed as usize % len] = (seed >> 24) as u8;
                    }
                    let _ = read_font(&bytes, 0).map(|f| write_ttf(&f));
                    if at == 0 {
                        let _ = write_woff(&bytes);
                    }
                }
            }
        }
    }

    #[test]
    fn names_and_tables() {
        assert_eq!(ASCII_NAMES.split_whitespace().count(), 95);
        assert_eq!(LATIN1_NAMES.split_whitespace().count(), 96);
        assert_eq!(LATIN_EXT_A_NAMES.split_whitespace().count(), 128);
        assert_eq!(MAC_GLYPH_NAMES.split_whitespace().count(), 258);
        assert_eq!(CFF_STD_STRINGS.split_whitespace().count(), 391);
        assert_eq!(FOLD_FROM.chars().count(), FOLD_TO.chars().count());
        assert!(UNICODE_RANGES.windows(2).all(|w| w[0].1 < w[1].0));
        let cases = [('A', "A"), (' ', "space"), ('0', "zero"), ('é', "eacute"), ('Ñ', "Ntilde"), ('ł', "lslash"),
            ('€', "Euro"), ('ﬁ', "fi"), ('\u{A0}', "uni00A0"), ('Ж', "uni0416"), ('😀', "u1F600")];
        for (c, name) in cases {
            assert_eq!(glyph_name_for(c), name);
        }
        assert_eq!(postscript_name("Mi Fuente Ñandú", "Bold Italic"), "MiFuenteNandu-BoldItalic");
        assert_eq!(clean_version(" Version 2.010; ttfautohint"), "2.010");
        let mut used = HashSet::new();
        let names: Vec<String> = ["a", "a", "a.1"].iter().map(|n| unique_name(n, &mut used, 63)).collect();
        assert_eq!(names, ["a", "a.1", "a.1.1"]);
        assert_eq!(from_mac_roman(&to_mac_roman("Ñandú © ﬁ").unwrap()), "Ñandú © ﬁ");
        assert_eq!(to_mac_roman("Ж"), None);
    }
}

#[cfg(test)]
mod format_tests {
    use super::tests::{directory, glyph, polygon, sample, table};
    use super::*;

    const TRANSFORM_WOFF2: &[u8] = include_bytes!("testdata/fonts/transform.woff2");
    const TRANSFORM_TTF: &[u8] = include_bytes!("testdata/fonts/transform.ttf");
    const HMTX_WOFF2: &[u8] = include_bytes!("testdata/fonts/transform-hmtx.woff2");
    const HMTX_TTF: &[u8] = include_bytes!("testdata/fonts/transform-hmtx.ttf");
    const HMTX_LSB_WOFF2: &[u8] = include_bytes!("testdata/fonts/transform-hmtx-lsb.woff2");
    const HMTX_LSB_TTF: &[u8] = include_bytes!("testdata/fonts/transform-hmtx-lsb.ttf");
    const TYPE1_PFB: &[u8] = include_bytes!("testdata/fonts/type1.pfb");
    const TYPE1_HEX_PFA: &[u8] = include_bytes!("testdata/fonts/type1-hex.pfa");
    const TYPE1_BIN_PFA: &[u8] = include_bytes!("testdata/fonts/type1-bin.pfa");

    fn quick() -> Woff2Options {
        Woff2Options { quality: 4, ..Default::default() }
    }

    /// Fast, and without the glyph transform.
    fn plain() -> Woff2Options {
        Woff2Options { quality: 4, transform: false, ..Default::default() }
    }

    fn names(f: &FontData) -> Vec<&str> {
        f.glyphs.iter().map(|g| g.name.as_str()).collect()
    }

    fn glyph_named<'a>(f: &'a FontData, name: &str) -> &'a Glyph {
        f.glyphs.iter().find(|g| g.name == name).unwrap_or_else(|| panic!("no glyph {name}: {:?}", names(f)))
    }

    fn boxes_match(a: &BezPath, b: &BezPath, tol: f64) -> bool {
        let (empty_a, empty_b) = (a.segments().next().is_none(), b.segments().next().is_none());
        if empty_a || empty_b {
            return empty_a == empty_b;
        }
        let (x, y) = (a.bounding_box(), b.bounding_box());
        [x.x0 - y.x0, x.y0 - y.y0, x.x1 - y.x1, x.y1 - y.y1].iter().all(|d| d.abs() <= tol)
    }

    /// Asserts two fonts hold the same glyphs: names and order, advances, outline boxes and
    /// (when `unicodes`) code points.
    fn assert_same_glyphs(a: &FontData, b: &FontData, tol: f64, unicodes: bool, what: &str) {
        assert_eq!(names(a), names(b), "{what}: glyph names");
        for (x, y) in a.glyphs.iter().zip(&b.glyphs) {
            assert_eq!(x.advance, y.advance, "{what}: advance of {}", x.name);
            if unicodes {
                assert_eq!(x.unicodes, y.unicodes, "{what}: code points of {}", x.name);
            }
            let ok = boxes_match(&x.outline, &y.outline, tol);
            assert!(ok, "{what}: outline of {}: {:?} vs {:?}", x.name, x.outline.bounding_box(), y.outline.bounding_box());
        }
    }

    /// Tables of an sfnt by tag, with the head checksum adjustment zeroed.
    fn tables_of(sfnt: &[u8]) -> BTreeMap<[u8; 4], Vec<u8>> {
        directory(sfnt)
            .into_iter()
            .map(|(tag, _, at, len)| {
                let mut data = sfnt[at..at + len].to_vec();
                if &tag == b"head" {
                    data[8..12].fill(0);
                }
                (tag, data)
            })
            .collect()
    }

    fn make_ttc(fonts: &[&[u8]]) -> Vec<u8> {
        let mut ttc = Vec::new();
        ttc.tag(b"ttcf");
        ttc.u32(0x0001_0000);
        ttc.u32(fonts.len() as u32);
        let mut at = 12 + 4 * fonts.len();
        for font in fonts {
            ttc.u32(at as u32);
            at += font.len();
        }
        for font in fonts {
            let base = ttc.len() as u32;
            let mut font = font.to_vec();
            for i in 0..usize::from(rd16(&font, 4).unwrap()) {
                let r = 12 + 16 * i + 8;
                let moved = rd32(&font, r).unwrap() + base;
                font[r..r + 4].copy_from_slice(&moved.to_be_bytes());
            }
            ttc.extend(font);
        }
        ttc
    }

    fn push_255(out: &mut Vec<u8>, v: usize) {
        match v {
            0..=252 => out.push(v as u8),
            253..=505 => out.extend([255, (v - 253) as u8]),
            506..=761 => out.extend([254, (v - 506) as u8]),
            _ => {
                out.push(253);
                out.u16(v as u16);
            }
        }
    }

    /// A WOFF2 file from a directory (with the collection header, if any) and a packed stream.
    fn raw_woff2(flavor: u32, tables: u16, directory: &[u8], packed: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.tag(b"wOF2");
        out.u32(flavor);
        out.u32((48 + directory.len() + packed.len()) as u32);
        out.u16(tables);
        out.u16(0);
        out.u32(0);
        out.u32(packed.len() as u32);
        out.u32(0);
        out.extend([0u8; 20]);
        out.extend_from_slice(directory);
        out.extend_from_slice(packed);
        out
    }

    /// A WOFF2 collection whose fonts share nothing; tables stay untransformed.
    fn woff2_collection(fonts: &[&[u8]]) -> Vec<u8> {
        let (mut directory, mut stream, mut entries, mut count) = (Vec::new(), Vec::new(), Vec::new(), 0usize);
        for font in fonts {
            let (flavor, tables) = sfnt_directory(font).unwrap();
            let mut indices = Vec::new();
            for t in &tables {
                let known = WOFF2_TAGS.iter().position(|k| **k == t.tag);
                directory.push(known.map_or(63, |i| i as u8) | if matches!(&t.tag, b"glyf" | b"loca") { 3 << 6 } else { 0 });
                if known.is_none() {
                    directory.extend_from_slice(&t.tag);
                }
                push_base128(&mut directory, t.len as u32);
                stream.extend_from_slice(&font[t.at..t.at + t.len]);
                indices.push(count);
                count += 1;
            }
            entries.push((flavor, indices));
        }
        directory.u32(0x0001_0000);
        push_255(&mut directory, entries.len());
        for (flavor, indices) in entries {
            push_255(&mut directory, indices.len());
            directory.u32(flavor);
            indices.into_iter().for_each(|i| push_255(&mut directory, i));
        }
        raw_woff2(0x7474_6366, count as u16, &directory, &brotli_encode(&stream, 4).unwrap())
    }

    // ── Detection ───────────────────────────────────────────────────────────────────────────

    #[test]
    fn formats_are_detected_by_content_then_extension() {
        let ttf = write_ttf(&sample()).unwrap();
        let all: Vec<(Vec<u8>, FontFormat)> = vec![
            (ttf.clone(), FontFormat::Ttf),
            (write_otf(&sample()).unwrap(), FontFormat::Otf),
            (make_ttc(&[&ttf, &ttf]), FontFormat::Ttc),
            (write_woff(&ttf).unwrap(), FontFormat::Woff),
            (write_woff2(&ttf, &quick()).unwrap(), FontFormat::Woff2),
            (write_eot(&ttf, &[]).unwrap(), FontFormat::Eot),
            (write_svg_font(&sample(), true).into_bytes(), FontFormat::Svg),
            (write_type1(&sample()).unwrap(), FontFormat::Type1),
            (TYPE1_PFB.to_vec(), FontFormat::Type1),
            (write_ufoz(&sample()).unwrap(), FontFormat::Ufo),
        ];
        let mut labels = HashSet::new();
        for (bytes, want) in &all {
            assert_eq!(FontFormat::detect(bytes, ""), Some(*want), "{want:?}");
            assert_eq!(FontFormat::detect(bytes, "pdf"), Some(*want), "content wins over the extension: {want:?}");
            labels.insert(want.label());
        }
        assert_eq!(labels.len(), 9);
        // Text variants: a BOM and a comment before the SVG; a PFA that starts with blank lines.
        let svg = [b"\xEF\xBB\xBF\n".as_slice(), b"<!-- x -->\n", b"<svg><font horiz-adv-x=\"500\"></font></svg>"].concat();
        assert_eq!(FontFormat::detect(&svg, ""), Some(FontFormat::Svg));
        assert_eq!(FontFormat::detect(b"\n\n%!FontType1-1.0: X\n", ""), Some(FontFormat::Type1));
        assert_eq!(FontFormat::detect(b"<svg><rect/></svg>", ""), None); // an SVG without a font
        assert_eq!(FontFormat::detect(b"<svg><rect/></svg>", "svg"), Some(FontFormat::Svg)); // told by its name
        // The extension decides when the bytes say nothing, with or without the dot, in any case.
        for (ext, want) in [("ttf", FontFormat::Ttf), (".OTF", FontFormat::Otf), ("ttc", FontFormat::Ttc), ("woff", FontFormat::Woff),
            ("WOFF2", FontFormat::Woff2), ("eot", FontFormat::Eot), ("svg", FontFormat::Svg), ("pfb", FontFormat::Type1),
            ("pfa", FontFormat::Type1), ("ufo", FontFormat::Ufo), ("ufoz", FontFormat::Ufo)] {
            assert_eq!(FontFormat::detect(b"", ext), Some(want), "{ext}");
        }
        assert_eq!(FontFormat::detect(b"hello", ""), None);
        assert_eq!(FontFormat::detect(b"", "txt"), None);
        assert_eq!(FontFormat::detect(&[], ""), None);
        // A zip that is not a UFO.
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"hola").unwrap();
        let plain_zip = z.finish().unwrap().into_inner();
        assert_eq!(FontFormat::detect(&plain_zip, "zip"), None);
        assert_eq!(FontFormat::detect(&plain_zip, "ufoz"), Some(FontFormat::Ufo));
        assert!(read_any(b"hola", "", 0).unwrap_err().contains("No reconozco"));
    }

    #[test]
    fn counts_the_fonts_in_a_file() {
        let (ttf, otf) = (write_ttf(&sample()).unwrap(), write_otf(&sample()).unwrap());
        assert_eq!(font_count(&ttf, "ttf"), 1);
        assert_eq!(font_count(&make_ttc(&[&ttf, &otf]), "ttc"), 2);
        assert_eq!(font_count(&woff2_collection(&[&ttf, &otf]), "woff2"), 2);
        assert_eq!(font_count(&write_woff2(&ttf, &quick()).unwrap(), "woff2"), 1);
        let two = "<svg><defs><font horiz-adv-x='500'><glyph unicode='a' d='M0 0L1 0L1 1Z'/></font><font horiz-adv-x='600'/></defs></svg>";
        assert_eq!(font_count(two.as_bytes(), "svg"), 2);
        assert_eq!(font_count(b"nothing here", ""), 0);
        assert_eq!(font_count(&[], ""), 0);
    }

    // ── sfnt wrappers ───────────────────────────────────────────────────────────────────────

    #[test]
    fn sfnt_wrappers_give_the_same_font_back() {
        let meta = WoffMeta {
            vendor: "Estudio Ñandú".into(),
            vendor_url: "https://example.com".into(),
            license: "Uso libre & <gratis>".into(),
            license_url: "https://example.com/licencia".into(),
            description: "Fuente de prueba".into(),
        };
        let with_meta = Woff2Options { quality: 4, meta: Some(meta.clone()), ..Default::default() };
        for (label, sfnt) in [("ttf", write_ttf(&sample()).unwrap()), ("otf", write_otf(&sample()).unwrap())] {
            let want = read_font(&sfnt, 0).unwrap();
            let wrapped: Vec<(&str, Vec<u8>, &str)> = vec![
                ("woff", write_woff(&sfnt).unwrap(), "woff"),
                ("woff+meta", write_woff_with(&sfnt, Some(&meta)).unwrap(), "woff"),
                ("woff2", write_woff2(&sfnt, &quick()).unwrap(), "woff2"),
                ("woff2 plain", write_woff2(&sfnt, &plain()).unwrap(), "woff2"),
                ("woff2 best", write_woff2(&sfnt, &Woff2Options::default()).unwrap(), "woff2"),
                ("woff2 fastest", write_woff2(&sfnt, &Woff2Options { quality: 0, ..Default::default() }).unwrap(), "woff2"),
                ("woff2+meta", write_woff2(&sfnt, &with_meta).unwrap(), "woff2"),
                ("eot", write_eot(&sfnt, &[]).unwrap(), "eot"),
                ("eot+sites", write_eot(&sfnt, &["https://a.example".into(), "https://b.example".into()]).unwrap(), "eot"),
            ];
            for (what, bytes, ext) in wrapped {
                let what = format!("{label} in {what}");
                let got = read_any(&bytes, ext, 0).unwrap();
                assert_same_glyphs(&want, &got, 0.0, true, &what);
                assert_eq!((&got.info, &got.kerning, &got.ligatures), (&want.info, &want.kerning, &want.ligatures), "{what}");
                // The unpacked sfnt carries the very same tables, and is itself checksummed right.
                let unpacked = match ext {
                    "woff" => unwrap_woff(&bytes).unwrap(),
                    "woff2" => unwrap_woff2(&bytes, 0).unwrap(),
                    _ => unwrap_eot(&bytes).unwrap(),
                };
                let (mut mine, mut theirs) = (tables_of(&unpacked), tables_of(&sfnt));
                if ext == "woff2" && parse_woff2(&bytes).unwrap().tables.iter().any(|t| t.transformed) {
                    // The glyph data is rebuilt, not copied: it must hold the same, which the transform shows.
                    let canonical = |t: &BTreeMap<[u8; 4], Vec<u8>>| transform_glyf(&t[b"glyf"], &t[b"loca"], &t[b"head"], &t[b"maxp"]);
                    assert_eq!(canonical(&mine), canonical(&theirs), "{what}: glyph data");
                    for t in [&mut mine, &mut theirs] {
                        t.remove(b"glyf");
                        t.remove(b"loca");
                    }
                }
                assert_eq!(mine, theirs, "{what}: tables");
                assert_eq!(checksum(&unpacked), 0xB1B0_AFBA, "{what}: checksum");
            }
        }
    }

    #[test]
    fn woff_metadata_blocks_hold_the_xml() {
        let ttf = write_ttf(&sample()).unwrap();
        let meta = WoffMeta {
            vendor: "Estudio Ñandú".into(),
            vendor_url: "https://example.com".into(),
            license: "Uso libre & <gratis>".into(),
            license_url: "https://example.com/l".into(),
            description: "Prueba".into(),
        };
        let xml = meta_xml(&meta).unwrap();
        for want in ["<metadata version=\"1.0\">", "<vendor name=\"Estudio Ñandú\" url=\"https://example.com\"/>", "<license url=\"https://example.com/l\">",
            "<text>Uso libre &amp; &lt;gratis&gt;</text>", "<description>"] {
            assert!(xml.contains(want), "{want} in {xml}");
        }
        assert!(roxmltree::Document::parse(&xml).is_ok());
        assert_eq!(meta_xml(&WoffMeta::default()), None);
        assert_eq!(write_woff_with(&ttf, None).unwrap(), write_woff(&ttf).unwrap());
        assert_eq!(write_woff_with(&ttf, Some(&WoffMeta::default())).unwrap(), write_woff(&ttf).unwrap());

        // WOFF 1.0: metadata offset, compressed and original length at bytes 24..36, 4-byte aligned.
        let woff = write_woff_with(&ttf, Some(&meta)).unwrap();
        let (at, packed, orig) = (rd32(&woff, 24).unwrap() as usize, rd32(&woff, 28).unwrap() as usize, rd32(&woff, 32).unwrap() as usize);
        assert_eq!((at % 4, rd32(&woff, 8).unwrap() as usize), (0, woff.len()));
        let text = miniz_oxide::inflate::decompress_to_vec_zlib(&woff[at..at + packed]).unwrap();
        assert_eq!((text.len(), String::from_utf8(text).unwrap()), (orig, xml.clone()));
        assert_eq!(rd32(&woff, 36).unwrap(), 0); // no private data
        // WOFF 2.0: the same fields (28..40), Brotli-compressed.
        let woff2 = write_woff2(&ttf, &Woff2Options { quality: 5, meta: Some(meta), ..Default::default() }).unwrap();
        let (at, packed, orig) = (rd32(&woff2, 28).unwrap() as usize, rd32(&woff2, 32).unwrap() as usize, rd32(&woff2, 36).unwrap() as usize);
        assert_eq!((at % 4, rd32(&woff2, 8).unwrap() as usize), (0, woff2.len()));
        let text = brotli_decode(&woff2[at..at + packed], orig).unwrap();
        assert_eq!(String::from_utf8(text).unwrap(), xml);
        assert_eq!(rd32(&write_woff2(&ttf, &quick()).unwrap(), 28), Some(0));
    }

    #[test]
    fn woff2_directory_follows_the_format() {
        let ttf = write_ttf(&sample()).unwrap();
        let w = write_woff2(&ttf, &plain()).unwrap();
        let file = parse_woff2(&w).unwrap();
        let tags: Vec<String> = file.tables.iter().map(|t| String::from_utf8_lossy(&t.tag).into_owned()).collect();
        // Sorted by tag, except that loca follows glyf; nothing is transformed.
        assert_eq!(tags.join(","), "GPOS,GSUB,OS/2,cmap,glyf,loca,head,hhea,hmtx,kern,maxp,name,post");
        assert!(file.tables.iter().all(|t| !t.transformed));
        // Known tags take one byte each: flag 27 is GPOS, 28 GSUB.
        assert_eq!((w[48], WOFF2_TAGS[27], WOFF2_TAGS[28]), (27, b"GPOS", b"GSUB"));
        // With the transform, glyf and loca are transformed (the loca to nothing) and nothing else.
        let made = write_woff2(&ttf, &quick()).unwrap();
        let file = parse_woff2(&made).unwrap();
        let flagged: Vec<(&str, bool, usize)> = file.tables.iter().filter(|t| t.transformed).map(|t| (if &t.tag == b"glyf" { "glyf" } else { "loca" }, true, t.stream_len)).collect();
        assert_eq!(flagged.len(), 2);
        assert!(flagged[0].0 == "glyf" && flagged[0].2 > 0 && flagged[1] == ("loca", true, 0));
        // An unknown table is written with flag 63 and its tag.
        let mut odd: Vec<([u8; 4], Vec<u8>)> = tables_of(&ttf).into_iter().collect();
        odd.push((*b"ZZZZ", vec![1, 2, 3, 4, 5]));
        let odd = sfnt_from_tables(0x0001_0000, odd);
        let packed = write_woff2(&odd, &plain()).unwrap();
        assert!(packed.windows(5).any(|w| w == [63, b'Z', b'Z', b'Z', b'Z']));
        assert_eq!(tables_of(&unwrap_woff2(&packed, 0).unwrap()), tables_of(&odd));
        assert_eq!(unwrap_woff2(&write_woff2(&odd, &quick()).unwrap(), 0).unwrap().len() % 4, 0);
    }

    #[test]
    fn woff2_glyph_transform_round_trips_and_shrinks() {
        let canonical = |sfnt: &[u8]| {
            let t = tables_of(sfnt);
            transform_glyf(&t[b"glyf"], &t[b"loca"], &t[b"head"], &t[b"maxp"])
        };
        // Fonts with composites, hints, overlaps, long steps, every triplet class: the fixtures and a plain TTF.
        let fixtures = [TRANSFORM_TTF.to_vec(), HMTX_TTF.to_vec(), write_ttf(&sample()).unwrap()];
        for (k, ttf) in fixtures.iter().enumerate() {
            let made = write_woff2(ttf, &quick()).unwrap();
            let file = parse_woff2(&made).unwrap();
            assert!(file.tables.iter().any(|t| &t.tag == b"glyf" && t.transformed), "font {k}");
            let back = unwrap_woff2(&made, 0).unwrap();
            let (want, got) = (read_font(ttf, 0).unwrap(), read_font(&back, 0).unwrap());
            assert_same_glyphs(&want, &got, 0.0, true, &format!("font {k}"));
            assert_eq!(canonical(&back), canonical(ttf), "font {k}: the glyph data holds the same");
            assert!(canonical(ttf).is_some());
        }
        // The glyph data of the fixture, broken down: three composites with instructions, a box that
        // differs from its points, and glyphs of every size class.
        let t = tables_of(TRANSFORM_TTF);
        let streams = transform_glyf(&t[b"glyf"], &t[b"loca"], &t[b"head"], &t[b"maxp"]).unwrap();
        assert_eq!(rd16(&streams, 4), Some(13)); // glyphs
        // A flag bit the format keeps: overlapping contours.
        let mut overlapping = t.clone();
        let first_simple = overlapping[b"loca"].chunks(2).map(|c| usize::from(u16::from_be_bytes([c[0], c[1]])) * 2).collect::<Vec<_>>();
        let at = (0..13).find(|&g| first_simple[g + 1] > first_simple[g] && (rd16(&overlapping[b"glyf"], first_simple[g]).unwrap() as i16) > 0).unwrap();
        let record = first_simple[at];
        let ends = usize::from(rd16(&overlapping[b"glyf"], record).unwrap());
        let flags_at = record + 10 + 2 * ends + 2 + usize::from(rd16(&overlapping[b"glyf"], record + 10 + 2 * ends).unwrap());
        overlapping.get_mut(b"glyf").unwrap()[flags_at] |= 0x40;
        let flagged_font = sfnt_from_tables(0x0001_0000, overlapping.into_iter().collect());
        let made = write_woff2(&flagged_font, &quick()).unwrap();
        let back = unwrap_woff2(&made, 0).unwrap();
        let tb = tables_of(&back);
        let flags_at = usize::from(rd16(&tb[b"loca"], 2 * at).unwrap()) * 2;
        let first_flag = flags_at + 10 + 2 * ends + 2 + usize::from(rd16(&tb[b"glyf"], flags_at + 10 + 2 * ends).unwrap());
        assert_ne!(tb[b"glyf"][first_flag] & 0x40, 0, "the overlap flag survives");
        assert_eq!(canonical(&back), canonical(&flagged_font));
    }

    #[test]
    fn woff2_transform_falls_back_when_glyphs_do_not_parse() {
        let ttf = write_ttf(&sample()).unwrap();
        let tables = tables_of(&ttf);
        // A loca pointing past the glyph data, a glyph cut short, a glyph with a bad contour count.
        let mut breakages: Vec<BTreeMap<[u8; 4], Vec<u8>>> = Vec::new();
        let mut bad_loca = tables.clone();
        let len = bad_loca[b"loca"].len();
        bad_loca.get_mut(b"loca").unwrap()[len - 2..].copy_from_slice(&[0xFF, 0xFF]);
        breakages.push(bad_loca);
        let mut cut = tables.clone();
        let glyf_len = cut[b"glyf"].len();
        cut.get_mut(b"glyf").unwrap().truncate(glyf_len - 20);
        breakages.push(cut);
        let mut count = tables.clone();
        count.get_mut(b"glyf").unwrap()[0..2].copy_from_slice(&(-2i16).to_be_bytes());
        breakages.push(count);
        let mut format = tables.clone();
        format.get_mut(b"head").unwrap()[50..52].copy_from_slice(&7u16.to_be_bytes());
        breakages.push(format);
        for (k, broken) in breakages.into_iter().enumerate() {
            let font = sfnt_from_tables(0x0001_0000, broken.into_iter().collect());
            let made = write_woff2(&font, &quick()).unwrap_or_else(|e| panic!("breakage {k}: {e}"));
            assert!(parse_woff2(&made).unwrap().tables.iter().all(|t| !t.transformed), "breakage {k}: stored as it is");
            assert_eq!(tables_of(&unwrap_woff2(&made, 0).unwrap()), tables_of(&font), "breakage {k}");
        }
        // Whatever the glyph data, a transform that is made can be undone.
        let mut seed = 0x1357_9BDFu32;
        let glyf = tables[b"glyf"].clone();
        let mut made = 0;
        for _ in 0..3000 {
            let mut copy = glyf.clone();
            for _ in 0..(1 + seed % 5) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let at = seed as usize % copy.len();
                copy[at] = (seed >> 24) as u8;
            }
            if let Some(t) = transform_glyf(&copy, &tables[b"loca"], &tables[b"head"], &tables[b"maxp"]) {
                made += 1;
                let rebuilt = rebuild_glyf(&t);
                assert!(rebuilt.is_some(), "a transform that cannot be undone");
                // And undoing it, then transforming again, changes nothing.
                let rebuilt = rebuilt.unwrap();
                let again = transform_glyf(&rebuilt.glyf, &rebuilt.loca, &tables[b"head"], &tables[b"maxp"]);
                assert_eq!(again.as_ref(), Some(&t));
            }
        }
        assert!(made > 100, "{made} of 3000 scrambled glyph tables transformed");
    }

    #[test]
    fn base128_and_255_codecs() {
        for v in [0u32, 1, 127, 128, 300, 16383, 16384, 2_097_151, 2_097_152, 0x0FFF_FFFF, 0x1000_0000, u32::MAX] {
            let mut bytes = Vec::new();
            push_base128(&mut bytes, v);
            let mut c = Cur::new(&bytes);
            assert_eq!((c.base128(), c.at), (Some(v), bytes.len()), "{v}");
        }
        assert_eq!(Cur::new(&[0x80, 0x01]).base128(), None); // leading zeros are refused
        assert_eq!(Cur::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]).base128(), None); // more than five bytes
        assert_eq!(Cur::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x7F]).base128(), None); // overflow
        assert_eq!(Cur::new(&[0x81]).base128(), None); // cut short
        for v in [0usize, 5, 252, 253, 300, 505, 506, 700, 761, 762, 5000, 65535] {
            let mut bytes = Vec::new();
            push_255(&mut bytes, v);
            assert_eq!(Cur::new(&bytes).u255(), Some(v as u16), "{v}");
        }
        assert_eq!(Cur::new(&[253, 0x12, 0x34]).u255(), Some(0x1234));
        assert_eq!(Cur::new(&[255, 7]).u255(), Some(260));
        assert_eq!(Cur::new(&[254, 7]).u255(), Some(513));
        assert_eq!(Cur::new(&[253, 1]).u255(), None);
    }

    #[test]
    fn triplets_decode_every_size_class() {
        let one = |flag: u8, bytes: &[u8]| decode_triplet(flag, &mut Cur::new(bytes));
        assert_eq!(one(0, &[16]), Some((0, -16)));
        assert_eq!(one(1, &[16]), Some((0, 16)));
        assert_eq!(one(8, &[5]), Some((0, -(1024 + 5))));
        assert_eq!(one(10, &[7]), Some((-7, 0)));
        assert_eq!(one(19, &[255]), Some((1024 + 255, 0)));
        assert_eq!(one(20, &[0x00]), Some((-1, -1)));
        assert_eq!(one(23, &[0x34]), Some((4, 5))); // flag 23 is odd and 23 >> 1 is odd: both positive
        assert_eq!(one(84, &[0, 0]), Some((-1, -1)));
        assert_eq!(one(119, &[255, 255]), Some((768, 768)));
        assert_eq!(one(120, &[0x12, 0x34, 0x56]), Some((-0x123, -0x456)));
        assert_eq!(one(127, &[0x01, 0x02, 0x03, 0x04]), Some((0x102, 0x304)));
        assert_eq!(one(124, &[0x01, 0x02, 0x03, 0x04]), Some((-0x102, -0x304)));
        assert_eq!(one(5, &[]), None); // runs out of data
        assert_eq!(one(127, &[1, 2, 3]), None);
    }

    #[test]
    fn woff2_transforms_made_by_fonttools_are_undone() {
        for (what, woff2, ttf, hmtx) in [("glyf", TRANSFORM_WOFF2, TRANSFORM_TTF, false), ("hmtx", HMTX_WOFF2, HMTX_TTF, true), ("hmtx+lsb", HMTX_LSB_WOFF2, HMTX_LSB_TTF, true)] {
            let file = parse_woff2(woff2).unwrap();
            let transformed = |tag: &[u8; 4]| file.tables.iter().any(|t| &t.tag == tag && t.transformed);
            assert!(transformed(b"glyf") && transformed(b"loca"), "{what}: the fixture must carry the glyf transform");
            assert_eq!(transformed(b"hmtx"), hmtx, "{what}");
            let unpacked = unwrap_woff2(woff2, 0).unwrap();
            let (got, want) = (read_font(&unpacked, 0).unwrap(), read_font(ttf, 0).unwrap());
            assert_eq!(got.glyphs.len(), 13);
            assert_same_glyphs(&want, &got, 0.0, true, what);
            assert_eq!((&got.info, &got.kerning), (&want.info, &want.kerning));
            // Every table but the outlines (and head, which has a timestamp) is byte for byte what fontTools gives.
            let (mine, theirs) = (tables_of(&unpacked), tables_of(ttf));
            for tag in [b"hmtx", b"hhea", b"maxp", b"cmap", b"name", b"post", b"OS/2"] {
                assert_eq!(mine[tag], theirs[tag], "{what}: {}", String::from_utf8_lossy(tag));
            }
            assert_eq!(mine[b"loca"].len() / 2, 14, "{what}"); // short offsets, one more than glyphs
            assert_eq!(checksum(&unpacked), 0xB1B0_AFBA, "{what}");
            // Composites keep their components, so they are not flattened into plain outlines.
            let (glyf, loca) = (&mine[b"glyf"], &mine[b"loca"]);
            let composites = (0..13)
                .filter(|&g| {
                    let at = usize::from(rd16(loca, 2 * g).unwrap()) * 2;
                    let end = usize::from(rd16(loca, 2 * g + 2).unwrap()) * 2;
                    end > at && (rd16(glyf, at).unwrap() as i16) < 0
                })
                .count();
            assert_eq!(composites, 4, "{what}: Aacute, scaled, skewed and hintedcomp");
        }
        // Reading it through read_any, with the extension or without.
        assert_eq!(read_any(TRANSFORM_WOFF2, "", 0).unwrap().glyphs.len(), 13);
        let g = read_any(TRANSFORM_WOFF2, "woff2", 0).unwrap();
        assert_eq!(glyph_named(&g, "Aacute").outline.bounding_box().y1, 870.0);
        assert_eq!(glyph_named(&g, "wild").outline.bounding_box().x0, -6152.0);
        assert_eq!(glyph_named(&g, "smile").unicodes, [0x1F600]);
        assert_eq!(glyph_named(&g, "hintedcomp").outline.bounding_box().x1, 1200.0);
    }

    #[test]
    fn woff2_collections_pick_a_font_by_index() {
        let (ttf, otf) = (write_ttf(&sample()).unwrap(), write_otf(&sample()).unwrap());
        let file = woff2_collection(&[&ttf, &otf]);
        let (first, second) = (read_any(&file, "woff2", 0).unwrap(), read_any(&file, "woff2", 1).unwrap());
        assert_same_glyphs(&first, &read_font(&ttf, 0).unwrap(), 0.0, true, "first");
        assert_same_glyphs(&second, &read_font(&otf, 0).unwrap(), 0.0, true, "second");
        assert_eq!(tables_of(&unwrap_woff2(&file, 1).unwrap()), tables_of(&otf));
        assert!(read_any(&file, "woff2", 2).is_err());
    }

    // ── EOT ─────────────────────────────────────────────────────────────────────────────────

    #[test]
    fn eot_headers_variants_and_refusals() {
        let ttf = write_ttf(&sample()).unwrap();
        let eot = write_eot(&ttf, &["https://a.example".into(), "https://b.example".into()]).unwrap();
        assert_eq!((le32(&eot, 0).unwrap() as usize, le32(&eot, 4).unwrap() as usize), (eot.len(), ttf.len()));
        assert_eq!((le32(&eot, 8), le32(&eot, 12), le16(&eot, 34)), (Some(0x0002_0001), Some(0), Some(0x504C)));
        assert_eq!(&eot[eot.len() - ttf.len()..], &ttf[..]);
        // Names and the allowed sites are UTF-16 text in the header.
        let text: Vec<u16> = eot[..eot.len() - ttf.len()].chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
        let utf16 = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let has = |s: &str| text.windows(utf16(s).len()).any(|w| w == utf16(s).as_slice());
        assert!(has("Mi Fuente Ñ") && has("Mi Fuente Ñ Regular") && has("Version 1.002"));
        let sites: Vec<u16> = [utf16("https://a.example"), vec![0], utf16("https://b.example")].concat();
        assert!(text.windows(sites.len()).any(|w| w == sites.as_slice()));
        assert_eq!(unwrap_eot(&eot).unwrap(), ttf);

        // Obfuscated data (every byte XOR 0x50) and the older header version read the same.
        let mut xored = eot.clone();
        xored[12..16].copy_from_slice(&0x1000_0000u32.to_le_bytes());
        let start = xored.len() - ttf.len();
        xored[start..].iter_mut().for_each(|b| *b ^= 0x50);
        assert_eq!(unwrap_eot(&xored).unwrap(), ttf);
        let mut old = eot.clone();
        old[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        assert_eq!(unwrap_eot(&old).unwrap(), ttf);
        // Trailing bytes after the stated size are ignored.
        let padded = [eot.clone(), vec![0; 7]].concat();
        assert_eq!(unwrap_eot(&padded).unwrap(), ttf);

        // MicroType Express is explained, not misread.
        let mut mtx = eot.clone();
        mtx[12..16].copy_from_slice(&0x4u32.to_le_bytes());
        let message = unwrap_eot(&mtx).unwrap_err();
        assert!(message.contains("MicroType Express") && message.contains("TTF"), "{message}");
        assert_eq!(read_any(&mtx, "eot", 0).unwrap_err(), message);

        for bad in [&eot[..20], &eot[..eot.len() - 1], &[0u8; 100][..]] {
            assert!(unwrap_eot(bad).is_err());
        }
        let mut sized = eot.clone();
        sized[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(unwrap_eot(&sized).is_err());
        let mut other = eot;
        let at = other.len() - ttf.len();
        other[at] = b'Z';
        assert!(unwrap_eot(&other).is_err());
        assert!(write_eot(b"not a font", &[]).is_err());
    }

    #[test]
    fn truetype_names_can_be_left_out() {
        let with = write_ttf(&sample()).unwrap();
        assert_eq!(write_ttf_with(&sample(), &TtfOptions::default()).unwrap(), with);
        let without = write_ttf_with(&sample(), &TtfOptions { glyph_names: false }).unwrap();
        assert_eq!(rd32(table(&with, b"post"), 0), Some(0x0002_0000));
        assert_eq!(rd32(table(&without, b"post"), 0), Some(0x0003_0000));
        assert!(without.len() < with.len());
        let f = read_font(&without, 0).unwrap();
        assert_eq!(f.glyphs.len(), 9);
        assert_eq!(f.glyphs[1].unicodes, [0x41]); // the characters are still there
    }

    // ── SVG fonts ───────────────────────────────────────────────────────────────────────────

    const SVG_FONT: &str = r#"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" >
<svg xmlns="http://www.w3.org/2000/svg">
<metadata>Created by hand</metadata>
<defs>
<font id="Tiny" horiz-adv-x="600" >
  <font-face font-family="'Tiny Sans', sans-serif" font-weight="700" font-style="italic" units-per-em="1000" ascent="800" descent="200"
     x-height="480" cap-height="700" slope="-10" underline-position="-100" underline-thickness="50"/>
  <missing-glyph horiz-adv-x="500" d="M50 0V700H450V0H50ZM100 50H400V650H100V50Z" />
  <glyph glyph-name="space" unicode=" " horiz-adv-x="250" />
  <glyph glyph-name="A" unicode="A" d="M0 0L300 700L600 0H500L300 500L100 0H0Z" />
  <glyph glyph-name="B" unicode="B" horiz-adv-x="700" d="m 0,0 h 100 v 700 h -100 z M200 0 l 100 0 0 100 -100 0 z" />
  <glyph glyph-name="round" unicode="o" d="M100 350A250 250 0 1 1 600 350A250 250 0 1 1 100 350Z" />
  <glyph glyph-name="A.alt" unicode="A" d="M0 0L600 0L300 800Z" />
  <glyph glyph-name="f" unicode="f" horiz-adv-x="300" d="M0 0H100V500H0Z" />
  <glyph glyph-name="i" unicode="i" horiz-adv-x="200" d="M0 0H100V300H0Z" />
  <glyph glyph-name="fi" unicode="fi" horiz-adv-x="480" d="M0 0H100V500H0ZM200 0H300V300H200Z" />
  <glyph glyph-name="fi" unicode="&#xFB01;" horiz-adv-x="480" d="M0 0H100V500H0ZM200 0H300V300H200Z" />
  <glyph glyph-name="initial" unicode="B" arabic-form="initial" d="M0 0L10 0L10 10Z" />
  <glyph glyph-name="vert" unicode="V" orientation="v" d="M0 0L10 0L10 10Z" />
  <glyph unicode="&#x1F600;" d="M0 0L100 0L50 100Z" />
  <glyph glyph-name="curve" unicode="c" d="M0 0Q50 100 100 0T200 0C250 100 300 100 350 0S450 -100 500 0Z" />
  <hkern u1="A" u2="B,o" k="50"/>
  <hkern g1="f" g2="i" k="20"/>
  <hkern u1="U+0041-0042" u2="U+006F" k="10"/>
  <hkern u1="U+00??" g2="no-such-glyph" k="99"/>
  <hkern u1="A" u2="B" k="0"/>
</font>
</defs>
</svg>"#;

    #[test]
    fn svg_fonts_in_the_wild_style_are_read() {
        let f = read_any(SVG_FONT.as_bytes(), "svg", 0).unwrap();
        assert_eq!((f.info.family.as_str(), f.info.style.as_str()), ("Tiny Sans", "Bold Italic"));
        assert_eq!((f.info.upm, f.info.ascender, f.info.descender, f.info.weight), (1000, 800, -200, 700));
        assert_eq!((f.info.x_height, f.info.cap_height, f.info.italic_angle), (480, 700, -10.0));
        assert_eq!((f.info.underline_position, f.info.underline_thickness), (-100, 50));
        assert_eq!(names(&f), [".notdef", "space", "A", "B", "round", "A.alt", "f", "i", "fi", "initial", "u1F600", "curve"]);
        let notdef = glyph_named(&f, ".notdef");
        assert_eq!((notdef.advance, notdef.outline.bounding_box().y1, notdef.unicodes.len()), (500, 700.0, 0));
        assert_eq!(glyph_named(&f, "space").unicodes, [0x20]);
        assert_eq!(glyph_named(&f, "space").outline.segments().count(), 0);
        let a = glyph_named(&f, "A");
        assert_eq!((a.unicodes.as_slice(), a.advance), ([0x41].as_slice(), 600)); // the font's default advance
        assert_eq!(a.outline.bounding_box(), Rect::new(0.0, 0.0, 600.0, 700.0));
        assert_eq!(glyph_named(&f, "B").advance, 700);
        assert_eq!(glyph_named(&f, "B").outline.elements().iter().filter(|e| matches!(e, PathEl::ClosePath)).count(), 2);
        let round = glyph_named(&f, "round").outline.bounding_box(); // two arcs make a circle
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        assert!(near(round.x0, 100.0) && near(round.x1, 600.0) && near(round.y0, 100.0) && near(round.y1, 600.0), "{round:?}");
        assert!(glyph_named(&f, "curve").outline.elements().iter().any(|e| matches!(e, PathEl::CurveTo(..))));
        // A second glyph for "A", a positional form and a vertical one claim no character or are left out.
        assert!(glyph_named(&f, "A.alt").unicodes.is_empty() && glyph_named(&f, "initial").unicodes.is_empty());
        assert!(f.glyphs.iter().all(|g| g.name != "vert"));
        // "fi" twice with the same shape is one glyph with a code point and a ligature.
        assert_eq!(glyph_named(&f, "fi").unicodes, [0xFB01]);
        assert_eq!(f.ligatures, [(vec!["f".to_string(), "i".to_string()], "fi".to_string())]);
        assert_eq!(glyph_named(&f, "u1F600").unicodes, [0x1F600]);
        let pairs: Vec<(&str, &str, i16)> = f.kerning.iter().map(|k| (k.0.as_str(), k.1.as_str(), k.2)).collect();
        assert_eq!(pairs, [("A", "B", -50), ("A", "round", -50), ("f", "i", -20), ("B", "round", -10)]);
        // Several fonts in one file are told apart by the index.
        let second_font = "<font id=\"Second\" horiz-adv-x=\"400\"><font-face font-family=\"Second\" units-per-em=\"2048\"/><glyph unicode=\"x\" d=\"M0 0H10V10Z\"/></font></defs>";
        let two = SVG_FONT.replace("</defs>", second_font);
        let second = read_any(two.as_bytes(), "svg", 1).unwrap();
        assert_eq!((second.info.family.as_str(), second.info.upm, names(&second)), ("Second", 2048, vec![".notdef", "x"]));
        assert_eq!(second.glyphs[0].advance, 1024);
        assert!(read_any(two.as_bytes(), "svg", 2).unwrap_err().contains("ninguna fuente"));
        assert!(read_any(b"<svg><rect/></svg>", "svg", 0).is_err());
        assert!(read_any(b"<svg><font", "svg", 0).is_err());
    }

    #[test]
    fn svg_fonts_round_trip() {
        let mut src = sample();
        src.glyphs[3].unicodes = vec![0x20, 0xA0]; // space, twice
        src.glyphs.push(glyph("a&b<c>", Some(0x26), 400, polygon(&[(0., 0.), (100., 0.), (0., 100.)]))); // text XML must escape
        let svg = write_svg_font(&src, true);
        assert!(roxmltree::Document::parse_with_options(&svg, xml_options()).is_ok());
        let got = read_any(svg.as_bytes(), "svg", 0).unwrap();
        assert_eq!(got.glyphs.len(), 10);
        for g in &src.glyphs {
            let back = glyph_named(&got, &g.name);
            assert_eq!((back.advance, &back.unicodes), (g.advance, &g.unicodes), "{}", g.name);
            assert!(boxes_match(&g.outline, &back.outline, 0.001), "{}", g.name);
        }
        assert_eq!(got.glyphs[0].name, ".notdef");
        assert_eq!(got.info.family, "Mi Fuente Ñ");
        assert_eq!((got.info.upm, got.info.ascender, got.info.descender, got.info.x_height), (1000, 800, -200, 480));
        assert_eq!(got.kerning, [("A".to_string(), "V".to_string(), -80), ("V".to_string(), "A".to_string(), -60)]);
        assert_eq!(got.ligatures, [(vec!["f".to_string(), "i".to_string()], "fi".to_string())]);
        assert_eq!(glyph_named(&got, "space").unicodes, [0x20, 0xA0]);
        // Kerning can be left out.
        assert!(!write_svg_font(&src, false).contains("hkern"));
        assert!(read_any(write_svg_font(&src, false).as_bytes(), "svg", 0).unwrap().kerning.is_empty());
        // And an SVG font becomes a real font.
        assert_eq!(read_font(&write_ttf(&got).unwrap(), 0).unwrap().glyphs.len(), got.glyphs.len());
    }

    // ── Type 1 ──────────────────────────────────────────────────────────────────────────────

    /// A Type 1 charstring from words: numbers and operator names.
    fn charstring_of(words: &str) -> Vec<u8> {
        const OPS: &[(&str, &[u8])] = &[
            ("hstem", &[1]), ("vstem", &[3]), ("vmoveto", &[4]), ("rlineto", &[5]), ("hlineto", &[6]), ("vlineto", &[7]),
            ("rrcurveto", &[8]), ("closepath", &[9]), ("callsubr", &[10]), ("return", &[11]), ("hsbw", &[13]), ("endchar", &[14]),
            ("rmoveto", &[21]), ("hmoveto", &[22]), ("vhcurveto", &[30]), ("hvcurveto", &[31]), ("dotsection", &[12, 0]),
            ("seac", &[12, 6]), ("sbw", &[12, 7]), ("div", &[12, 12]), ("callothersubr", &[12, 16]), ("pop", &[12, 17]),
            ("setcurrentpoint", &[12, 33]),
        ];
        let mut out = Vec::new();
        for w in words.split_whitespace() {
            match w.parse::<i32>() {
                Ok(v) => t1_number(&mut out, v),
                Err(_) => out.extend_from_slice(OPS.iter().find(|o| o.0 == w).unwrap_or_else(|| panic!("operator {w}")).1),
            }
        }
        out
    }

    fn type1_head(encoding: &str) -> String {
        format!(
            "%!PS-AdobeFont-1.0: Prueba 1.0\n/FontInfo 8 dict dup begin\n/version (001.002) readonly def\n/FamilyName (Prueba) readonly def\n\
             /FullName (Prueba Bold Italic) readonly def\n/Weight (Bold) readonly def\n/ItalicAngle -12 def\n/UnderlinePosition -100 def\n\
             /UnderlineThickness 50 def\nend readonly def\n/FontName /Prueba-BoldItalic def\n/FontMatrix [0.001 0 0 0.001 0 0] readonly def\n\
             {encoding}\ncurrentdict end\ncurrentfile eexec\n"
        )
    }

    /// The clear head and the private dictionary of a font whose glyph programs are written as words.
    fn type1_from(programs: &[(&str, &str)], encoding: &str) -> (String, Vec<u8>) {
        let coded: Vec<(String, Vec<u8>)> = programs.iter().map(|(n, w)| (n.to_string(), charstring_of(w))).collect();
        let refs: Vec<(&str, &[u8])> = coded.iter().map(|(n, c)| (n.as_str(), c.as_slice())).collect();
        (type1_head(encoding), t1_private_dict(&refs))
    }

    /// The same font as a PFB: text segment, binary segment, trailer segment, end.
    fn pfb_of(head: &str, private: &[u8]) -> Vec<u8> {
        let sealed = t1_encrypt(private, T1_EEXEC_KEY, &[0; 4]);
        let trailer = format!("{}cleartomark\n", format!("{}\n", "0".repeat(64)).repeat(8));
        let mut out = Vec::new();
        for (kind, data) in [(1u8, head.as_bytes()), (2, &sealed[..]), (1, trailer.as_bytes())] {
            out.extend([0x80, kind]);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        }
        out.extend([0x80, 3]);
        out
    }

    #[test]
    fn type1_ciphers_are_inverse() {
        let data: Vec<u8> = (0..=255).collect();
        for key in [T1_EEXEC_KEY, T1_CHARSTRING_KEY] {
            assert_eq!(t1_decrypt(&t1_encrypt(&data, key, &[1, 2, 3, 4]), key, 4), data);
        }
        let sealed = t1_encrypt(b"dup /Private", T1_EEXEC_KEY, &[0; 4]);
        assert_eq!(t1_decrypt(&sealed, T1_EEXEC_KEY, 4), b"dup /Private");
        assert_ne!(sealed[4..], b"dup /Private"[..]);
    }

    #[test]
    fn type1_programs_flex_hints_division_and_accents() {
        let programs = [
            (".notdef", "0 250 hsbw endchar"),
            // A box; a hint replacement call (subroutine 3 does nothing) and a division.
            ("A", "0 600 hsbw 3 1 3 callothersubr pop callsubr 100 0 rmoveto 600 2 div hlineto 300 vlineto -300 hlineto closepath endchar"),
            // A short bar with its own left side bearing of 50.
            ("acute", "50 200 hsbw 0 400 rmoveto 100 hlineto 50 vlineto -100 hlineto closepath endchar"),
            // A on a different side bearing, with the accent moved to x = 10 + 400 − 50 = 360, y = 100.
            ("Aacute", "10 600 hsbw 50 400 100 65 194 seac"),
            // A flex: seven moves recorded by subroutine 2 between 1 and 0, ending at (400, 100).
            (
                "flexy",
                "0 500 hsbw 100 100 rmoveto 1 callsubr 150 0 rmoveto 2 callsubr -100 0 rmoveto 2 callsubr 50 40 rmoveto 2 callsubr \
                 50 0 rmoveto 2 callsubr 50 0 rmoveto 2 callsubr 50 -40 rmoveto 2 callsubr 50 0 rmoveto 2 callsubr 50 400 100 0 callsubr \
                 0 -100 rlineto -300 0 rlineto closepath endchar",
            ),
            // Curves of the three kinds, and sbw.
            ("curvy", "10 20 700 0 sbw 0 0 rmoveto 100 50 50 100 100 0 rrcurveto 100 50 50 100 vhcurveto 50 50 100 100 hvcurveto closepath endchar"),
        ];
        let (head, private) = type1_from(&programs, "/Encoding StandardEncoding def");
        for (what, file) in [("pfa", t1_pfa(&head, &private)), ("pfb", pfb_of(&head, &private))] {
            let f = read_any(&file, "", 0).unwrap();
            assert_eq!(names(&f), [".notdef", "A", "acute", "Aacute", "flexy", "curvy"], "{what}");
            assert_eq!((f.info.family.as_str(), f.info.style.as_str(), f.info.version.as_str()), ("Prueba", "Bold Italic", "001.002"), "{what}");
            assert_eq!((f.info.weight, f.info.italic_angle, f.info.upm), (700, -12.0, 1000), "{what}");
            // The tables want the top of the underline: the middle (−100) plus half the thickness.
            assert_eq!((f.info.underline_position, f.info.underline_thickness), (-75, 50), "{what}");
            let a = glyph_named(&f, "A");
            assert_eq!(a.advance, 600);
            assert_eq!(a.outline.bounding_box(), Rect::new(100.0, 0.0, 400.0, 300.0), "{what}");
            assert_eq!(a.unicodes, [0x41]);
            assert_eq!(glyph_named(&f, "acute").outline.bounding_box(), Rect::new(50.0, 400.0, 150.0, 450.0));
            assert_eq!(glyph_named(&f, "acute").unicodes, [0xB4]);
            let aacute = glyph_named(&f, "Aacute");
            assert_eq!((aacute.advance, aacute.unicodes.as_slice()), (600, [0xC1].as_slice()));
            assert_eq!(aacute.outline.bounding_box(), Rect::new(100.0, 0.0, 510.0, 550.0), "{what}");
            let flex = glyph_named(&f, "flexy");
            let curves = flex.outline.elements().iter().filter(|e| matches!(e, PathEl::CurveTo(..))).count();
            assert_eq!(curves, 2, "{what}: a flex is two curves");
            assert_eq!(flex.outline.bounding_box(), Rect::new(100.0, 0.0, 400.0, 140.0), "{what}");
            let curvy = glyph_named(&f, "curvy");
            assert_eq!(curvy.advance, 700);
            assert_eq!(curvy.outline.elements().iter().filter(|e| matches!(e, PathEl::CurveTo(..))).count(), 3);
            assert_eq!(curvy.outline.elements()[0], PathEl::MoveTo(Point::new(10.0, 20.0))); // sbw puts the start there
            assert_eq!(f.glyphs[0].name, ".notdef");
            // And a Type 1 font can be made a TrueType one.
            assert_eq!(read_font(&write_ttf(&f).unwrap(), 0).unwrap().glyphs.len(), 6);
        }
    }

    #[test]
    fn type1_encodings_and_names_give_code_points() {
        let shape = "0 500 hsbw 10 0 rmoveto 100 hlineto 100 vlineto closepath endchar";
        let programs = [(".notdef", "0 250 hsbw endchar"), ("customname", shape), ("uni20AC", shape), ("u1F600", shape), ("A.sc", shape),
            ("f_i", "0 500 hsbw endchar"), ("Delta", "0 500 hsbw endchar")];
        let custom = "/Encoding 256 array\n0 1 255 {1 index exch /.notdef put} for\ndup 65 /customname put\ndup 8#101 /A.sc put\nreadonly def";
        let (head, private) = type1_from(&programs, custom);
        let f = read_any(&t1_pfa(&head, &private), "pfa", 0).unwrap();
        let cp = |n: &str| glyph_named(&f, n).unicodes.clone();
        assert_eq!(cp("customname"), [0xF041]); // not in the Adobe list: its code in the private use area
        assert_eq!(cp("uni20AC"), [0x20AC]);
        assert_eq!(cp("u1F600"), [0x1F600]);
        assert!(cp("A.sc").is_empty()); // 8#101 is 65 as well, but that code point is already taken
        assert!(cp("f_i").is_empty());
        assert_eq!(cp("Delta"), [0x2206]);
        assert_eq!(unicode_for_name("eacute"), Some(0xE9));
        assert_eq!(unicode_for_name("uni00e9"), Some(0xE9));
        assert_eq!(unicode_for_name("u0041"), Some(0x41));
        assert_eq!(unicode_for_name("uD800"), None);
        assert_eq!(unicode_for_name("umacron"), Some(0x16B));
        assert_eq!(unicode_for_name("nonsense"), None);
        assert_eq!(unicode_for_name("a1"), None);
        assert_eq!(standard_encoding_name(65), Some("A"));
        assert_eq!(standard_encoding_name(194), Some("acute"));
        assert_eq!(standard_encoding_name(39), Some("quoteright"));
        assert_eq!(standard_encoding_name(96), Some("quoteleft"));
        assert_eq!(standard_encoding_name(251), Some("germandbls"));
        assert_eq!(standard_encoding_name(128), None);
        assert_eq!(standard_encoding_name(10), None);
    }

    #[test]
    fn type1_files_from_other_encoders_read_the_same() {
        // fontTools wrote these (a binary PFB; PFAs with hex or binary eexec and CR line ends) from the font below.
        let want = read_font(TRANSFORM_TTF, 0).unwrap();
        for (what, bytes, ext) in [("pfb", TYPE1_PFB, "pfb"), ("hex pfa", TYPE1_HEX_PFA, "pfa"), ("binary pfa", TYPE1_BIN_PFA, "")] {
            let got = read_any(bytes, ext, 0).unwrap();
            assert_eq!(names(&got), names(&want), "{what}");
            assert_eq!((got.info.family.as_str(), got.info.style.as_str()), ("Fixture", "Regular"), "{what}");
            for (g, w) in got.glyphs.iter().zip(&want.glyphs) {
                assert_eq!(g.advance, w.advance, "{what}: {}", g.name);
                assert!(boxes_match(&g.outline, &w.outline, 1.0), "{what}: {}", g.name);
            }
            // Code points survive for the names the Adobe list knows (and not for "smile" and the like).
            assert_eq!(glyph_named(&got, "A").unicodes, [0x41]);
            assert_eq!(glyph_named(&got, "Aacute").unicodes, [0xC1]);
            assert!(glyph_named(&got, "smile").unicodes.is_empty());
        }
    }

    fn head_str(head: &[u8]) -> &str {
        std::str::from_utf8(head).unwrap()
    }

    #[test]
    fn type1_writing_reads_back() {
        let src = sample();
        let pfa = write_type1(&src).unwrap();
        assert!(pfa.starts_with(b"%!PS-AdobeFont-1.0: MiFuenteN-Regular 1.002\n"));
        assert!(pfa.ends_with(b"cleartomark\n"));
        assert!(pfa.is_ascii());
        let (want, got) = (read_font(&write_ttf(&src).unwrap(), 0).unwrap(), read_any(&pfa, "pfa", 0).unwrap());
        assert_same_glyphs(&want, &got, 1.0, false, "type 1");
        for g in &got.glyphs {
            if g.name != "smile" {
                assert_eq!(g.unicodes, glyph_named(&want, &g.name).unicodes, "{}", g.name);
            } else {
                assert!(g.unicodes.is_empty()); // the Adobe list has no name for it
            }
        }
        // Names are written in ASCII, as PostScript wants.
        assert_eq!((got.info.family.as_str(), got.info.style.as_str(), got.info.upm), ("Mi Fuente N", "Regular", 1000));
        assert_eq!((got.info.underline_position, got.info.underline_thickness), (-120, 60));
        assert!(got.kerning.is_empty() && got.ligatures.is_empty());
        // Another em size writes a FontMatrix that reads back.
        let big = FontData { info: FontInfo { upm: 2048, ..src.info.clone() }, ..sample() };
        let back = read_any(&write_type1(&big).unwrap(), "pfa", 0).unwrap();
        assert_eq!(back.info.upm, 2048);
        assert_same_glyphs(&read_font(&write_ttf(&big).unwrap(), 0).unwrap(), &back, 1.0, false, "2048 em");
        // The binary PFB form of the same font.
        let (head, _) = pfa.split_at(find_bytes(&pfa, b"currentfile eexec\n").unwrap() + 18);
        let (_, secret) = t1_split(&pfa).unwrap();
        let pfb = pfb_of(head_str(head), &t1_decrypt(&secret, T1_EEXEC_KEY, 4));
        assert_same_glyphs(&got, &read_any(&pfb, "", 0).unwrap(), 0.0, true, "pfb");
        assert!(write_type1(&FontData { info: FontInfo { upm: 5, ..Default::default() }, ..Default::default() }).is_err());
    }

    #[test]
    fn type1_damage_is_refused_or_contained() {
        let pfa = write_type1(&sample()).unwrap();
        assert!(read_type1(b"%!PS-AdobeFont-1.0: x\n").is_err()); // no glyphs
        assert!(read_type1(&pfa[..200]).is_err()); // cut inside the header
        assert!(read_type1(&[0x80, 1, 0xFF, 0xFF, 0xFF, 0xFF]).is_err()); // a segment longer than the file
        assert!(read_type1(b"").is_err());
        // A subroutine that calls itself is cut: the glyph stays empty instead of hanging.
        let program = charstring_of("0 500 hsbw 4 callsubr endchar");
        let mut private = t1_private_dict(&[(".notdef", &program[..]), ("A", &program[..])]);
        let sealed = t1_encrypt(&charstring_of("4 callsubr return"), T1_CHARSTRING_KEY, &[0; 4]);
        let mut entry = format!("dup 4 {} RD ", sealed.len()).into_bytes();
        entry.extend_from_slice(&sealed);
        entry.extend_from_slice(b" NP\n");
        let at = find_bytes(&private, b"ND\n2 index").unwrap();
        private.splice(at..at, entry);
        let f = read_type1(&t1_pfa(&type1_head("/Encoding StandardEncoding def"), &private)).unwrap();
        assert_eq!(names(&f), [".notdef", "A"]);
        assert!(glyph_named(&f, "A").outline.segments().next().is_none());
    }

    // ── UFO ─────────────────────────────────────────────────────────────────────────────────

    fn dict(items: Vec<(&str, Plist)>) -> Plist {
        ufo_dict(items)
    }

    fn glif(body: &str) -> Vec<u8> {
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{body}").into_bytes()
    }

    /// A UFO 2 laid out by hand: GLIF 1 and 2 glyphs, components, groups, features.
    fn ufo2_files() -> HashMap<String, Vec<u8>> {
        let s = |v: &str| Plist::Str(v.to_string());
        let n = |v: f64| Plist::Real(v);
        let i = |v: i64| Plist::Int(v);
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        let mut put = |name: &str, data: Vec<u8>| {
            files.insert(name.to_string(), data);
        };
        put("metainfo.plist", plist_bytes(&dict(vec![("creator", s("test")), ("formatVersion", i(2))])));
        put(
            "fontinfo.plist",
            plist_bytes(&dict(vec![
                ("familyName", s("Ufo Test")), ("styleName", s("Bold")), ("versionMajor", i(2)), ("versionMinor", i(5)), ("unitsPerEm", n(2000.0)),
                ("ascender", i(1600)), ("descender", i(-400)), ("xHeight", i(1000)), ("capHeight", n(1400.0)), ("italicAngle", n(-8.5)),
                ("openTypeOS2WeightClass", i(700)), ("openTypeOS2WidthClass", n(5.0)), ("openTypeHheaLineGap", i(100)),
                ("postscriptUnderlinePosition", i(-200)), ("postscriptUnderlineThickness", i(80)), ("copyright", s("© Prueba")),
                ("openTypeNameDesigner", s("Diseñadora")),
            ])),
        );
        let contents = [
            (".notdef", "_notdef.glif"), ("A", "A_.glif"), ("acute", "acute.glif"), ("Aacute", "A_acute.glif"), ("B", "B_.glif"),
            ("o", "o.glif"), ("Double", "D_ouble.glif"), ("space", "space.glif"), ("loop1", "loop1.glif"), ("loop2", "loop2.glif"),
            ("missing", "missing.glif"),
        ];
        put("glyphs/contents.plist", plist_bytes(&Plist::Dict(contents.iter().map(|(a, b)| (a.to_string(), s(b))).collect())));
        put("glyphs/_notdef.glif", glif("<glyph name=\".notdef\" format=\"2\"><advance width=\"1000\"/><outline><contour>\
            <point x=\"100\" y=\"0\" type=\"line\"/><point x=\"900\" y=\"0\" type=\"line\"/><point x=\"900\" y=\"1400\" type=\"line\"/><point x=\"100\" y=\"1400\" type=\"line\"/>\
            </contour></outline></glyph>"));
        put("glyphs/A_.glif", glif("<glyph name=\"A\" format=\"1\"><advance width=\"1400\"/><unicode hex=\"0041\"/><outline><contour>\
            <point x=\"0\" y=\"0\" type=\"line\"/><point x=\"600\" y=\"1400\" type=\"line\"/><point x=\"1200\" y=\"0\" type=\"line\"/></contour></outline></glyph>"));
        put("glyphs/acute.glif", glif("<glyph name=\"acute\" format=\"2\"><advance width=\"400\"/><unicode hex=\"00B4\"/><outline><contour>\
            <point x=\"0\" y=\"0\" type=\"line\"/><point x=\"100\" y=\"0\" type=\"line\"/><point x=\"130\" y=\"0\"/><point x=\"160\" y=\"40\"/>\
            <point x=\"160\" y=\"100\" type=\"curve\" smooth=\"yes\"/><point x=\"0\" y=\"100\" type=\"line\"/></contour></outline></glyph>"));
        put("glyphs/A_acute.glif", glif("<glyph name=\"Aacute\" format=\"2\"><advance width=\"1400\"/><unicode hex=\"00C1\"/><outline>\
            <component base=\"A\"/><component base=\"acute\" xScale=\"1\" yScale=\"1\" xOffset=\"250\" yOffset=\"1500\"/></outline></glyph>"));
        put("glyphs/B_.glif", glif("<glyph name=\"B\" format=\"1\"><advance width=\"1300\"/><unicode hex=\"0042\"/><outline>\
            <contour><point x=\"0\" y=\"0\" type=\"move\"/><point x=\"800\" y=\"0\" type=\"line\"/><point x=\"800\" y=\"800\" type=\"line\"/></contour>\
            <contour><point x=\"100\" y=\"100\" type=\"offcurve\"/><point x=\"200\" y=\"100\" type=\"offcurve\"/><point x=\"200\" y=\"200\" type=\"offcurve\"/>\
            <point x=\"100\" y=\"200\" type=\"offcurve\"/></contour><contour><point x=\"5\" y=\"5\" type=\"move\"/></contour></outline></glyph>"));
        put("glyphs/o.glif", glif("<glyph name=\"o\" format=\"2\"><advance width=\"1000\"/><unicode hex=\"006F\"/><unicode hex=\"0041\"/><outline><contour>\
            <point x=\"250\" y=\"0\" type=\"qcurve\"/><point x=\"500\" y=\"0\"/><point x=\"500\" y=\"500\"/><point x=\"250\" y=\"500\" type=\"qcurve\"/>\
            <point x=\"0\" y=\"500\"/><point x=\"0\" y=\"0\"/></contour></outline></glyph>"));
        put("glyphs/D_ouble.glif", glif("<glyph name=\"Double\" format=\"2\"><advance width=\"900\"/><outline>\
            <component base=\"Aacute\" xScale=\"0.5\" yScale=\"0.5\" xOffset=\"10\" yOffset=\"20\"/><component base=\"nothing\"/></outline></glyph>"));
        put("glyphs/space.glif", glif("<glyph name=\"space\" format=\"2\"><advance width=\"500\"/><unicode hex=\"0020\"/></glyph>"));
        put("glyphs/loop1.glif", glif("<glyph name=\"loop1\" format=\"2\"><advance width=\"1\"/><outline><component base=\"loop2\"/></outline></glyph>"));
        put("glyphs/loop2.glif", glif("<glyph name=\"loop2\" format=\"2\"><advance width=\"1\"/><outline><component base=\"loop1\"/></outline></glyph>"));
        put("glyphs/missing.glif", b"this is not xml".to_vec());
        put("lib.plist", plist_bytes(&dict(vec![("public.glyphOrder", Plist::Array(vec![s(".notdef"), s("o"), s("A"), s("ghost")]))])));
        put("groups.plist", plist_bytes(&dict(vec![
            ("public.kern1.A", Plist::Array(vec![s("A"), s("Aacute")])),
            ("public.kern2.O", Plist::Array(vec![s("o"), s("B")])),
        ])));
        put("kerning.plist", plist_bytes(&dict(vec![
            ("public.kern1.A", dict(vec![("public.kern2.O", i(-40)), ("space", i(-5))])),
            ("Aacute", dict(vec![("o", i(-10)), ("public.kern2.O", n(0.0))])),
            ("B", dict(vec![("public.kern2.O", i(-20))])),
            ("nothere", dict(vec![("A", i(-1))])),
        ])));
        put(
            "features.fea",
            b"# comment\nlanguagesystem DFLT dflt;\nfeature kern { pos A B -10; } kern;\nfeature liga {\n    sub A o by B; # a ligature\n    sub o o by Double;\n    sub [A B] o by B;\n} liga;\n"
                .to_vec(),
        );
        files
    }

    #[test]
    fn ufo2_is_read_with_components_groups_and_features() {
        let f = read_ufo(&UfoSource::Files(ufo2_files())).unwrap();
        // Listed glyphs first (.notdef, o, A), then the others in the order of contents.plist.
        assert_eq!(names(&f), [".notdef", "o", "A", "acute", "Aacute", "B", "Double", "space", "loop1", "loop2"]);
        assert_eq!((f.info.family.as_str(), f.info.style.as_str(), f.info.version.as_str()), ("Ufo Test", "Bold", "2.005"));
        assert_eq!((f.info.upm, f.info.ascender, f.info.descender, f.info.line_gap), (2000, 1600, -400, 100));
        assert_eq!((f.info.x_height, f.info.cap_height, f.info.italic_angle, f.info.weight, f.info.width), (1000, 1400, -8.5, 700, 5));
        assert_eq!((f.info.underline_position, f.info.underline_thickness), (-200, 80));
        assert_eq!((f.info.copyright.as_str(), f.info.designer.as_str()), ("© Prueba", "Diseñadora"));
        assert_eq!(glyph_named(&f, "A").outline.bounding_box(), Rect::new(0.0, 0.0, 1200.0, 1400.0));
        assert_eq!(glyph_named(&f, "acute").outline.bounding_box(), Rect::new(0.0, 0.0, 160.0, 100.0));
        assert!(glyph_named(&f, "acute").outline.elements().iter().any(|e| matches!(e, PathEl::CurveTo(..))));
        // Components: A plus the accent moved by (250, 1500), and a scaled copy of that.
        let aacute = glyph_named(&f, "Aacute");
        assert_eq!((aacute.advance, aacute.outline.bounding_box()), (1400, Rect::new(0.0, 0.0, 1200.0, 1600.0)));
        assert_eq!(glyph_named(&f, "Double").outline.bounding_box(), Rect::new(10.0, 20.0, 610.0, 820.0));
        // An open contour is closed, an all-off-curve contour is a loop, a lone move is an anchor.
        let b = glyph_named(&f, "B");
        assert_eq!(b.outline.bounding_box(), Rect::new(0.0, 0.0, 800.0, 800.0));
        assert_eq!(b.outline.elements().iter().filter(|e| matches!(e, PathEl::MoveTo(_))).count(), 2);
        assert_eq!(b.outline.elements().iter().filter(|e| matches!(e, PathEl::QuadTo(..))).count(), 4);
        let o = glyph_named(&f, "o");
        assert_eq!(o.outline.bounding_box(), Rect::new(0.0, 0.0, 500.0, 500.0));
        assert_eq!(o.outline.elements().iter().filter(|e| matches!(e, PathEl::QuadTo(..))).count(), 4);
        // "o" lists U+0041 too and comes first in the glyph order, so it keeps it; A is left without.
        assert_eq!(o.unicodes, [0x6F, 0x41]);
        assert!(glyph_named(&f, "A").unicodes.is_empty());
        assert_eq!(glyph_named(&f, "B").unicodes, [0x42]);
        // The loop of components ends; a broken glyph file is skipped.
        assert!(glyph_named(&f, "loop1").outline.segments().next().is_none());
        assert!(f.glyphs.iter().all(|g| g.name != "missing"));
        // Kerning: group pairs, a glyph exception beating them, a zero exception removing one.
        let mut pairs: Vec<(&str, &str, i16)> = f.kerning.iter().map(|k| (k.0.as_str(), k.1.as_str(), k.2)).collect();
        pairs.sort();
        assert_eq!(pairs, [("A", "B", -40), ("A", "o", -40), ("A", "space", -5), ("Aacute", "o", -10), ("Aacute", "space", -5), ("B", "B", -20), ("B", "o", -20)]);
        assert_eq!(f.ligatures, [(vec!["A".to_string(), "o".to_string()], "B".to_string()), (vec!["o".to_string(), "o".to_string()], "Double".to_string())]);
        // The font becomes a TrueType font.
        let back = read_font(&write_ttf(&f).unwrap(), 0).unwrap();
        assert_eq!(back.glyphs.len(), f.glyphs.len());
        assert_eq!(back.kerning.len(), 7);
    }

    #[test]
    fn ufo3_picks_its_default_layer_and_protects_paths() {
        let mut files = ufo2_files();
        let s = |v: &str| Plist::Str(v.to_string());
        files.insert("metainfo.plist".into(), plist_bytes(&dict(vec![("creator", s("test")), ("formatVersion", Plist::Int(3))])));
        let layers = Plist::Array(vec![Plist::Array(vec![s("Background"), s("glyphs.background")]), Plist::Array(vec![s("public.default"), s("glyphs.main")])]);
        files.insert("layercontents.plist".into(), plist_bytes(&layers));
        let moved: Vec<(String, Vec<u8>)> = files.iter().filter(|(k, _)| k.starts_with("glyphs/")).map(|(k, v)| (k.replacen("glyphs/", "glyphs.main/", 1), v.clone())).collect();
        files.retain(|k, _| !k.starts_with("glyphs/"));
        files.extend(moved);
        files.insert("glyphs.background/contents.plist".into(), plist_bytes(&Plist::Dict(vec![("Z".into(), s("Z_.glif"))])));
        let f = read_ufo(&UfoSource::Files(files.clone())).unwrap();
        assert_eq!(f.glyphs.len(), 10);
        // A layer name that climbs out of the folder is not followed (the default "glyphs" is not there).
        files.insert("layercontents.plist".into(), plist_bytes(&Plist::Array(vec![Plist::Array(vec![s("public.default"), s("../glyphs.main")])])));
        assert!(read_ufo(&UfoSource::Files(files)).is_err());
        assert!(!plain_name("../x") && !plain_name("a/b") && !plain_name("") && !plain_name("..") && plain_name("a.glif"));
        assert!(read_ufo(&UfoSource::Files(HashMap::new())).unwrap_err().contains("metainfo"));
    }

    #[test]
    fn ufo_glyph_file_names_follow_the_rules() {
        let mut taken = HashSet::new();
        let mut name = |n: &str| ufo_file_name(n, &mut taken);
        assert_eq!(name("a"), "a.glif");
        assert_eq!(name("A"), "A_.glif");
        assert_eq!(name("Ab"), "A_b.glif");
        assert_eq!(name(".notdef"), "_notdef.glif");
        assert_eq!(name("a/b:c"), "a_b_c.glif");
        assert_eq!(name("con"), "_con.glif");
        assert_eq!(name("Con.alt"), "C_on.alt.glif");
        assert_eq!(name("aux.alt"), "_aux.alt.glif");
        assert_eq!(name("Ñ"), "Ñ_.glif");
        // "a_b" is taken once the case is ignored ("Ab" is A_b): it gets a counter, and again.
        assert_eq!(name("a_b"), "a_b000000000000001.glif");
        assert_eq!(name("a_b"), "a_b000000000000002.glif");
        assert_eq!(name("A_b"), "A__b.glif");
        let long = "x".repeat(400);
        let first = name(&long);
        assert!(first.len() <= 255 && first.ends_with(".glif"), "{}", first.len());
        let second = name(&long);
        assert!(second.len() <= 255 && second != first);
    }

    #[test]
    fn ufo_writing_reads_back_through_every_path() {
        let src = sample();
        let files = write_ufo(&src);
        let paths: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        for want in ["metainfo.plist", "fontinfo.plist", "layercontents.plist", "lib.plist", "glyphs/contents.plist", "kerning.plist", "features.fea",
            "glyphs/_notdef.glif", "glyphs/A_.glif", "glyphs/space.glif", "glyphs/fi.glif", "glyphs/smile.glif"] {
            assert!(paths.contains(&want), "{want} in {paths:?}");
        }
        assert_eq!(paths.len(), paths.iter().copied().collect::<HashSet<&str>>().len());
        assert_eq!(paths.iter().filter(|p| p.ends_with(".glif")).count(), 9);
        let text = |p: &str| String::from_utf8(files.iter().find(|f| f.0 == p).unwrap().1.clone()).unwrap();
        assert!(text("glyphs/A_.glif").contains("<glyph name=\"A\" format=\"2\">") && text("glyphs/A_.glif").contains("<unicode hex=\"0041\"/>"));
        assert!(text("glyphs/smile.glif").contains("<unicode hex=\"1F600\"/>"));
        assert!(text("features.fea").contains("sub f i by fi;"));
        assert!(text("fontinfo.plist").contains("<key>familyName</key>") && text("fontinfo.plist").contains("Mi Fuente Ñ"));
        let lib = plist_parse(&files.iter().find(|f| f.0 == "lib.plist").unwrap().1).unwrap();
        let Some(Plist::Array(order)) = lib.get("public.glyphOrder") else { panic!("no glyph order") };
        assert_eq!(order.first().and_then(Plist::text), Some(".notdef"));

        let want = read_font(&write_ttf(&src).unwrap(), 0).unwrap();
        let from_zip = read_any(&write_ufoz(&src).unwrap(), "ufoz", 0).unwrap();
        assert_same_glyphs(&want, &from_zip, 1.0, true, "ufoz");
        assert_eq!((&from_zip.kerning, &from_zip.ligatures), (&want.kerning, &want.ligatures));
        assert_eq!((from_zip.info.family.as_str(), from_zip.info.version.as_str(), from_zip.info.upm), ("Mi Fuente Ñ", "1.002", 1000));
        assert_eq!((from_zip.info.designer.as_str(), from_zip.info.license.as_str(), from_zip.info.description.as_str()), ("Estudio Ñandú", "Uso libre", "Fuente de prueba"));
        assert_eq!((from_zip.info.x_height, from_zip.info.line_gap, from_zip.info.underline_position), (480, 90, -120));
        // The same files in a folder, and in a zip without the .ufo folder or with junk beside it.
        let dir = std::env::temp_dir().join(format!("presscraft-fontfile-{}.ufo", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, data) in &files {
            let full = dir.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, data).unwrap();
        }
        let from_dir = read_ufo_dir(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_same_glyphs(&from_zip, &from_dir.unwrap(), 0.0, true, "folder");
        assert!(read_ufo_dir(&dir).is_err());
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (path, data) in &files {
            z.start_file(path.as_str(), options).unwrap();
            z.write_all(data).unwrap();
        }
        z.start_file("__MACOSX/._metainfo.plist", options).unwrap();
        z.write_all(b"junk").unwrap();
        let flat = read_any(&z.finish().unwrap().into_inner(), "ufoz", 0).unwrap();
        assert_same_glyphs(&from_zip, &flat, 0.0, true, "flat zip");
        assert!(read_any(b"", "ufo", 0).unwrap_err().contains("carpeta"));
    }

    #[test]
    fn ufo_outlines_survive_writing() {
        // Shapes of every kind, with a start point that is not the first corner.
        let mut path = BezPath::new();
        path.move_to((0., 0.));
        path.line_to((100., 0.));
        path.quad_to((150., 0.), (150., 50.));
        path.curve_to((150., 100.), (100., 150.), (50., 150.));
        path.line_to((0., 100.));
        path.close_path();
        path.move_to((20., 20.));
        path.curve_to((30., 20.), (40., 30.), (40., 40.));
        path.curve_to((40., 50.), (30., 60.), (20., 60.));
        path.curve_to((10., 60.), (0., 50.), (0., 40.));
        path.curve_to((0., 30.), (10., 20.), (20., 20.)); // ends on its start point
        path.close_path();
        let f = FontData { glyphs: vec![glyph("shape", Some(0x41), 300, path.clone())], ..Default::default() };
        let back = read_any(&write_ufoz(&f).unwrap(), "ufoz", 0).unwrap();
        let got = &glyph_named(&back, "shape").outline;
        assert_eq!(got.bounding_box(), path.bounding_box());
        assert_eq!(got.elements().iter().filter(|e| matches!(e, PathEl::CurveTo(..))).count(), 5);
        assert_eq!(got.elements().iter().filter(|e| matches!(e, PathEl::QuadTo(..))).count(), 1);
        assert!((got.area().abs() - path.area().abs()).abs() < 1e-6, "{} vs {}", got.area(), path.area());
        // Duplicate and empty names are made unique and kept.
        let twice = FontData {
            glyphs: vec![glyph("a", Some(0x61), 100, BezPath::new()), glyph("a", Some(0x62), 100, BezPath::new()), glyph("", None, 100, BezPath::new())],
            ..Default::default()
        };
        let back = read_any(&write_ufoz(&twice).unwrap(), "ufoz", 0).unwrap();
        assert_eq!(names(&back), [".notdef", "a", "a.1", "glyph"]);
    }

    #[test]
    fn plists_round_trip() {
        let value = dict(vec![
            ("text", Plist::Str("a < b & \"c\" ñ".into())),
            ("int", Plist::Int(-7)),
            ("real", Plist::Real(-8.5)),
            ("yes", Plist::Bool(true)),
            ("no", Plist::Bool(false)),
            ("list", Plist::Array(vec![Plist::Int(1), Plist::Array(vec![]), dict(vec![])])),
            ("nested", dict(vec![("deep", Plist::Array(vec![Plist::Str(String::new())]))])),
        ]);
        assert_eq!(plist_parse(&plist_bytes(&value)), Some(value));
        assert_eq!(plist_parse(b"<plist><dict><key>a</key></dict></plist>"), None);
        assert_eq!(plist_parse(b"not xml"), None);
        assert_eq!(plist_parse(b"<html/>"), None);
        // Absurd nesting is cut at a fixed depth instead of recursing without end.
        let deep = format!("<plist>{}{}</plist>", "<array>".repeat(5000), "</array>".repeat(5000));
        let mut depth = 0;
        let mut at = plist_parse(deep.as_bytes());
        while let Some(Plist::Array(mut items)) = at {
            depth += 1;
            at = items.pop();
        }
        assert!((20..=26).contains(&depth), "{depth}");
    }

    // ── Hostile input ───────────────────────────────────────────────────────────────────────

    /// Feeds `read` every prefix (each `step` bytes) and scrambled copies of `bytes`; nothing may panic.
    fn hammer(bytes: &[u8], step: usize, rounds: usize, seed: &mut u32, read: &dyn Fn(&[u8])) {
        for cut in (0..bytes.len()).step_by(step) {
            read(&bytes[..cut]);
        }
        for _ in 0..rounds {
            let mut copy = bytes.to_vec();
            for _ in 0..(1 + *seed % 6) {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                let at = *seed as usize % copy.len();
                copy[at] = (*seed >> 24) as u8;
            }
            read(&copy);
        }
    }

    #[test]
    fn damaged_files_never_panic() {
        let mut seed = 0x9E37_79B9u32;
        let ttf = write_ttf(&sample()).unwrap();
        let svg = write_svg_font(&sample(), true).into_bytes();
        let pfa = write_type1(&sample()).unwrap();
        let ufoz = write_ufoz(&sample()).unwrap();
        let eot = write_eot(&ttf, &["https://a.example".into()]).unwrap();
        let woff2 = write_woff2(&ttf, &quick()).unwrap();
        let woff = write_woff(&ttf).unwrap();
        let collection = woff2_collection(&[&ttf, &ttf]);
        hammer(&woff, 29, 400, &mut seed, &|b| {
            let _ = unwrap_woff(b);
        });
        for file in [&woff2, &collection, &HMTX_LSB_WOFF2.to_vec(), &TRANSFORM_WOFF2.to_vec()] {
            hammer(file, 7, 600, &mut seed, &|b| {
                let _ = unwrap_woff2(b, 0);
                let _ = unwrap_woff2(b, 1);
                let _ = woff2_font_count(b);
            });
        }
        hammer(&eot, 17, 400, &mut seed, &|b| {
            let _ = unwrap_eot(b);
        });
        hammer(&svg, 997, 150, &mut seed, &|b| {
            let _ = read_svg_font(b, 0);
            let _ = svg_font_count(b);
        });
        hammer(SVG_FONT.as_bytes(), 31, 400, &mut seed, &|b| {
            let _ = read_svg_font(b, 0);
        });
        for file in [&pfa, &TYPE1_PFB.to_vec(), &TYPE1_BIN_PFA.to_vec()] {
            hammer(file, 53, 250, &mut seed, &|b| {
                let _ = read_type1(b);
            });
        }
        hammer(&ufoz, 97, 150, &mut seed, &|b| {
            let _ = read_ufoz(b);
        });
        let files = ufo2_files();
        for (name, data) in &files {
            for _ in 0..60 {
                let mut broken = data.clone();
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let at = seed as usize % broken.len();
                broken[at] = (seed >> 24) as u8;
                broken.truncate(1 + (seed as usize >> 8) % data.len());
                let mut copy = files.clone();
                copy.insert(name.clone(), broken);
                let _ = read_ufo(&UfoSource::Files(copy));
            }
        }
        // The same through the public door, where a panic would be caught but must not happen anyway.
        for (bytes, ext) in [(&woff2, "woff2"), (&eot, "eot"), (&svg, "svg"), (&pfa, "pfa"), (&ufoz, "ufoz"), (&ttf, "ttf")] {
            for cut in (0..bytes.len()).step_by(bytes.len() / 20 + 1) {
                let _ = read_any(&bytes[..cut], ext, 0);
                let _ = font_count(&bytes[..cut], ext);
            }
        }
    }

    #[test]
    fn decompression_bombs_are_refused_quickly() {
        let start = std::time::Instant::now();
        // WOFF2: a table claiming 3 GB, then 200 MB behind a stream that is tiny, then four of 100 MB.
        let mut directory = vec![0u8]; // cmap, untransformed
        push_base128(&mut directory, 3_000_000_000);
        assert!(unwrap_woff2(&raw_woff2(0x0001_0000, 1, &directory, &[0x3B]), 0).is_err());
        let mut directory = vec![0u8];
        push_base128(&mut directory, 200 << 20);
        let packed = brotli_encode(&[7u8; 100], 1).unwrap();
        assert!(unwrap_woff2(&raw_woff2(0x0001_0000, 1, &directory, &packed), 0).is_err());
        let mut directory = Vec::new();
        for tag in 0..4u8 {
            directory.push(tag);
            push_base128(&mut directory, 100 << 20);
        }
        assert!(unwrap_woff2(&raw_woff2(0x0001_0000, 4, &directory, &packed), 0).is_err());
        // A glyf transform that says it has 65535 glyphs and a few bytes of data.
        let mut transformed = vec![0u8, 0, 0, 0, 0xFF, 0xFF, 0, 0];
        transformed.extend([0u8; 28]);
        let mut directory = vec![10u8];
        push_base128(&mut directory, 1000);
        push_base128(&mut directory, transformed.len() as u32);
        directory.push(11);
        push_base128(&mut directory, 0);
        push_base128(&mut directory, 0);
        let packed = brotli_encode(&transformed, 1).unwrap();
        assert!(unwrap_woff2(&raw_woff2(0x0001_0000, 2, &directory, &packed), 0).is_err());
        // WOFF 1.0: a table of 1 GB.
        let mut woff = write_woff(&write_ttf(&sample()).unwrap()).unwrap();
        woff[44 + 12..44 + 16].copy_from_slice(&(1u32 << 30).to_be_bytes());
        assert!(unwrap_woff(&woff).is_err());
        // XML with nested entities (the "billion laughs"): refused by the parser, not expanded.
        let mut xml = String::from("<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a0 \"lol\">");
        for k in 1..10 {
            xml += &format!("<!ENTITY a{k} \"{}\">", format!("&a{};", k - 1).repeat(10));
        }
        xml += "]><svg><font horiz-adv-x=\"1\"><glyph glyph-name=\"&a9;\" unicode=\"a\"/></font></svg>";
        assert!(read_svg_font(xml.as_bytes(), 0).is_err());
        assert!(start.elapsed().as_secs() < 20, "took {:?}", start.elapsed());
    }

    // ── Real files on this machine (skipped where they are not) ─────────────────────────────

    const GIDOCGEN: &str = "/opt/local/Library/Frameworks/Python.framework/Versions/3.14/lib/python3.14/site-packages/gidocgen/templates/basic";
    const FONTAWESOME: &str = "/Applications/Graphisoft/Archicad 29 (Intel-based Mac)/Cineware/resource/modules/licensing.module/html/my/assets/css/libs/fontawesome/webfonts";
    const FAMILYTREE: &str = "/Applications/MacFamilyTree 10.app/Contents/Frameworks/MacFamilyTreeCore.framework/Versions/A/Resources/WebSiteExport/Themes";
    const URW: &str = "/opt/local/share/fonts/urw-fonts";
    const ADOBE_FONTS: &str = "/Applications/Adobe Illustrator 2027/Adobe Illustrator.app/Contents/Required/PDFL Resource/Resource/Fonts";

    fn real(path: &str) -> Option<Vec<u8>> {
        let bytes = std::fs::read(path).ok();
        if bytes.is_none() {
            eprintln!("skipped, no such file here: {path}");
        }
        bytes
    }

    #[test]
    fn real_woff2_files_equal_their_woff_twins() {
        let cases = [(GIDOCGEN, "RedHatText-Regular"), (GIDOCGEN, "RedHatDisplay-BoldItalic"), (GIDOCGEN, "RedHatDisplay-Black"),
            (FONTAWESOME, "fa-solid-900"), (FONTAWESOME, "fa-brands-400"), (FONTAWESOME, "fa-regular-400")];
        for (dir, stem) in cases {
            let (Some(woff2), Some(woff)) = (real(&format!("{dir}/{stem}.woff2")), real(&format!("{dir}/{stem}.woff"))) else { continue };
            let (a, b) = (read_any(&woff2, "woff2", 0).unwrap(), read_any(&woff, "woff", 0).unwrap());
            assert!(a.glyphs.len() > 100);
            assert_same_glyphs(&b, &a, 0.0, true, stem);
            for (x, y) in a.glyphs.iter().zip(&b.glyphs) {
                assert_eq!(x.outline.segments().count(), y.outline.segments().count(), "{stem}: {}", x.name);
            }
            assert_eq!((&a.kerning, &a.ligatures, &a.info), (&b.kerning, &b.ligatures, &b.info), "{stem}");
        }
        // Writing it again: the glyph transform pays off on a real font, and what it makes reads back.
        for stem in ["RedHatText-Regular", "RedHatDisplay-Bold"] {
            let Some(woff2) = real(&format!("{GIDOCGEN}/{stem}.woff2")) else { continue };
            let sfnt = unwrap_woff2(&woff2, 0).unwrap();
            let slow = |transform| write_woff2(&sfnt, &Woff2Options { quality: 8, transform, ..Default::default() }).unwrap();
            let (stored, transformed) = (slow(false), slow(true));
            assert!(transformed.len() * 100 < stored.len() * 97, "{stem}: {} vs {}", transformed.len(), stored.len());
            let (want, got) = (read_font(&sfnt, 0).unwrap(), read_any(&transformed, "woff2", 0).unwrap());
            assert_same_glyphs(&want, &got, 0.0, true, stem);
            assert_eq!((&got.kerning, &got.ligatures), (&want.kerning, &want.ligatures));
            let tables = |b: &[u8]| tables_of(&unwrap_woff2(b, 0).unwrap());
            let (before, after) = (tables(&woff2), tables(&transformed));
            let canonical = |t: &BTreeMap<[u8; 4], Vec<u8>>| transform_glyf(&t[b"glyf"], &t[b"loca"], &t[b"head"], &t[b"maxp"]).unwrap();
            assert_eq!(canonical(&before), canonical(&after), "{stem}: the glyph data holds the same");
        }
        let segoe = "/Applications/Microsoft Word.app/Contents/Resources/sdx/FA000000203/OfflineFiles";
        for (dir, stem) in [(GIDOCGEN, "RedHatText-Medium"), (segoe, "Segoe-Sans-Text_0ba95e3ed3ce668e54e76445bc4d720e")] {
            if let Some(bytes) = real(&format!("{dir}/{stem}.woff2")) {
                let f = read_any(&bytes, "", 0).unwrap();
                assert!(f.glyphs.len() > 50 && f.info.upm > 0 && !f.info.family.is_empty());
                assert!(f.glyphs.iter().filter(|g| g.outline.segments().next().is_some()).count() > 40);
            }
        }
    }

    #[test]
    fn real_eot_files_read_and_compressed_ones_are_explained() {
        for stem in ["fa-solid-900", "fa-brands-400", "fa-regular-400"] {
            let (Some(eot), Some(woff)) = (real(&format!("{FONTAWESOME}/{stem}.eot")), real(&format!("{FONTAWESOME}/{stem}.woff"))) else { continue };
            let (a, b) = (read_any(&eot, "eot", 0).unwrap(), read_any(&woff, "woff", 0).unwrap());
            assert_same_glyphs(&b, &a, 0.0, true, stem);
        }
        for path in ["Scroll/Images/AlexBrush-Regular", "Water/Images/JosefinSans-Light", "Clean/Images/GenR102", "Pink/Images/OFLGoudyStMTT"] {
            if let Some(eot) = real(&format!("{FAMILYTREE}/{path}.eot")) {
                let f = read_any(&eot, "eot", 0).unwrap();
                assert!(f.glyphs.len() > 150 && f.glyphs[0].name == ".notdef" && !f.info.family.is_empty(), "{path}");
            }
        }
        let bootstrap = "/Applications/Panels.app/Contents/Resources/GCDWebServer_GCDWebServers.bundle/Contents/Resources/GCDWebUploader.bundle/Contents/Resources/fonts/glyphicons-halflings-regular.eot";
        if let Some(eot) = real(bootstrap) {
            assert!(read_any(&eot, "eot", 0).unwrap_err().contains("MicroType Express"));
        }
    }

    #[test]
    fn real_type1_fonts_read() {
        if let Some(pfb) = real(&format!("{URW}/n019003l.pfb")) {
            let f = read_any(&pfb, "pfb", 0).unwrap();
            assert_eq!((f.info.family.as_str(), f.info.style.as_str(), f.info.weight, f.info.upm), ("Nimbus Sans L", "Regular", 400, 1000));
            assert_eq!(f.glyphs.len(), 563);
            let a = glyph_named(&f, "A");
            assert_eq!((a.advance, a.unicodes.as_slice()), (667, [0x41].as_slice()));
            assert_eq!(a.outline.bounding_box(), Rect::new(17.0, 0.0, 653.0, 729.0));
            // Accented letters are `seac` composites of two other glyphs.
            let aacute = glyph_named(&f, "Aacute");
            assert_eq!((aacute.advance, aacute.unicodes.as_slice()), (667, [0xC1].as_slice()));
            assert_eq!(aacute.outline.bounding_box(), Rect::new(17.0, 0.0, 653.0, 939.0));
            assert_eq!(glyph_named(&f, "Euro").unicodes, [0x20AC]);
            assert_eq!(glyph_named(&f, "fi").unicodes, [0xFB01]);
            assert_eq!(f.glyphs[0].name, ".notdef");
            assert_eq!((f.info.x_height, f.info.cap_height), (524, 729));
        }
        if let Some(pfb) = real(&format!("{URW}/s050000l.pfb")) {
            let f = read_any(&pfb, "pfb", 0).unwrap();
            assert_eq!(glyph_named(&f, "alpha").unicodes, [0x3B1]);
            assert_eq!(glyph_named(&f, "alpha").advance, 631);
            assert_eq!(glyph_named(&f, "summation").unicodes, [0x2211]);
        }
        // A Multiple Master font: its blended outlines stay inside the font's own bounding box.
        if let Some(pfb) = real(&format!("{ADOBE_FONTS}/zx______.pfb")) {
            let f = read_any(&pfb, "pfb", 0).unwrap();
            assert_eq!(f.glyphs.len(), 230);
            let boxes = f.glyphs.iter().filter(|g| g.outline.segments().next().is_some()).map(|g| g.outline.bounding_box());
            let union = boxes.reduce(|a, b| a.union(b)).unwrap();
            assert!(union.x0 >= -190.0 && union.y0 >= -263.0 && union.x1 <= 1153.0 && union.y1 <= 864.0, "{union:?}");
            assert!(union.y0 < -260.0 && union.x1 > 1150.0 && union.y1 > 860.0, "{union:?}");
            assert!(glyph_named(&f, "A").advance > 300 && glyph_named(&f, "A").advance < 900);
        }
    }
}
