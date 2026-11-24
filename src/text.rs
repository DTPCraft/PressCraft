//! Type: the fonts installed on this computer (found by reading only each file's name and OS/2
//! tables), shaping with kerning and ligatures (harfrust, a HarfBuzz port), and the composer that
//! sets stories into threaded text frames: columns, insets, paragraph and character formats,
//! leading, justification, drop caps, bullets and numbering, text wrap around other objects,
//! vertical alignment, overset text. Also caret and selection geometry for editing.

use crate::model::{Align, Caps, CharFmt, Document, Kind, ListKind, Para, Story, TextData, TextKind, VAlign, WrapMode};
use kurbo::{Affine, Point, Rect};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEFAULT_FAMILY: &str = "Helvetica Neue";

#[derive(Clone, Debug)]
pub struct FaceInfo {
    pub family: String,
    pub style: String,
    pub path: PathBuf,
    pub index: u32,
    pub weight: u16,
    pub italic: bool,
}

// ---------------------------------------------------------------------------------------------
// Finding fonts without reading whole files

fn be16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(o)?, *b.get(o + 1)?]))
}
fn be32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*b.get(o)?, *b.get(o + 1)?, *b.get(o + 2)?, *b.get(o + 3)?]))
}

fn read_at(f: &mut std::fs::File, off: u64, len: usize) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    f.seek(SeekFrom::Start(off)).ok()?;
    let mut v = vec![0u8; len];
    f.read_exact(&mut v).ok()?;
    Some(v)
}

fn decode_name(b: &[u8], platform: u16) -> String {
    if platform == 3 || platform == 0 {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        b.iter().map(|&c| if c < 128 { c as char } else { '?' }).collect()
    }
}

fn face_names(f: &mut std::fs::File, dir_off: u64) -> Option<(String, String, u16, bool)> {
    let head = read_at(f, dir_off, 12)?;
    let n = be16(&head, 4)? as usize;
    let recs = read_at(f, dir_off + 12, n * 16)?;
    let mut name_t = None;
    let mut os2_t = None;
    for i in 0..n {
        let r = &recs[i * 16..i * 16 + 16];
        let tag = &r[0..4];
        let off = be32(r, 8)? as u64;
        let len = be32(r, 12)? as usize;
        if tag == b"name" {
            name_t = Some((off, len));
        } else if tag == b"OS/2" {
            os2_t = Some((off, len));
        }
    }
    let (noff, nlen) = name_t?;
    let nb = read_at(f, noff, nlen.min(1 << 20))?;
    let count = be16(&nb, 2)? as usize;
    let storage = be16(&nb, 4)? as usize;
    let mut best: HashMap<u16, (i32, String)> = HashMap::new();
    for i in 0..count {
        let o = 6 + i * 12;
        let (pid, eid, lid, nid, len, off) = (be16(&nb, o)?, be16(&nb, o + 2)?, be16(&nb, o + 4)?, be16(&nb, o + 6)?, be16(&nb, o + 8)? as usize, be16(&nb, o + 10)? as usize);
        if ![1, 2, 16, 17].contains(&nid) {
            continue;
        }
        let rank = match (pid, eid, lid) {
            (3, 1, 0x409) => 4,
            (3, 1, _) => 3,
            (0, _, _) => 2,
            (1, 0, 0) => 1,
            _ => continue,
        };
        let s = storage + off;
        let Some(bytes) = nb.get(s..s + len) else { continue };
        let txt = decode_name(bytes, pid);
        if txt.trim().is_empty() {
            continue;
        }
        if best.get(&nid).map(|b| b.0 < rank).unwrap_or(true) {
            best.insert(nid, (rank, txt));
        }
    }
    let family = best.get(&16).or(best.get(&1))?.1.trim().to_string();
    let style = best.get(&17).or(best.get(&2)).map(|x| x.1.trim().to_string()).unwrap_or_else(|| "Regular".into());
    let (mut weight, mut italic) = (400u16, false);
    if let Some((ooff, olen)) = os2_t {
        if let Some(ob) = read_at(f, ooff, olen.min(100)) {
            weight = be16(&ob, 4).unwrap_or(400);
            italic = be16(&ob, 62).map(|s| s & 1 == 1).unwrap_or(false);
        }
    }
    if family.starts_with('.') {
        return None;
    }
    let slanted = italic || style.to_lowercase().contains("italic") || style.to_lowercase().contains("oblique");
    Some((family, style, weight, slanted))
}

pub fn scan_file(path: &Path, out: &mut Vec<FaceInfo>) {
    let Ok(mut f) = std::fs::File::open(path) else { return };
    let Some(h) = read_at(&mut f, 0, 12) else { return };
    let offsets: Vec<u64> = if &h[0..4] == b"ttcf" {
        let n = be32(&h, 8).unwrap_or(0).min(256) as usize;
        match read_at(&mut f, 12, n * 4) {
            Some(b) => (0..n).filter_map(|i| be32(&b, i * 4).map(|x| x as u64)).collect(),
            None => vec![],
        }
    } else {
        vec![0]
    };
    for (i, off) in offsets.into_iter().enumerate() {
        if let Some((family, style, weight, italic)) = face_names(&mut f, off) {
            out.push(FaceInfo { family, style, path: path.to_path_buf(), index: i as u32, weight, italic });
        }
    }
}

pub fn font_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if cfg!(target_os = "macos") {
        v.push(PathBuf::from("/System/Library/Fonts"));
        v.push(PathBuf::from("/System/Library/Fonts/Supplemental"));
        v.push(PathBuf::from("/Library/Fonts"));
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h).join("Library/Fonts"));
        }
    } else if cfg!(windows) {
        v.push(PathBuf::from("C:\\Windows\\Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
        }
    } else {
        v.push(PathBuf::from("/usr/share/fonts"));
        v.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(&h).join(".local/share/fonts"));
            v.push(PathBuf::from(h).join(".fonts"));
        }
    }
    v
}

/// Every face in the font folders (runs on a background thread at start-up).
pub fn scan_system() -> Vec<FaceInfo> {
    let mut out = vec![];
    let mut stack: Vec<(PathBuf, u32)> = font_dirs().into_iter().map(|d| (d, 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 4 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            if ["ttf", "otf", "ttc", "otc"].contains(&ext.as_str()) {
                scan_file(&p, &mut out);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Loaded fonts

#[derive(Clone, Copy, Debug)]
pub struct ShapedGlyph {
    pub gid: u16,
    /// Em units.
    pub adv: f64,
    pub dx: f64,
    pub dy: f64,
    /// Character index (within the shaped text) the glyph belongs to.
    pub cluster: usize,
}

pub struct FontData {
    pub id: usize,
    pub bytes: Arc<Vec<u8>>,
    pub index: u32,
    pub upem: f64,
    pub ascent: f64,
    pub descent: f64,
    pub cap: f64,
    pub underline_pos: f64,
    pub underline_thick: f64,
    shaper: Option<harfrust::ShaperData>,
    glyphs: RefCell<HashMap<u16, Option<tiny_skia::Path>>>,
    shaped: RefCell<HashMap<String, Arc<Vec<ShapedGlyph>>>>,
}

impl FontData {
    fn load(id: usize, bytes: Arc<Vec<u8>>, index: u32) -> Option<FontData> {
        let face = ttf_parser::Face::parse(&bytes, index).ok()?;
        let upem = face.units_per_em() as f64;
        let ascent = face.ascender() as f64 / upem;
        let descent = -(face.descender() as f64) / upem;
        let cap = face.capital_height().map(|c| c as f64 / upem).unwrap_or(0.7);
        let (underline_pos, underline_thick) = face.underline_metrics().map(|m| (-(m.position as f64) / upem, m.thickness as f64 / upem)).unwrap_or((0.1, 0.05));
        // A font the shaper can't read is shaped glyph by glyph instead (never a closed app).
        let shaper = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| harfrust::FontRef::from_index(&bytes, index).ok().map(|f| harfrust::ShaperData::new(&f)))).ok().flatten();
        Some(FontData { id, bytes: bytes.clone(), index, upem, ascent, descent, cap, underline_pos, underline_thick, shaper, glyphs: RefCell::new(HashMap::new()), shaped: RefCell::new(HashMap::new()) })
    }

    /// Glyphs for `text` in em units, with the character each one belongs to.
    pub fn shape(&self, text: &str) -> Arc<Vec<ShapedGlyph>> {
        if let Some(v) = self.shaped.borrow().get(text) {
            return v.clone();
        }
        let mut out = vec![];
        let char_of_byte: Vec<usize> = {
            let mut m = vec![0usize; text.len() + 1];
            let mut ci = 0;
            for (b, _) in text.char_indices() {
                m[b] = ci;
                ci += 1;
            }
            m[text.len()] = ci;
            // Fill continuation bytes with their character.
            let mut last = 0;
            for (i, v) in m.iter_mut().enumerate() {
                if text.is_char_boundary(i) {
                    last = *v;
                } else {
                    *v = last;
                }
            }
            m
        };
        let mut shaped_ok = false;
        if let (Some(data), Ok(font)) = (&self.shaper, harfrust::FontRef::from_index(&self.bytes, self.index)) {
            // A panic in the shaper (an unusual font) falls back to glyph by glyph below.
            let shaped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let shaper = data.shaper(&font).build();
                let mut buf = harfrust::UnicodeBuffer::new();
                buf.push_str(text);
                buf.guess_segment_properties();
                let gb = shaper.shape(buf, harfrust::ShapeOptions::new());
                gb.glyph_infos()
                    .iter()
                    .zip(gb.glyph_positions())
                    .map(|(info, pos)| ShapedGlyph {
                        gid: info.glyph_id as u16,
                        adv: pos.x_advance as f64 / self.upem,
                        dx: pos.x_offset as f64 / self.upem,
                        dy: pos.y_offset as f64 / self.upem,
                        cluster: char_of_byte.get(info.cluster as usize).copied().unwrap_or(0),
                    })
                    .collect::<Vec<_>>()
            }));
            if let Ok(glyphs) = shaped {
                out = glyphs;
                shaped_ok = true;
            }
        }
        if !shaped_ok {
            if let Ok(face) = ttf_parser::Face::parse(&self.bytes, self.index) {
                for (i, c) in text.chars().enumerate() {
                    let g = face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
                    let adv = face.glyph_hor_advance(g).unwrap_or(0) as f64 / self.upem;
                    out.push(ShapedGlyph { gid: g.0, adv, dx: 0.0, dy: 0.0, cluster: i });
                }
            }
        }
        let v = Arc::new(out);
        let mut cache = self.shaped.borrow_mut();
        if cache.len() > 20000 {
            cache.clear();
        }
        cache.insert(text.to_string(), v.clone());
        v
    }

    /// The glyph's outline in em units, y down (ready to scale by the type size).
    pub fn glyph_path(&self, gid: u16) -> Option<tiny_skia::Path> {
        if let Some(p) = self.glyphs.borrow().get(&gid) {
            return p.clone();
        }
        struct B(tiny_skia::PathBuilder, f32);
        impl ttf_parser::OutlineBuilder for B {
            fn move_to(&mut self, x: f32, y: f32) {
                self.0.move_to(x * self.1, -y * self.1);
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.0.line_to(x * self.1, -y * self.1);
            }
            fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
                self.0.quad_to(x1 * self.1, -y1 * self.1, x * self.1, -y * self.1);
            }
            fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
                self.0.cubic_to(x1 * self.1, -y1 * self.1, x2 * self.1, -y2 * self.1, x * self.1, -y * self.1);
            }
            fn close(&mut self) {
                self.0.close();
            }
        }
        let path = ttf_parser::Face::parse(&self.bytes, self.index).ok().and_then(|face| {
            let mut b = B(tiny_skia::PathBuilder::new(), 1.0 / self.upem as f32);
            face.outline_glyph(ttf_parser::GlyphId(gid), &mut b)?;
            b.0.finish()
        });
        self.glyphs.borrow_mut().insert(gid, path.clone());
        path
    }

    /// Characters this font has (for the Glyphs panel), up to `max`.
    pub fn chars(&self, max: usize) -> Vec<char> {
        let mut v = vec![];
        if let Ok(face) = ttf_parser::Face::parse(&self.bytes, self.index) {
            if let Some(cmap) = face.tables().cmap {
                for st in cmap.subtables {
                    if !st.is_unicode() {
                        continue;
                    }
                    st.codepoints(|cp| {
                        if v.len() < max * 4 {
                            if let Some(c) = char::from_u32(cp) {
                                if !c.is_control() && c != ' ' {
                                    v.push(c);
                                }
                            }
                        }
                    });
                }
            }
        }
        v.sort();
        v.dedup();
        v.truncate(max);
        v
    }
}

pub struct FontDb {
    /// Family → its faces.
    pub families: BTreeMap<String, Vec<FaceInfo>>,
    loaded: RefCell<HashMap<(PathBuf, u32), Option<Arc<FontData>>>>,
    /// Each font file's bytes, read once (a collection's families share them).
    files: RefCell<HashMap<PathBuf, Arc<Vec<u8>>>>,
    resolved: RefCell<HashMap<(String, String), Option<Arc<FontData>>>>,
    next_id: RefCell<usize>,
    pub ready: bool,
}

impl FontDb {
    pub fn new() -> FontDb {
        FontDb { families: BTreeMap::new(), loaded: RefCell::new(HashMap::new()), files: RefCell::new(HashMap::new()), resolved: RefCell::new(HashMap::new()), next_id: RefCell::new(1), ready: false }
    }

    /// A first set of faces available at once (the default family and a few classics), before the
    /// full scan arrives.
    pub fn quick() -> FontDb {
        let mut db = FontDb::new();
        let mut faces = vec![];
        for p in [
            "/System/Library/Fonts/HelveticaNeue.ttc",
            "/System/Library/Fonts/Supplemental/Georgia.ttf",
            "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
            "/System/Library/Fonts/Supplemental/Georgia Italic.ttf",
            "/System/Library/Fonts/Avenir Next.ttc",
            "/System/Library/Fonts/Supplemental/Futura.ttc",
            "/System/Library/Fonts/NewYork.ttf",
            "/System/Library/Fonts/Palatino.ttc",
            "C:\\Windows\\Fonts\\arial.ttf",
            "C:\\Windows\\Fonts\\georgia.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        ] {
            let pb = PathBuf::from(p);
            if pb.exists() {
                scan_file(&pb, &mut faces);
            }
        }
        db.set_faces(faces);
        db
    }

    pub fn set_faces(&mut self, faces: Vec<FaceInfo>) {
        let mut fam: BTreeMap<String, Vec<FaceInfo>> = BTreeMap::new();
        for f in faces {
            let list = fam.entry(f.family.clone()).or_default();
            if !list.iter().any(|x| x.style == f.style) {
                list.push(f);
            }
        }
        for list in fam.values_mut() {
            list.sort_by_key(|f| (f.italic, f.weight));
        }
        self.families = fam;
        self.resolved.borrow_mut().clear();
    }

    pub fn styles(&self, family: &str) -> Vec<String> {
        self.families.get(family).map(|v| v.iter().map(|f| f.style.clone()).collect()).unwrap_or_default()
    }

    fn pick<'a>(&'a self, family: &str, style: &str) -> Option<&'a FaceInfo> {
        let list = self.families.get(family).or_else(|| self.families.get(DEFAULT_FAMILY)).or_else(|| self.families.values().next())?;
        if let Some(f) = list.iter().find(|f| f.style.eq_ignore_ascii_case(style)) {
            return Some(f);
        }
        let s = style.to_lowercase();
        let want_italic = s.contains("italic") || s.contains("oblique") || s.contains("cursiva");
        let want_w = if s.contains("black") || s.contains("heavy") {
            900
        } else if s.contains("extrabold") || s.contains("ultrabold") {
            800
        } else if s.contains("semibold") || s.contains("demi") {
            600
        } else if s.contains("bold") || s.contains("negrita") {
            700
        } else if s.contains("medium") {
            500
        } else if s.contains("light") {
            300
        } else if s.contains("thin") {
            100
        } else {
            400
        };
        list.iter().min_by_key(|f| (if f.italic == want_italic { 0 } else { 1000 }) + (f.weight as i32 - want_w).unsigned_abs() as i32)
    }

    pub fn face(&self, family: &str, style: &str) -> Option<Arc<FontData>> {
        let key = (family.to_string(), style.to_string());
        if let Some(f) = self.resolved.borrow().get(&key) {
            return f.clone();
        }
        let info = self.pick(family, style).cloned();
        let font = info.and_then(|i| self.load(&i.path, i.index));
        self.resolved.borrow_mut().insert(key, font.clone());
        font
    }

    pub fn load(&self, path: &Path, index: u32) -> Option<Arc<FontData>> {
        let key = (path.to_path_buf(), index);
        if let Some(f) = self.loaded.borrow().get(&key) {
            return f.clone();
        }
        let id = {
            let mut n = self.next_id.borrow_mut();
            *n += 1;
            *n
        };
        // A collection (.ttc) holds several families: its file is read once and shared by all.
        let bytes = {
            let cached = self.files.borrow().get(path).cloned();
            match cached {
                Some(b) => Some(b),
                None => std::fs::read(path).ok().map(Arc::new).inspect(|b| {
                    self.files.borrow_mut().insert(path.to_path_buf(), b.clone());
                }),
            }
        };
        let font = bytes.and_then(|b| FontData::load(id, b, index)).map(Arc::new);
        self.loaded.borrow_mut().insert(key, font.clone());
        font
    }

    pub fn has_family(&self, family: &str) -> bool {
        self.families.contains_key(family)
    }

    /// The face that stands for `family` and `style` (without loading it).
    pub fn face_info(&self, family: &str, style: &str) -> Option<FaceInfo> {
        self.pick(family, style).cloned()
    }

    /// How much memory the fonts loaded so far keep.
    pub fn loaded_bytes(&self) -> usize {
        self.files.borrow().values().map(|b| b.len()).sum()
    }

    /// Lets go of the fonts nothing uses any more (those shown while choosing one, say): every
    /// font whose family isn't in `keep`. Faces in use elsewhere stay alive through their own
    /// handles.
    pub fn release_unused(&self, keep: &std::collections::HashSet<String>) {
        let drop_paths: Vec<PathBuf> = self
            .families
            .iter()
            .filter(|(fam, _)| !keep.contains(*fam))
            .flat_map(|(_, faces)| faces.iter().map(|f| f.path.clone()))
            .filter(|p| !self.families.iter().any(|(fam, faces)| keep.contains(fam) && faces.iter().any(|f| &f.path == p)))
            .collect();
        if drop_paths.is_empty() {
            return;
        }
        let set: std::collections::HashSet<PathBuf> = drop_paths.into_iter().collect();
        self.loaded.borrow_mut().retain(|(p, _), _| !set.contains(p));
        self.files.borrow_mut().retain(|p, _| !set.contains(p));
        self.resolved.borrow_mut().retain(|(fam, _), _| keep.contains(fam));
    }
}

/// A family's name drawn in its own type, white on clear, `size` pixels tall, for the font list.
/// The font is read for this and let go (the list may show hundreds of families: keeping them all
/// loaded would fill the memory), very large files (emoji, big Asian collections) are left out,
/// and a font without the name's letters (symbols, other scripts) gives None, as does any
/// failure: the list then shows the name in the interface's type.
pub fn sample_image(db: &FontDb, family: &str, style: &str, size: f64) -> Option<tiny_skia::Pixmap> {
    let info = db.face_info(family, style)?;
    if std::fs::metadata(&info.path).map(|m| m.len() > 40_000_000).unwrap_or(true) {
        return None;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = std::fs::read(&info.path).ok()?;
        let face = ttf_parser::Face::parse(&bytes, info.index).ok()?;
        let upem = face.units_per_em() as f32;
        let k = size as f32 / upem.max(1.0);
        struct B(tiny_skia::PathBuilder, f32, f32, f32);
        impl ttf_parser::OutlineBuilder for B {
            fn move_to(&mut self, x: f32, y: f32) {
                self.0.move_to(self.2 + x * self.1, self.3 - y * self.1);
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.0.line_to(self.2 + x * self.1, self.3 - y * self.1);
            }
            fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
                self.0.quad_to(self.2 + x1 * self.1, self.3 - y1 * self.1, self.2 + x * self.1, self.3 - y * self.1);
            }
            fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
                self.0.cubic_to(self.2 + x1 * self.1, self.3 - y1 * self.1, self.2 + x2 * self.1, self.3 - y2 * self.1, self.2 + x * self.1, self.3 - y * self.1);
            }
            fn close(&mut self) {
                self.0.close();
            }
        }
        let chars: Vec<char> = family.chars().collect();
        let glyphs: Vec<Option<ttf_parser::GlyphId>> = chars.iter().map(|c| face.glyph_index(*c)).collect();
        let missing = glyphs.iter().zip(&chars).filter(|(g, c)| g.is_none() && !c.is_whitespace()).count();
        if missing * 3 > chars.len() {
            return None;
        }
        let space = face.glyph_index(' ').and_then(|g| face.glyph_hor_advance(g)).unwrap_or((upem * 0.3) as u16) as f32;
        let width: f32 = glyphs.iter().map(|g| g.and_then(|g| face.glyph_hor_advance(g)).map(|a| a as f32).unwrap_or(space)).sum::<f32>() * k;
        let (w, h) = ((width.ceil() as u32 + 4).clamp(4, 1600), (size * 1.45).ceil().max(1.0) as u32);
        let mut pm = tiny_skia::Pixmap::new(w, h)?;
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color_rgba8(255, 255, 255, 255);
        let baseline = size as f32 * 1.08;
        let mut x = 2.0f32;
        for g in glyphs {
            let adv = g.and_then(|g| face.glyph_hor_advance(g)).map(|a| a as f32).unwrap_or(space) * k;
            if let Some(g) = g {
                let mut b = B(tiny_skia::PathBuilder::new(), k, x, baseline);
                if face.outline_glyph(g, &mut b).is_some() {
                    if let Some(p) = b.0.finish() {
                        pm.fill_path(&p, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                    }
                }
            }
            x += adv;
            if x > w as f32 {
                break;
            }
        }
        Some(pm)
    }))
    .ok()
    .flatten()
}

// ---------------------------------------------------------------------------------------------
// Composition

#[derive(Clone)]
pub struct LGlyph {
    pub font: Arc<FontData>,
    pub gid: u16,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub color: crate::model::Rgba,
}

#[derive(Clone, Debug)]
pub struct LLine {
    pub para: usize,
    pub start: usize,
    pub end: usize,
    pub baseline: f64,
    pub top: f64,
    pub bottom: f64,
    /// x of every caret position start..=end.
    pub carets: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct Deco {
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub thick: f64,
    pub color: crate::model::Rgba,
}

#[derive(Clone, Default)]
pub struct FrameLayout {
    pub node: u64,
    pub glyphs: Vec<LGlyph>,
    pub lines: Vec<LLine>,
    pub decos: Vec<Deco>,
    /// Size the text needs (artistic text sizes itself to it).
    pub natural: (f64, f64),
}

#[derive(Clone, Default)]
pub struct StoryLayout {
    pub story: u64,
    pub frames: Vec<FrameLayout>,
    pub overset: bool,
}

impl StoryLayout {
    pub fn frame(&self, node: u64) -> Option<&FrameLayout> {
        self.frames.iter().find(|f| f.node == node)
    }
    /// Frame index and line of the caret at (para, ch).
    pub fn caret(&self, para: usize, ch: usize) -> Option<(u64, f64, f64, f64)> {
        let mut best: Option<(u64, f64, f64, f64)> = None;
        for f in &self.frames {
            for l in &f.lines {
                if l.para == para && ch >= l.start && ch <= l.end {
                    let x = l.carets.get(ch - l.start).copied().unwrap_or(0.0);
                    // At a line break the caret belongs to the start of the next line.
                    if ch == l.end && best.is_none() {
                        best = Some((f.node, x, l.top, l.bottom));
                        continue;
                    }
                    return Some((f.node, x, l.top, l.bottom));
                }
            }
        }
        best
    }
    /// The caret nearest to a point in frame `node`'s own coordinates.
    pub fn hit(&self, node: u64, p: Point) -> Option<(usize, usize)> {
        let f = self.frame(node)?;
        let line = f.lines.iter().min_by(|a, b| {
            let da = if p.y < a.top { a.top - p.y } else if p.y > a.bottom { p.y - a.bottom } else { 0.0 };
            let db = if p.y < b.top { b.top - p.y } else if p.y > b.bottom { p.y - b.bottom } else { 0.0 };
            da.partial_cmp(&db).unwrap().then((a.carets[0] - p.x).abs().partial_cmp(&(b.carets[0] - p.x).abs()).unwrap())
        })?;
        let mut best = (0usize, f64::MAX);
        for (i, &x) in line.carets.iter().enumerate() {
            let d = (x - p.x).abs();
            if d < best.1 {
                best = (i, d);
            }
        }
        Some((line.para, line.start + best.0))
    }
    /// Rectangles (per frame) covering a selection.
    pub fn selection_rects(&self, a: (usize, usize), b: (usize, usize)) -> Vec<(u64, Rect)> {
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        let mut out = vec![];
        for f in &self.frames {
            for l in &f.lines {
                let ls = (l.para, l.start);
                let le = (l.para, l.end);
                if le < s || ls > e {
                    continue;
                }
                let from = if s > ls { s.1 - l.start } else { 0 };
                let to = if e < le { e.1 - l.start } else { l.end - l.start };
                let x0 = l.carets.get(from).copied().unwrap_or(0.0);
                let mut x1 = l.carets.get(to).copied().unwrap_or(x0);
                if e > le {
                    x1 += 4.0;
                }
                if x1 > x0 {
                    out.push((f.node, Rect::new(x0, l.top, x1, l.bottom)));
                }
            }
        }
        out
    }
}

/// Per-character widths of a paragraph and the glyphs that draw it.
struct ShapedPara {
    /// Advance of each character (points), its glyphs.
    adv: Vec<f64>,
    glyphs: Vec<Vec<(LGlyphProto, f64)>>,
    size: Vec<f64>,
    ascent: Vec<f64>,
    descent: Vec<f64>,
    chars: Vec<char>,
    fmt_idx: Vec<usize>,
}

#[derive(Clone)]
struct LGlyphProto {
    font: Arc<FontData>,
    gid: u16,
    dx: f64,
    dy: f64,
    size: f64,
    color: crate::model::Rgba,
}

fn effective_size(f: &CharFmt) -> f64 {
    if f.position != 0 {
        f.size * 0.62
    } else {
        f.size
    }
}

fn shape_para(fonts: &FontDb, p: &Para) -> ShapedPara {
    let chars: Vec<char> = p.text.chars().collect();
    let n = chars.len();
    let mut sp = ShapedPara { adv: vec![0.0; n], glyphs: vec![vec![]; n], size: vec![12.0; n], ascent: vec![0.0; n], descent: vec![0.0; n], chars: chars.clone(), fmt_idx: vec![0; n] };
    let mut start = 0;
    for (ri, run) in p.runs.iter().enumerate() {
        let end = (start + run.len).min(n);
        if end <= start {
            start = end;
            continue;
        }
        let f = &run.fmt;
        let size = effective_size(f);
        let mut text: String = chars[start..end].iter().collect();
        if f.caps != Caps::Normal {
            let up: String = text.chars().map(|c| {
                let mut u = c.to_uppercase();
                let first = u.next().unwrap_or(c);
                if u.next().is_some() {
                    c
                } else {
                    first
                }
            }).collect();
            text = up;
        }
        let Some(font) = fonts.face(&f.family, &f.style) else {
            start = end;
            continue;
        };
        let shaped = font.shape(&text);
        let track = f.tracking / 1000.0 * size;
        let shift = f.baseline + if f.position > 0 { f.size * 0.33 } else if f.position < 0 { -f.size * 0.12 } else { 0.0 };
        for g in shaped.iter() {
            let ci = start + g.cluster.min(end - start - 1);
            let off_in_cluster: f64 = sp.glyphs[ci].iter().map(|(_, a)| *a).sum();
            sp.glyphs[ci].push((LGlyphProto { font: font.clone(), gid: g.gid, dx: g.dx * size + off_in_cluster, dy: -g.dy * size - shift, size, color: f.color }, g.adv * size));
            sp.adv[ci] += g.adv * size;
        }
        for ci in start..end {
            sp.adv[ci] += track;
            sp.size[ci] = f.size;
            sp.ascent[ci] = font.ascent * size;
            sp.descent[ci] = font.descent * size;
            sp.fmt_idx[ci] = ri;
        }
        start = end;
    }
    sp
}

/// The space text can use in a frame: columns of (x0, x1, top, bottom) in the frame's coordinates.
fn frame_columns(t: &TextData) -> Vec<(f64, f64, f64, f64)> {
    let inset = if t.kind == TextKind::Artistic { 0.0 } else { t.inset };
    let (x0, y0, x1, y1) = (inset, inset, (t.w - inset).max(inset + 1.0), (t.h - inset).max(inset + 1.0));
    if t.kind == TextKind::Artistic {
        return vec![(0.0, 1.0e6, 0.0, 1.0e6)];
    }
    let n = t.columns.max(1) as f64;
    let cw = ((x1 - x0) - t.gutter * (n - 1.0)) / n;
    (0..t.columns.max(1)).map(|i| {
        let cx = x0 + i as f64 * (cw + t.gutter);
        (cx, cx + cw.max(4.0), y0, y1)
    }).collect()
}

/// Rectangles other objects keep text away from, in frame `node`'s coordinates.
pub fn wrap_exclusions(doc: &Document, node: u64) -> Vec<Rect> {
    let Some(path) = doc.find(node) else { return vec![] };
    let page = &doc.page_list(path.master)[path.page];
    let Some(frame) = doc.node(&path) else { return vec![] };
    let Some(fx) = frame.xf() else { return vec![] };
    let inv = fx.inverse();
    let mut out = vec![];
    // Only objects above the frame in the layer stack push its text away (as Affinity does).
    let mut above = false;
    let mut visit = |n: &crate::model::Node| {
        if n.id == node {
            above = true;
            return;
        }
        if !above || !n.visible || n.wrap == WrapMode::None {
            return;
        }
        if let Some(b) = n.page_bounds() {
            let b = b.inflate(n.wrap_offset, n.wrap_offset);
            let mut r = inv.transform_rect_bbox(b);
            if n.wrap == WrapMode::Jump {
                r.x0 = -1.0e6;
                r.x1 = 1.0e6;
            }
            out.push(r);
        }
    };
    for l in &page.layers {
        l.walk(&mut visit);
    }
    out
}

/// Free spans of [x0,x1] on the band y0..y1 once the exclusions are taken out.
fn free_spans(x0: f64, x1: f64, y0: f64, y1: f64, ex: &[Rect]) -> Vec<(f64, f64)> {
    let mut spans = vec![(x0, x1)];
    for r in ex {
        if r.y1 <= y0 || r.y0 >= y1 || r.x1 <= x0 || r.x0 >= x1 {
            continue;
        }
        let mut next = vec![];
        for (a, b) in spans {
            if r.x1 <= a || r.x0 >= b {
                next.push((a, b));
                continue;
            }
            if r.x0 > a {
                next.push((a, r.x0));
            }
            if r.x1 < b {
                next.push((r.x1, b));
            }
        }
        spans = next;
    }
    spans
}

fn is_break_after(c: char) -> bool {
    c == ' ' || c == '-' || c == '\u{2014}' || c == '\u{2013}' || c == '/' || c == '\t'
}

/// Sets `story` into its frames.
pub fn layout_story(doc: &Document, fonts: &FontDb, story: &Story) -> StoryLayout {
    let mut out = StoryLayout { story: story.id, frames: vec![], overset: false };
    let frames: Vec<(u64, TextData)> = story
        .frames
        .iter()
        .filter_map(|id| match doc.get(*id).map(|n| &n.kind) {
            Some(Kind::Text(t)) => Some((*id, t.clone())),
            _ => None,
        })
        .collect();
    if frames.is_empty() {
        return out;
    }
    let shaped: Vec<ShapedPara> = story.paras.iter().map(|p| shape_para(fonts, p)).collect();
    let mut fi = 0usize;
    let mut col = 0usize;
    let mut cols = frame_columns(&frames[0].1);
    let mut excl = if frames[0].1.kind == TextKind::Frame { wrap_exclusions(doc, frames[0].0) } else { vec![] };
    let mut cur = FrameLayout { node: frames[0].0, ..Default::default() };
    let mut y = cols[0].2;
    let mut first_in_col = true;
    let mut col_lines_start = 0usize;
    let mut col_glyphs_start = 0usize;
    let mut col_decos_start = 0usize;
    let mut number = 0u32;
    let artistic = frames[0].1.kind == TextKind::Artistic;
    let mut max_w: f64 = 0.0;

    // Moves to the next column or frame; false when there is none left (overset).
    macro_rules! next_column {
        () => {{
            finish_column(&mut cur, (col_lines_start, col_glyphs_start, col_decos_start), cols[col], frames[fi].1.valign);
            col += 1;
            if col >= cols.len() {
                out.frames.push(std::mem::take(&mut cur));
                fi += 1;
                if fi >= frames.len() {
                    false
                } else {
                    cols = frame_columns(&frames[fi].1);
                    excl = wrap_exclusions(doc, frames[fi].0);
                    cur = FrameLayout { node: frames[fi].0, ..Default::default() };
                    col = 0;
                    y = cols[0].2;
                    first_in_col = true;
                    col_lines_start = 0;
                    col_glyphs_start = 0;
                    col_decos_start = 0;
                    true
                }
            } else {
                y = cols[col].2;
                first_in_col = true;
                col_lines_start = cur.lines.len();
                col_glyphs_start = cur.glyphs.len();
                col_decos_start = cur.decos.len();
                true
            }
        }};
    }

    'paras: for (pi, para) in story.paras.iter().enumerate() {
        let sp = &shaped[pi];
        let pf = &para.fmt;
        let n = sp.chars.len();
        if pf.list == ListKind::Number {
            number += 1;
        } else {
            number = 0;
        }
        if !first_in_col {
            y += pf.space_before;
        }
        let base_size = para.runs.first().map(|r| r.fmt.size).unwrap_or(12.0);
        let line_h_for = |sz: f64| match pf.leading {
            crate::model::Leading::Auto(pct) => sz * pct / 100.0,
            crate::model::Leading::Fixed(v) => v,
        };
        // Drop cap: the first characters set large, the first lines indented beside them.
        let drop_n = if pf.drop_lines >= 2 && pf.drop_chars > 0 && n > 0 { (pf.drop_chars as usize).min(n) } else { 0 };
        let mut drop_w = 0.0;
        let mut drop_lines_left = 0u32;
        let drop_scale = if drop_n > 0 {
            let lh = line_h_for(base_size);
            let cap_px = lh * (pf.drop_lines as f64 - 1.0) + base_size * 0.72;
            let font_cap = sp.glyphs[0].first().map(|(g, _)| g.font.cap).unwrap_or(0.7);
            (cap_px / (font_cap * base_size)).max(1.0)
        } else {
            1.0
        };
        if drop_n > 0 {
            drop_w = (0..drop_n).map(|i| sp.adv[i] * drop_scale).sum::<f64>() + base_size * 0.25;
            drop_lines_left = pf.drop_lines;
        }
        // The list marker.
        let marker: Option<String> = match pf.list {
            ListKind::None => None,
            ListKind::Bullet => Some("•".into()),
            ListKind::Number => Some(format!("{number}.")),
        };
        let marker_w = if marker.is_some() { base_size * 1.4 } else { 0.0 };

        let mut i = 0usize; // next character to set
        let mut first_line = true;
        let mut drop_top = 0.0;
        loop {
            // Characters of this line.
            let indent_l = pf.left_indent + marker_w + if first_line { pf.first_indent } else { 0.0 } + if drop_lines_left > 0 { drop_w } else { 0.0 };
            let line_size = if n == 0 { base_size } else { (i..n).take(64).map(|k| sp.size[k]).fold(0.0, f64::max).max(1.0) };
            let lh = line_h_for(line_size).max(1.0);
            let (cx0, cx1, _ctop, cbottom) = cols[col];
            // Find a span on this band.
            let band_top = y;
            let band_bottom = y + lh;
            if !artistic && band_bottom > cbottom + 0.01 && !(first_in_col && cur.lines.len() == col_lines_start) {
                if !next_column!() {
                    out.overset = true;
                    break 'paras;
                }
                continue;
            }
            let spans = if artistic { vec![(cx0, cx1)] } else { free_spans(cx0 + indent_l, cx1 - pf.right_indent, band_top, band_bottom, &excl) };
            let span = spans.iter().copied().find(|(a, b)| b - a >= 24.0_f64.min(cx1 - cx0 - indent_l));
            let Some((sx0, sx1)) = span else {
                // Nothing fits beside the wrapped object: move down a line.
                y += lh;
                if !artistic && y > cbottom {
                    if !next_column!() {
                        out.overset = true;
                        break 'paras;
                    }
                }
                continue;
            };
            let avail = (sx1 - sx0).max(1.0);
            // Greedy fill.
            let start = i;
            let mut w = 0.0;
            let mut last_break: Option<usize> = None;
            let mut j = i;
            let mut forced = false;
            while j < n {
                let c = sp.chars[j];
                if c == '\u{2028}' {
                    j += 1;
                    forced = true;
                    break;
                }
                let cw = if j < drop_n { 0.0 } else { sp.adv[j] };
                if !artistic && w + cw > avail && c != ' ' {
                    break;
                }
                w += cw;
                if is_break_after(c) {
                    last_break = Some(j + 1);
                }
                j += 1;
            }
            let end = if j >= n || forced || artistic {
                j
            } else if let Some(b) = last_break.filter(|&b| b > start) {
                b
            } else if j > start {
                j
            } else {
                start + 1
            };
            i = end;
            let is_last = i >= n;
            // Width without trailing spaces.
            let mut trail = end;
            while trail > start && sp.chars[trail - 1] == ' ' {
                trail -= 1;
            }
            let content_w: f64 = (start..trail).map(|k| if k < drop_n { 0.0 } else { sp.adv[k] }).sum();
            let spaces = (start..trail).filter(|&k| sp.chars[k] == ' ').count();
            let (mut x, extra) = match pf.align {
                Align::Left => (sx0, 0.0),
                Align::Center => (sx0 + (avail - content_w) / 2.0, 0.0),
                Align::Right => (sx1 - content_w, 0.0),
                Align::Justify | Align::JustifyAll => {
                    let justify = (!is_last || pf.align == Align::JustifyAll) && !forced && spaces > 0;
                    (sx0, if justify { (avail - content_w) / spaces as f64 } else { 0.0 })
                }
            };
            if artistic {
                x = sx0 + match pf.align {
                    Align::Center => -content_w / 2.0,
                    Align::Right => -content_w,
                    _ => 0.0,
                };
            }
            let asc = if n == 0 { line_size * 0.8 } else { (start..end.max(start + 1).min(n)).map(|k| if k < drop_n { 0.0 } else { sp.ascent[k] }).fold(0.0, f64::max).max(line_size * 0.7) };
            let desc = if n == 0 { line_size * 0.2 } else { (start..end.max(start + 1).min(n)).map(|k| sp.descent[k]).fold(0.0, f64::max) };
            let baseline = if first_in_col && cur.lines.len() == col_lines_start { y + asc } else { y + lh - desc.min(lh * 0.3) };
            let top = baseline - asc;
            let bottom = baseline + desc;
            let mut carets = Vec::with_capacity(end - start + 1);
            let mut pen = x;
            for k in start..end {
                carets.push(pen);
                if k < drop_n {
                    continue;
                }
                let c = sp.chars[k];
                for (g, _) in &sp.glyphs[k] {
                    if c == ' ' || c == '\t' || c == '\u{2028}' {
                        continue;
                    }
                    cur.glyphs.push(LGlyph { font: g.font.clone(), gid: g.gid, x: pen + g.dx, y: baseline + g.dy, size: g.size, color: g.color });
                }
                let mut a = sp.adv[k];
                if c == ' ' && k < trail {
                    a += extra;
                }
                // Underline and strike-through.
                let f = &para.runs[sp.fmt_idx[k]].fmt;
                if (f.underline || f.strike) && c != '\u{2028}' {
                    let font = sp.glyphs[k].first().map(|(g, _)| g.font.clone());
                    if let Some(font) = font {
                        let size = effective_size(f);
                        if f.underline {
                            cur.decos.push(Deco { x0: pen, x1: pen + a, y: baseline + font.underline_pos * size, thick: (font.underline_thick * size).max(0.5), color: f.color });
                        }
                        if f.strike {
                            cur.decos.push(Deco { x0: pen, x1: pen + a, y: baseline - font.cap * size * 0.45, thick: (font.underline_thick * size).max(0.5), color: f.color });
                        }
                    }
                }
                pen += a;
            }
            carets.push(pen);
            // Drop cap glyphs at the first line.
            if first_line && drop_n > 0 {
                drop_top = top;
                let mut dx = sx0 - drop_w;
                let cap_base = baseline + line_h_for(base_size) * (pf.drop_lines as f64 - 1.0);
                for k in 0..drop_n {
                    for (g, _) in &sp.glyphs[k] {
                        cur.glyphs.push(LGlyph { font: g.font.clone(), gid: g.gid, x: dx + g.dx * drop_scale, y: cap_base, size: g.size * drop_scale, color: g.color });
                    }
                    if let Some(c) = carets.get_mut(k) {
                        *c = dx;
                    }
                    dx += sp.adv[k] * drop_scale;
                }
                let _ = drop_top;
            }
            // List marker.
            if first_line {
                if let Some(m) = &marker {
                    let f = para.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
                    if let Some(font) = fonts.face(&f.family, &f.style) {
                        let mx = sx0 - marker_w;
                        let mut pen = mx;
                        for g in font.shape(m).iter() {
                            cur.glyphs.push(LGlyph { font: font.clone(), gid: g.gid, x: pen + g.dx * f.size, y: baseline, size: f.size, color: f.color });
                            pen += g.adv * f.size;
                        }
                    }
                }
            }
            max_w = max_w.max(pen - x.min(sx0));
            cur.lines.push(LLine { para: pi, start, end, baseline, top, bottom, carets });
            first_in_col = false;
            first_line = false;
            if drop_lines_left > 0 {
                drop_lines_left -= 1;
            }
            y = baseline + desc.min(lh * 0.3).max(0.0);
            y = y.max(top + lh);
            if is_last {
                break;
            }
        }
        y += pf.space_after;
    }
    if !out.overset {
        finish_column(&mut cur, (col_lines_start, col_glyphs_start, col_decos_start), cols[col.min(cols.len() - 1)], frames[fi.min(frames.len() - 1)].1.valign);
        let used_h = cur.lines.last().map(|l| l.bottom).unwrap_or(0.0);
        cur.natural = (max_w, used_h);
        out.frames.push(cur);
        // Frames the story didn't reach stay empty.
        for (id, _) in frames.iter().skip(fi + 1) {
            out.frames.push(FrameLayout { node: *id, ..Default::default() });
        }
    }
    out
}

/// Vertical alignment of the lines set in one column (lines, glyphs and decorations from `from`).
fn finish_column(cur: &mut FrameLayout, from: (usize, usize, usize), col: (f64, f64, f64, f64), va: VAlign) {
    let (lf, gf, df) = from;
    if va == VAlign::Top || lf >= cur.lines.len() {
        return;
    }
    let used = cur.lines.last().map(|l| l.bottom).unwrap_or(col.2) - col.2;
    let free = (col.3 - col.2) - used;
    if free <= 0.0 {
        return;
    }
    let dy = if va == VAlign::Center { free / 2.0 } else { free };
    for l in &mut cur.lines[lf..] {
        l.baseline += dy;
        l.top += dy;
        l.bottom += dy;
    }
    for g in &mut cur.glyphs[gf..] {
        g.y += dy;
    }
    for d in &mut cur.decos[df..] {
        d.y += dy;
    }
}

/// Frame-local transform of a glyph: position, size, then the frame's transform.
pub fn glyph_affine(frame: Affine, g: &LGlyph) -> Affine {
    frame * Affine::translate((g.x, g.y)) * Affine::scale(g.size)
}
