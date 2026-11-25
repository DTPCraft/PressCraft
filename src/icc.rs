//! Colour profiles (ICC) for each colour mode, Affinity's way: the ones built into PressCraft
//! (sRGB, Display P3, Adobe RGB, ProPhoto, Rec. 2020; linear and HDR spaces; grey gammas;
//! CIE L*a*b*) and the ones installed on this computer (macOS's ColorSync folders and Adobe's,
//! Windows' colour folder, Linux's). Each one's header says its colour space (CMYK, RGB, grey,
//! Lab) and what it is for; its description tag gives its name. A document chooses one for its
//! mode (at creation and in its setup): colours show through it on screen and in what it
//! exports, and its PDFs carry it as their output intent.

use crate::model::ColorMode;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Cmyk,
    Rgb,
    Gray,
    Lab,
    Other,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub path: PathBuf,
    pub space: Space,
    /// A printing condition (output class), not a screen's or a scanner's.
    pub output: bool,
    /// Its class can describe a document's colours (not an abstract effect, a device link or a
    /// named-colour list).
    pub usable: bool,
}

/// Where each system keeps colour profiles.
fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        v.extend(["/System/Library/ColorSync/Profiles", "/Library/ColorSync/Profiles", "/Library/Application Support/Adobe/Color/Profiles"].map(PathBuf::from));
        if let Some(h) = &home {
            v.push(h.join("Library/ColorSync/Profiles"));
        }
    } else if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        v.push(root.join("System32\\spool\\drivers\\color"));
    } else {
        v.extend(["/usr/share/color/icc", "/usr/local/share/color/icc", "/var/lib/color/icc"].map(PathBuf::from));
        if let Some(h) = &home {
            v.push(h.join(".local/share/icc"));
            v.push(h.join(".color/icc"));
        }
    }
    v
}

fn be32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// A profile's space, class and name, from its header and its description tag.
pub fn read(path: &Path) -> Option<Profile> {
    let b = std::fs::read(path).ok()?;
    if b.len() < 132 || b.get(36..40)? != b"acsp" {
        return None;
    }
    let space = match b.get(16..20)? {
        b"CMYK" => Space::Cmyk,
        b"RGB " => Space::Rgb,
        b"GRAY" => Space::Gray,
        b"Lab " => Space::Lab,
        _ => Space::Other,
    };
    let class = b.get(12..16)?;
    let output = class == b"prtr";
    let usable = matches!(class, b"prtr" | b"mntr" | b"scnr" | b"spac");
    let count = be32(&b, 128)? as usize;
    let mut name = None;
    for i in 0..count.min(200) {
        let e = 132 + i * 12;
        if b.get(e..e + 4)? != b"desc" {
            continue;
        }
        let (off, size) = (be32(&b, e + 4)? as usize, be32(&b, e + 8)? as usize);
        let tag = b.get(off..off.checked_add(size)?)?;
        name = match tag.get(0..4)? {
            // ICC 2: an ASCII string after its length.
            b"desc" => {
                let n = be32(tag, 8)? as usize;
                tag.get(12..12 + n.saturating_sub(1)).map(|s| String::from_utf8_lossy(s).trim().to_string())
            }
            // ICC 4: the first of its translations, in UTF-16.
            b"mluc" => {
                let (len, at) = (be32(tag, 20)? as usize, be32(tag, 24)? as usize);
                let s = tag.get(at..at + len)?;
                let units: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                Some(String::from_utf16_lossy(&units).trim().to_string())
            }
            _ => None,
        };
        break;
    }
    let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    Some(Profile { name, path: path.to_path_buf(), space, output, usable })
}

/// The profiles in a folder and the folders inside it (Recommended, Profiles...), two levels down.
fn scan(dir: &Path, depth: u32, v: &mut Vec<Profile>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if depth < 2 {
                scan(&p, depth + 1, v);
            }
            continue;
        }
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if (ext == "icc" || ext == "icm") && !v.iter().any(|x| x.path == p) {
            if let Some(pr) = read(&p) {
                if !v.iter().any(|x| x.name == pr.name) {
                    v.push(pr);
                }
            }
        }
    }
}

/// Every profile installed (read once), sorted by name, one per name.
pub fn installed() -> &'static [Profile] {
    static ALL: OnceLock<Vec<Profile>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v: Vec<Profile> = vec![];
        for dir in folders() {
            scan(&dir, 0, &mut v);
        }
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        v
    })
}

/// The CMYK printing conditions installed, the usual ones first (FOGRA, SWOP, GRACoL, Japan...).
pub fn cmyk() -> Vec<&'static Profile> {
    let mut v: Vec<&Profile> = installed().iter().filter(|p| p.space == Space::Cmyk && p.usable).collect();
    let rank = |p: &Profile| {
        let n = p.name.to_lowercase().replace(' ', "");
        if n.contains("fogra39") {
            0
        } else if n.contains("fogra51") || n.contains("psocoatedv3") {
            1
        } else if n.contains("gracol") || n.contains("swop") {
            2
        } else if n.contains("genericcmyk") || n.contains("fogra") {
            3
        } else {
            4
        }
    };
    v.sort_by_key(|p| (rank(p), p.name.to_lowercase()));
    v
}

/// A profile installed on the computer, by its name.
pub fn find(name: &str) -> Option<&'static Profile> {
    installed().iter().find(|p| p.name == name)
}

/// The profile a new CMYK document starts with: the first of the usual ones.
pub fn default_cmyk() -> Option<String> {
    cmyk().first().map(|p| p.name.clone())
}

// ---------------------------------------------------------------------------------------------
// Built-in profiles and the choices of each mode

pub const SRGB: &str = "sRGB IEC61966-2.1";
pub const SRGB_LINEAR: &str = "sRGB IEC61966-2.1 (lineal)";
pub const LAB_D50: &str = "CIE L*a*b* D50";
pub const GRAY_22: &str = "Gris gamma 2.2";

/// PressCraft's own profiles, for every computer: (name, the mode they serve).
const BUILTIN: [(&str, ColorMode); 15] = [
    (SRGB, ColorMode::Rgb),
    ("Display P3", ColorMode::Rgb),
    ("Adobe RGB (1998)", ColorMode::Rgb),
    ("ProPhoto RGB", ColorMode::Rgb),
    ("Rec. ITU-R BT.2020", ColorMode::Rgb),
    (SRGB_LINEAR, ColorMode::Hdr),
    ("ACEScg (lineal)", ColorMode::Hdr),
    ("ACES 2065-1 (lineal)", ColorMode::Hdr),
    ("Rec. 2020 PQ (HDR10)", ColorMode::Hdr),
    ("Rec. 2020 HLG", ColorMode::Hdr),
    ("Display P3 PQ", ColorMode::Hdr),
    (GRAY_22, ColorMode::Gray),
    ("Gris gamma 1.8", ColorMode::Gray),
    ("Gris lineal", ColorMode::Gray),
    (LAB_D50, ColorMode::Lab),
];

/// Whether `name` is one of PressCraft's own profiles.
pub fn is_builtin(name: &str) -> bool {
    BUILTIN.iter().any(|(n, _)| *n == name)
}

fn linear(mut p: moxcms::ColorProfile) -> moxcms::ColorProfile {
    let one = moxcms::ToneReprCurve::Parametric(vec![1.0]);
    p.red_trc = Some(one.clone());
    p.green_trc = Some(one.clone());
    p.blue_trc = Some(one.clone());
    p.gray_trc = Some(one);
    p
}

fn builtin(name: &str) -> Option<moxcms::ColorProfile> {
    use moxcms::ColorProfile as P;
    Some(match name {
        SRGB => P::new_srgb(),
        "Display P3" => P::new_display_p3(),
        "Adobe RGB (1998)" => P::new_adobe_rgb(),
        "ProPhoto RGB" => P::new_pro_photo_rgb(),
        "Rec. ITU-R BT.2020" => P::new_bt2020(),
        SRGB_LINEAR => linear(P::new_srgb()),
        "ACEScg (lineal)" => P::new_aces_cg_linear(),
        "ACES 2065-1 (lineal)" => P::new_aces_aces_2065_1_linear(),
        "Rec. 2020 PQ (HDR10)" => P::new_bt2020_pq(),
        "Rec. 2020 HLG" => P::new_bt2020_hlg(),
        "Display P3 PQ" => P::new_display_p3_pq(),
        GRAY_22 => P::new_gray_with_gamma(2.2),
        "Gris gamma 1.8" => P::new_gray_with_gamma(1.8),
        "Gris lineal" => P::new_gray_with_gamma(1.0),
        LAB_D50 => P::new_lab(),
        _ => return None,
    })
}

/// The space a mode's colours are in.
pub fn space_of(mode: ColorMode) -> Space {
    match mode {
        ColorMode::Rgb | ColorMode::Hdr => Space::Rgb,
        ColorMode::Cmyk => Space::Cmyk,
        ColorMode::Gray => Space::Gray,
        ColorMode::Lab => Space::Lab,
    }
}

/// The profiles a mode can use: PressCraft's own first, then the ones installed on the computer
/// in that colour space (an HDR document lists every RGB profile, its linear ones first).
pub fn choices(mode: ColorMode) -> Vec<String> {
    let mut v: Vec<String> = BUILTIN.iter().filter(|(_, m)| *m == mode).map(|(n, _)| n.to_string()).collect();
    if mode == ColorMode::Cmyk {
        v.extend(cmyk().into_iter().map(|p| p.name.clone()));
        return v;
    }
    let space = space_of(mode);
    let mut more: Vec<&Profile> = installed().iter().filter(|p| p.space == space && p.usable && !is_builtin(&p.name)).collect();
    if mode == ColorMode::Hdr {
        more.sort_by_key(|p| (!p.name.to_lowercase().contains("linear") && !p.name.to_lowercase().contains("lineal"), p.name.to_lowercase()));
    }
    v.extend(more.into_iter().map(|p| p.name.clone()));
    v
}

/// The profile a new document of `mode` starts with.
pub fn default_for(mode: ColorMode) -> Option<String> {
    match mode {
        ColorMode::Rgb => Some(SRGB.into()),
        ColorMode::Cmyk => default_cmyk(),
        ColorMode::Gray => Some(GRAY_22.into()),
        ColorMode::Lab => Some(LAB_D50.into()),
        ColorMode::Hdr => Some(SRGB_LINEAR.into()),
    }
}

/// Whether `name` suits `mode` (a CMYK profile for a CMYK document...).
pub fn suits(name: &str, mode: ColorMode) -> bool {
    choices(mode).iter().any(|n| n == name)
}

thread_local! {
    static LOADED: RefCell<HashMap<String, Option<Arc<moxcms::ColorProfile>>>> = RefCell::new(HashMap::new());
}

/// A profile ready to convert colours with: built in, or read from the computer.
pub fn load(name: &str) -> Option<Arc<moxcms::ColorProfile>> {
    if let Some(p) = LOADED.with(|l| l.borrow().get(name).cloned()) {
        return p;
    }
    let p = builtin(name).or_else(|| {
        let f = find(name)?;
        let bytes = std::fs::read(&f.path).ok()?;
        moxcms::ColorProfile::new_from_slice(&bytes).ok()
    });
    let p = p.map(Arc::new);
    LOADED.with(|l| l.borrow_mut().insert(name.to_string(), p.clone()));
    p
}

/// A profile's bytes, to carry in a PDF: the installed file, or PressCraft's own written out.
pub fn bytes(name: &str) -> Option<Vec<u8>> {
    if let Some(p) = builtin(name) {
        return p.encode().ok();
    }
    std::fs::read(&find(name)?.path).ok()
}

/// The number of colour channels of a profile's space (for a PDF's output intent).
pub fn channels(name: &str) -> Option<u8> {
    if let Some((_, m)) = BUILTIN.iter().find(|(n, _)| *n == name) {
        return Some(match m {
            ColorMode::Gray => 1,
            ColorMode::Cmyk => 4,
            _ => 3,
        });
    }
    match find(name)?.space {
        Space::Cmyk => Some(4),
        Space::Gray => Some(1),
        Space::Rgb | Space::Lab => Some(3),
        Space::Other => None,
    }
}
