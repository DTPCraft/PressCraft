//! The colour profiles (ICC) installed on this computer: macOS's ColorSync folders and Adobe's,
//! Windows' colour folder, Linux's. Each one's header says its colour space (CMYK, RGB, grey)
//! and what it is for (a printing condition, a screen...), and its description tag gives its
//! name. A CMYK document chooses one as the printing condition it is made for (at creation and in
//! its setup): it travels with the document and goes into the PDFs it makes (their output
//! intent), which is how print shops know what the colours were meant for.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Cmyk,
    Rgb,
    Gray,
    Other,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub path: PathBuf,
    pub space: Space,
    /// A printing condition (output class), not a screen's or a scanner's.
    pub output: bool,
}

/// Where each system keeps colour profiles.
fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        v.extend(["/System/Library/ColorSync/Profiles", "/Library/ColorSync/Profiles", "/Library/Application Support/Adobe/Color/Profiles", "/Library/Application Support/Adobe/Color/Profiles/Recommended"].map(PathBuf::from));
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
        _ => Space::Other,
    };
    let output = b.get(12..16)? == b"prtr";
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
    Some(Profile { name, path: path.to_path_buf(), space, output })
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

/// A profile's bytes, to carry in a PDF (none when it can't be read or isn't CMYK).
pub fn cmyk_bytes(name: &str) -> Option<Vec<u8>> {
    let p = find(name)?;
    if p.space != Space::Cmyk {
        return None;
    }
    std::fs::read(&p.path).ok()
}

/// The CMYK printing conditions installed, the usual ones first (FOGRA, SWOP, GRACoL, Japan...).
pub fn cmyk() -> Vec<&'static Profile> {
    let mut v: Vec<&Profile> = installed().iter().filter(|p| p.space == Space::Cmyk).collect();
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

/// A profile by its name.
pub fn find(name: &str) -> Option<&'static Profile> {
    installed().iter().find(|p| p.name == name)
}

/// The profile a new CMYK document starts with: the first of the usual ones.
pub fn default_cmyk() -> Option<String> {
    cmyk().first().map(|p| p.name.clone())
}
