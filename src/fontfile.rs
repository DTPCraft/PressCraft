//! Font files for the Font mode: writes TrueType (`glyf`) and OpenType/CFF fonts, wraps them in
//! WOFF 1.0, and reads TTF, OTF and TTC files back into editable glyphs.
//!
//! Outlines are [`BezPath`]s in font units with y pointing up. The writers fix each contour's
//! direction from its nesting depth, so contours may be drawn either way round, but they must not
//! overlap (union them first). Kerning is written to `kern` and `GPOS`, ligatures to `GSUB` `liga`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

// ── Public functions ────────────────────────────────────────────────────────────────────────

/// Writes a TrueType font (`glyf` outlines; cubics become quadratic splines within half a unit).
pub fn write_ttf(f: &FontData) -> Result<Vec<u8>, String> {
    let p = prepare(f)?;
    let (mut glyf, mut offsets, mut boxes) = (Vec::new(), vec![0], Vec::new());
    let (mut max_points, mut max_contours) = (0u16, 0u16);
    for (contours, name) in p.outlines.iter().zip(&p.names) {
        let points: Vec<Vec<TtPoint>> =
            contours.iter().map(|c| tt_contour(&reversed(c))).filter(|c| !c.is_empty()).collect();
        let total: usize = points.iter().map(Vec::len).sum();
        let (Ok(total), Ok(n)) = (u16::try_from(total), i16::try_from(points.len())) else {
            return Err(format!("glyph '{name}' has too many points"));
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
            loca.u32(u32::try_from(o).map_err(|_| "glyph data too large")?);
        } else {
            loca.u16((o / 2) as u16);
        }
    }
    build_font(&p, &boxes, Outlines::Glyf { glyf, loca, long, max_points, max_contours })
}

/// Writes an OpenType font with CFF outlines (`OTTO`), hint-free Type 2 charstrings.
pub fn write_otf(f: &FontData) -> Result<Vec<u8>, String> {
    let p = prepare(f)?;
    let (default_width, nominal_width) = cff_widths(&p.advances);
    let (mut charstrings, mut boxes) = (Vec::new(), Vec::new());
    for ((contours, name), &advance) in p.outlines.iter().zip(&p.names).zip(&p.advances) {
        let width = (i32::from(advance) != default_width).then_some(i32::from(advance) - nominal_width);
        let (cs, bbox) = charstring(contours, width).map_err(|e| format!("glyph '{name}': {e}"))?;
        charstrings.push(cs);
        boxes.push(bbox);
    }
    let cff = cff_table(&p, &charstrings, union_all(&boxes), default_width, nominal_width)?;
    build_font(&p, &boxes, Outlines::Cff(cff))
}

/// Wraps a TrueType or CFF font (not a collection) in WOFF 1.0, zlib-compressing each table.
pub fn write_woff(sfnt: &[u8]) -> Result<Vec<u8>, String> {
    let short = || "the font is truncated".to_string();
    let flavor = rd32(sfnt, 0).ok_or_else(short)?;
    if !matches!(&flavor.to_be_bytes(), b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err("not a single TrueType or OpenType font".into());
    }
    let count = usize::from(rd16(sfnt, 4).ok_or_else(short)?);
    if count == 0 {
        return Err("the font has no tables".into());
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
    let to32 = |v: usize| u32::try_from(v).map_err(|_| "font too large for WOFF".to_string());
    let revision = tables.iter().find(|t| &t.0 == b"head").and_then(|t| rd32(sfnt, t.2 + 4)).unwrap_or(0x0001_0000);
    let mut out = Vec::with_capacity(end);
    out.tag(b"wOFF");
    for v in [flavor, to32(end)?, (count as u32) << 16, to32(sfnt_size)?, revision, 0, 0, 0, 0, 0] {
        out.u32(v); // numTables + reserved, version from head, no metadata or private data
    }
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
    Ok(out)
}

/// Reads font `index` of a TTF, OTF or TTC file: names, metrics, outlines (quadratics stay
/// quadratics), advances, code points, glyph names, kerning and `liga` ligatures.
pub fn read_font(bytes: &[u8], index: u32) -> Result<FontData, String> {
    // ttf-parser has debug assertions that damaged files can trip; they become errors too.
    std::panic::catch_unwind(|| read_face(bytes, index)).unwrap_or_else(|_| Err("the font is damaged".into()))
}

fn read_face(bytes: &[u8], index: u32) -> Result<FontData, String> {
    let face = Face::parse(bytes, index).map_err(|e| format!("cannot read the font: {e}"))?;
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
        return Err(format!("{} glyphs; a font holds at most 65535", order.len()));
    }
    let (mut used, mut ids, mut cmap) = (HashSet::new(), HashMap::new(), BTreeMap::new());
    let (mut names, mut outlines) = (Vec::new(), Vec::new());
    for (gid, g) in order.iter().enumerate() {
        let name = if gid == 0 { ".notdef".to_string() } else { output_name(g, gid) };
        names.push(unique_name(&name, &mut used, 63));
        ids.entry(g.name.as_str()).or_insert(gid as u16);
        outlines.push(orient(contours_of(&g.outline).map_err(|e| format!("glyph '{}': {e}", g.name))?));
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
        return Err(format!("units per em must be 16–16384, not {}", i.upm));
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
        if ok(p.x) && ok(p.y) { Ok(p) } else { Err(format!("point ({}, {}) is outside ±{COORD_LIMIT}", p.x, p.y)) }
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
    let (mut flags, mut xs, mut ys, mut prev) = (Vec::new(), Vec::new(), Vec::new(), (0, 0));
    for p in &all {
        let mut flag = u8::from(p.on);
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
    Some(bbox)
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
            _ => return Err(format!("value {v} does not fit a charstring")),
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
        let id = id.ok_or("too many glyph names for a CFF font")?;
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
    Glyf { glyf: Vec<u8>, loca: Vec<u8>, long: bool, max_points: u16, max_contours: u16 },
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
        Outlines::Glyf { glyf, loca, max_points, max_contours, .. } => {
            maxp.u32(0x0001_0000);
            for v in [count, max_points, max_contours, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
                maxp.u16(v); // no composites, no instructions; maxZones 2
            }
            let post = post_table(p, true);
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
    if let Some(head) = records.iter().find(|r| &r.0 == b"head") {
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
            return Err("the font's names and texts are too long".into());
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

    fn polygon(points: &[(f64, f64)]) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(points[0]);
        for &p in &points[1..] {
            path.line_to(p);
        }
        path.close_path();
        path
    }

    fn glyph(name: &str, cp: Option<u32>, advance: u16, outline: BezPath) -> Glyph {
        Glyph { name: name.into(), unicodes: cp.into_iter().collect(), advance, outline }
    }

    /// Holes drawn the same way round as their outer contours, ".notdef" out of place, a
    /// supplementary-plane glyph made of quadratics, a kerning pair naming a missing glyph.
    fn sample() -> FontData {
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
    fn directory(font: &[u8]) -> Vec<([u8; 4], u32, usize, usize)> {
        (0..usize::from(rd16(font, 4).unwrap()))
            .map(|i| {
                let r = 12 + 16 * i;
                let field = |k| rd32(font, r + k).unwrap();
                (font[r..r + 4].try_into().unwrap(), field(4), field(8) as usize, field(12) as usize)
            })
            .collect()
    }

    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> &'a [u8] {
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
