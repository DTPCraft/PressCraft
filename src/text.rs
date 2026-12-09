//! Type: the fonts installed on this computer (found by reading only each file's name and OS/2
//! tables, and watched for fonts turned on or off), shaping with OpenType features (harfrust, a
//! HarfBuzz port), the fallback fonts for characters a font lacks, and font samples. Setting
//! stories into frames is compose.rs.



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

/// A sans-serif family this system has, for labels, codes' text and graphs' numbers: the
/// interface's own when present, else the system's (Roboto, Noto Sans... on Android).
pub fn sans_family(fonts: &FontDb) -> String {
    const SANS: [&str; 9] = [DEFAULT_FAMILY, "Helvetica", "Arial", "Roboto", "Noto Sans", "Google Sans", "Droid Sans", "DejaVu Sans", "Liberation Sans"];
    SANS.iter().find(|f| fonts.has_family(f)).map(|f| f.to_string()).unwrap_or_else(|| DEFAULT_FAMILY.to_string())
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
    } else if cfg!(target_os = "android") {
        // Android's own fonts (Roboto, Noto: serif, sans, maths and symbols), and the ones a
        // maker or the person added.
        v.push(PathBuf::from("/system/fonts"));
        v.push(PathBuf::from("/product/fonts"));
        v.push(PathBuf::from("/system_ext/fonts"));
        v.push(PathBuf::from("/data/fonts/files"));
    } else if cfg!(target_os = "ios") {
        v.push(PathBuf::from("/System/Library/Fonts"));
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

/// A quick fingerprint of the fonts installed: every font file's path, size and time in the font
/// folders (a font turned on or off changes it).
pub fn fonts_fingerprint() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut stack: Vec<(PathBuf, u32)> = font_dirs().into_iter().map(|d| (d, 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if depth < 4 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            p.hash(&mut h);
            m.len().hash(&mut h);
            m.modified().ok().hash(&mut h);
        }
    }
    h.finish()
}

/// Watches the font folders for the app's life, as design apps listen for font changes: when a
/// font is added, removed or changed (a font manager such as FontCraft turning one on in
/// ~/Library/Fonts/FontCraft), the new list is sent, so the font field lists it at once.
pub fn watch_fonts(tx: std::sync::mpsc::Sender<Vec<FaceInfo>>) {
    std::thread::spawn(move || {
        let mut last = fonts_fingerprint();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let now = fonts_fingerprint();
            if now != last {
                last = now;
                if tx.send(scan_system()).is_err() {
                    break;
                }
            }
        }
    });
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
    /// The height of its lowercase x (em units).
    pub xheight: f64,
    /// The OpenType features its glyph substitutions offer (liga, smcp, ss01...).
    pub feature_tags: Vec<[u8; 4]>,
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
        let xheight = face.x_height().map(|c| c as f64 / upem).unwrap_or(cap * 0.68);
        let (underline_pos, underline_thick) = face.underline_metrics().map(|m| (-(m.position as f64) / upem, m.thickness as f64 / upem)).unwrap_or((0.1, 0.05));
        let mut feature_tags: Vec<[u8; 4]> = vec![];
        if let Some(gsub) = face.tables().gsub {
            for f in gsub.features {
                let t = f.tag.to_bytes();
                if !feature_tags.contains(&t) {
                    feature_tags.push(t);
                }
            }
        }
        // A font the shaper can't read is shaped glyph by glyph instead (never a closed app).
        let shaper = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| harfrust::FontRef::from_index(&bytes, index).ok().map(|f| harfrust::ShaperData::new(&f)))).ok().flatten();
        Some(FontData { id, bytes: bytes.clone(), index, upem, ascent, descent, cap, underline_pos, underline_thick, xheight, feature_tags, shaper, glyphs: RefCell::new(HashMap::new()), shaped: RefCell::new(HashMap::new()) })
    }

    /// Whether the font offers an OpenType feature (`b"smcp"`, `b"ss01"`...).
    pub fn has_feature(&self, tag: &[u8; 4]) -> bool {
        self.feature_tags.iter().any(|t| t == tag)
    }

    /// Glyphs for `text` in em units, with the character each one belongs to.
    pub fn shape(&self, text: &str) -> Arc<Vec<ShapedGlyph>> {
        self.shape_with(text, &[])
    }

    /// The same with OpenType features turned on (value 1) or off (0): ligatures, small caps,
    /// figures, stylistic sets, kerning...
    pub fn shape_with(&self, text: &str, feats: &[([u8; 4], u32)]) -> Arc<Vec<ShapedGlyph>> {
        let key = if feats.is_empty() {
            text.to_string()
        } else {
            let mut k: String = feats.iter().map(|(t, v)| format!("{}{v}", String::from_utf8_lossy(t))).collect();
            k.push('\u{1}');
            k.push_str(text);
            k
        };
        if let Some(v) = self.shaped.borrow().get(&key) {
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
                let features: Vec<harfrust::Feature> = feats.iter().map(|(t, v)| harfrust::Feature::new(harfrust::Tag::new(t), *v, ..)).collect();
                let gb = shaper.shape(buf, harfrust::ShapeOptions::new().features(&features));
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
        cache.insert(key, v.clone());
        v
    }

    /// Whether the font has a glyph for `c`.
    pub fn has_char(&self, c: char) -> bool {
        ttf_parser::Face::parse(&self.bytes, self.index).ok().and_then(|f| f.glyph_index(c)).is_some_and(|g| g.0 != 0)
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
    /// The font found for characters the font in use lacks (family, style).
    fallbacks: RefCell<HashMap<char, Option<(String, String)>>>,
    next_id: RefCell<usize>,
    pub ready: bool,
}

impl FontDb {
    pub fn new() -> FontDb {
        FontDb { families: BTreeMap::new(), loaded: RefCell::new(HashMap::new()), files: RefCell::new(HashMap::new()), resolved: RefCell::new(HashMap::new()), fallbacks: RefCell::new(HashMap::new()), next_id: RefCell::new(1), ready: false }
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
        self.fallbacks.borrow_mut().clear();
    }

    /// Every family's name.
    pub fn family_names(&self) -> Vec<String> {
        self.families.keys().cloned().collect()
    }

    /// A font that has `c` when the one in use doesn't (a glyph pasted from a symbol font, a
    /// character of another script): the system's usual fallbacks, in order. Remembered per
    /// character.
    pub fn fallback_for(&self, c: char) -> Option<Arc<FontData>> {
        const CANDIDATES: [&str; 24] = [
            "Helvetica Neue",
            "Helvetica",
            "Arial",
            "Apple Symbols",
            "Arial Unicode MS",
            "Menlo",
            "Segoe UI",
            "Segoe UI Symbol",
            "Segoe UI Historic",
            "Noto Sans",
            "Noto Sans Symbols",
            "Noto Sans Symbols 2",
            "DejaVu Sans",
            "STIX Two Math",
            "Zapf Dingbats",
            "Wingdings",
            "Hiragino Sans",
            "PingFang SC",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
            "Apple SD Gothic Neo",
            "Geeza Pro",
            "Kohinoor Devanagari",
            "Nirmala UI",
        ];
        if let Some(hit) = self.fallbacks.borrow().get(&c) {
            return hit.as_ref().and_then(|(f, s)| self.face(f, s));
        }
        let mut found = None;
        for fam in CANDIDATES {
            if !self.families.contains_key(fam) {
                continue;
            }
            let style = self.styles(fam).into_iter().find(|s| matches!(s.as_str(), "Regular" | "Roman" | "Book" | "Normal")).or_else(|| self.styles(fam).into_iter().next()).unwrap_or_else(|| "Regular".into());
            if let Some(f) = self.face(fam, &style) {
                if f.has_char(c) {
                    found = Some((fam.to_string(), style));
                    break;
                }
            }
        }
        self.fallbacks.borrow_mut().insert(c, found.clone());
        found.and_then(|(f, s)| self.face(&f, &s))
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
// Composition: setting stories into frames lives in compose.rs.

pub use crate::compose::{glyph_affine, layout_story, FrameLayout, StoryLayout};
