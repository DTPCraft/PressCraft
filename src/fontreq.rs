//! Fonts a document uses that aren't on this computer, asked of the system the way apps compatible
//! with RightFont do: on macOS CoreText passes the request (`CTFontManagerRequestFonts`) to the font
//! manager listening for them (FontCraft registers a font-request source, as RightFont does), which
//! shows its Missing Fonts window and turns them on; PressCraft's font watcher (text.rs
//! `watch_fonts`) then sees them and the text is set in them at once.

use crate::model::*;
use std::collections::BTreeSet;

/// Every family a document's text, styles, tables, charts, diagrams, codes, formulas and
/// dimensions are set in.
pub fn doc_families(doc: &Document) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut add = |f: &str| {
        let f = f.trim();
        if !f.is_empty() {
            out.insert(f.to_string());
        }
    };
    for s in &doc.stories {
        for p in &s.paras {
            for r in &p.runs {
                add(&r.fmt.family);
            }
        }
    }
    for s in &doc.para_styles {
        add(&s.char.family);
    }
    for s in &doc.char_styles {
        if let Some(f) = &s.family {
            add(f);
        }
    }
    for page in doc.pages.iter().chain(doc.masters.iter()) {
        for l in &page.layers {
            l.walk(&mut |n| {
                if let Kind::Shape(s) = &n.kind {
                    match &s.geom {
                        Geom::Table(t) => add(&t.family),
                        Geom::Math(f) => add(&f.family),
                        Geom::Dim(d) => add(&d.family),
                        Geom::Diagram(d) => add(&d.font),
                        Geom::Chart(c) => add(&c.font),
                        _ => {}
                    }
                }
            });
        }
    }
    out
}

/// The families a document uses that this computer doesn't have.
pub fn missing(doc: &Document, fonts: &crate::text::FontDb) -> Vec<String> {
    doc_families(doc).into_iter().filter(|f| !fonts.has_family(f)).collect()
}

/// Asks the system for these families (a font manager such as FontCraft answers).
pub fn request(families: &[String]) {
    #[cfg(target_os = "macos")]
    mac::request(families);
    #[cfg(not(target_os = "macos"))]
    let _ = families;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    type CFTypeRef = *const c_void;

    #[repr(C)]
    struct CFArrayCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
    }

    #[repr(C)]
    struct CFDictionaryKeyCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
        hash: *const c_void,
    }

    #[repr(C)]
    struct CFDictionaryValueCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFTypeArrayCallBacks: CFArrayCallBacks;
        static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
        static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;
        fn CFStringCreateWithBytes(alloc: CFTypeRef, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFTypeRef;
        fn CFArrayCreate(alloc: CFTypeRef, values: *const CFTypeRef, n: isize, cb: *const CFArrayCallBacks) -> CFTypeRef;
        fn CFDictionaryCreate(alloc: CFTypeRef, keys: *const CFTypeRef, values: *const CFTypeRef, n: isize, kcb: *const CFDictionaryKeyCallBacks, vcb: *const CFDictionaryValueCallBacks) -> CFTypeRef;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        static kCTFontFamilyNameAttribute: CFTypeRef;
        fn CTFontDescriptorCreateWithAttributes(attrs: CFTypeRef) -> CFTypeRef;
        fn CTFontManagerRequestFonts(descriptors: CFTypeRef, completion: &block2::Block<dyn Fn(CFTypeRef)>);
    }

    /// One request for all of them: font descriptors by family name.
    pub fn request(families: &[String]) {
        const UTF8: u32 = 0x0800_0100;
        unsafe {
            let mut descs: Vec<CFTypeRef> = vec![];
            for f in families {
                let s = CFStringCreateWithBytes(std::ptr::null(), f.as_ptr(), f.len() as isize, UTF8, 0);
                if s.is_null() {
                    continue;
                }
                let keys = [kCTFontFamilyNameAttribute];
                let vals = [s];
                let dict = CFDictionaryCreate(std::ptr::null(), keys.as_ptr(), vals.as_ptr(), 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
                CFRelease(s);
                if dict.is_null() {
                    continue;
                }
                let d = CTFontDescriptorCreateWithAttributes(dict);
                CFRelease(dict);
                if !d.is_null() {
                    descs.push(d);
                }
            }
            if descs.is_empty() {
                return;
            }
            let arr = CFArrayCreate(std::ptr::null(), descs.as_ptr(), descs.len() as isize, &kCFTypeArrayCallBacks);
            for d in descs {
                CFRelease(d);
            }
            if arr.is_null() {
                return;
            }
            // The answer (the ones nobody had) isn't needed: the font watcher sees what's turned on.
            let done = block2::RcBlock::new(|_unresolved: CFTypeRef| {});
            CTFontManagerRequestFonts(arr, &done);
            CFRelease(arr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_of_a_document() {
        let doc = crate::sample::sample_document();
        let fams = doc_families(&doc);
        assert!(!fams.is_empty());
    }
}
