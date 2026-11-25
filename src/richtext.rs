//! Rich text from the clipboard, as design apps paste it: the text with its fonts (and bold,
//! italic, size), from RTF (what FontCraft, TextEdit, Pages and Word put on macOS's clipboard) or
//! HTML (browsers and office apps, on every system). A glyph copied in a font manager with its
//! font arrives in that font.

/// A piece of pasted text and its look.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RichRun {
    pub text: String,
    /// The font as the source names it (a family, or a PostScript name like "Helvetica-Bold").
    pub font: Option<String>,
    pub bold: bool,
    pub italic: bool,
    /// Points.
    pub size: Option<f64>,
}

/// The plain text of runs.
pub fn plain(runs: &[RichRun]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// The rich text on the system clipboard, when there is some with a font: RTF first (macOS),
/// then HTML.
pub fn read_clipboard() -> Option<Vec<RichRun>> {
    #[cfg(target_os = "macos")]
    {
        if let Some(rtf) = macos_rtf() {
            let runs = from_rtf(&rtf);
            if runs.iter().any(|r| r.font.is_some()) && !plain(&runs).is_empty() {
                return Some(runs);
            }
        }
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        if let Ok(html) = arboard::Clipboard::new().and_then(|mut c| c.get().html()) {
            let runs = from_html(&html);
            if runs.iter().any(|r| r.font.is_some()) && !plain(&runs).is_empty() {
                return Some(runs);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn macos_rtf() -> Option<String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeRTF};
    // An unusual pasteboard never takes PressCraft down with it.
    std::panic::catch_unwind(|| {
        let pb = NSPasteboard::generalPasteboard();
        let data = unsafe { pb.dataForType(NSPasteboardTypeRTF) }?;
        Some(String::from_utf8_lossy(&data.to_vec()).to_string())
    })
    .ok()
    .flatten()
}

// ---------------------------------------------------------------------------------------------
// RTF

#[derive(Clone, Default)]
struct RtfState {
    font: Option<i32>,
    bold: bool,
    italic: bool,
    size: Option<f64>,
    /// A destination whose text isn't shown (\*, fonttbl, colortbl, info, pict...).
    skip: bool,
    fonttbl: bool,
    /// Characters to skip after a \u (its ANSI stand-in).
    uc: usize,
}

/// The runs of an RTF document: its font table, the text with \f, \b, \i and \fs, Unicode
/// characters (\u) and ANSI ones (\'hh), paragraphs and line breaks.
pub fn from_rtf(src: &str) -> Vec<RichRun> {
    let b: Vec<char> = src.chars().collect();
    let mut fonts: Vec<(i32, String)> = vec![];
    let mut stack: Vec<RtfState> = vec![];
    let mut st = RtfState { uc: 1, ..Default::default() };
    let mut runs: Vec<RichRun> = vec![];
    let mut font_entry: Option<(i32, String)> = None;
    let mut skip_chars = 0usize;
    let mut i = 0;
    let push = |runs: &mut Vec<RichRun>, st: &RtfState, fonts: &[(i32, String)], c: char| {
        let font = st.font.and_then(|f| fonts.iter().find(|(n, _)| *n == f).map(|(_, name)| name.clone()));
        match runs.last_mut() {
            Some(r) if r.font == font && r.bold == st.bold && r.italic == st.italic && r.size == st.size => r.text.push(c),
            _ => runs.push(RichRun { text: c.to_string(), font, bold: st.bold, italic: st.italic, size: st.size }),
        }
    };
    while i < b.len() {
        let c = b[i];
        match c {
            '{' => {
                stack.push(st.clone());
                i += 1;
            }
            '}' => {
                if st.fonttbl {
                    if let Some((n, name)) = font_entry.take() {
                        fonts.push((n, name.trim().trim_end_matches(';').trim().to_string()));
                    }
                }
                st = stack.pop().unwrap_or_default();
                i += 1;
            }
            '\\' => {
                i += 1;
                let Some(&n) = b.get(i) else { break };
                if n.is_ascii_alphabetic() {
                    let start = i;
                    while i < b.len() && b[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = b[start..i].iter().collect();
                    let nstart = i;
                    if i < b.len() && (b[i] == '-' || b[i].is_ascii_digit()) {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let param: Option<i32> = if i > nstart { b[nstart..i].iter().collect::<String>().parse().ok() } else { None };
                    if i < b.len() && b[i] == ' ' {
                        i += 1;
                    }
                    if st.fonttbl {
                        if word == "f" {
                            if let Some((n, name)) = font_entry.take() {
                                fonts.push((n, name.trim().trim_end_matches(';').trim().to_string()));
                            }
                            font_entry = Some((param.unwrap_or(0), String::new()));
                        }
                        continue;
                    }
                    match word.as_str() {
                        "fonttbl" => {
                            st.fonttbl = true;
                            st.skip = true;
                        }
                        "colortbl" | "stylesheet" | "info" | "pict" | "header" | "footer" | "listtable" | "listoverridetable" | "generator" | "themedata" | "latentstyles" | "rsidtbl" | "xmlnstbl" | "expandedcolortbl" | "object" | "field" | "fldinst" => st.skip = true,
                        "f" => st.font = param,
                        "fs" => st.size = param.map(|v| v as f64 / 2.0),
                        "b" => st.bold = param != Some(0),
                        "i" => st.italic = param != Some(0),
                        "plain" => {
                            st.bold = false;
                            st.italic = false;
                            st.size = None;
                        }
                        "uc" => st.uc = param.unwrap_or(1).max(0) as usize,
                        "u" if !st.skip => {
                            let v = param.unwrap_or(0);
                            let v = if v < 0 { v + 65536 } else { v } as u32;
                            if let Some(ch) = char::from_u32(v) {
                                push(&mut runs, &st, &fonts, ch);
                            }
                            skip_chars = st.uc;
                        }
                        "par" | "line" if !st.skip => push(&mut runs, &st, &fonts, '\n'),
                        "tab" if !st.skip => push(&mut runs, &st, &fonts, '\t'),
                        "emdash" if !st.skip => push(&mut runs, &st, &fonts, '\u{2014}'),
                        "endash" if !st.skip => push(&mut runs, &st, &fonts, '\u{2013}'),
                        "bullet" if !st.skip => push(&mut runs, &st, &fonts, '\u{2022}'),
                        "lquote" if !st.skip => push(&mut runs, &st, &fonts, '\u{2018}'),
                        "rquote" if !st.skip => push(&mut runs, &st, &fonts, '\u{2019}'),
                        "ldblquote" if !st.skip => push(&mut runs, &st, &fonts, '\u{201C}'),
                        "rdblquote" if !st.skip => push(&mut runs, &st, &fonts, '\u{201D}'),
                        _ => {}
                    }
                    continue;
                }
                // Control symbols.
                i += 1;
                match n {
                    '*' => st.skip = true,
                    '\'' => {
                        let hex: String = b.get(i..i + 2).map(|s| s.iter().collect()).unwrap_or_default();
                        i += 2;
                        if skip_chars > 0 {
                            skip_chars -= 1;
                        } else if let Ok(v) = u8::from_str_radix(&hex, 16) {
                            if !st.skip {
                                push(&mut runs, &st, &fonts, cp1252(v));
                            } else if st.fonttbl {
                                if let Some((_, name)) = font_entry.as_mut() {
                                    name.push(cp1252(v));
                                }
                            }
                        }
                    }
                    '~' if !st.skip => push(&mut runs, &st, &fonts, '\u{00A0}'),
                    '_' if !st.skip => push(&mut runs, &st, &fonts, '\u{2011}'),
                    '\\' | '{' | '}' if !st.skip => push(&mut runs, &st, &fonts, n),
                    '\n' | '\r' if !st.skip => push(&mut runs, &st, &fonts, '\n'),
                    _ => {}
                }
            }
            '\r' | '\n' => i += 1,
            _ => {
                i += 1;
                if skip_chars > 0 {
                    skip_chars -= 1;
                    continue;
                }
                if st.fonttbl {
                    if let Some((_, name)) = font_entry.as_mut() {
                        name.push(c);
                    }
                } else if !st.skip {
                    push(&mut runs, &st, &fonts, c);
                }
            }
        }
    }
    // A trailing paragraph mark is the end of the document, not a new line.
    if let Some(r) = runs.last_mut() {
        while r.text.ends_with('\n') {
            r.text.pop();
        }
    }
    runs.retain(|r| !r.text.is_empty());
    runs
}

/// Windows-1252 (RTF's \'hh characters) to Unicode.
fn cp1252(v: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&v) {
        HIGH[(v - 0x80) as usize]
    } else {
        v as char
    }
}

// ---------------------------------------------------------------------------------------------
// HTML

/// The runs of an HTML fragment: its text with the fonts of `font-family` styles and `<font
/// face>`, bold (`<b>`, `<strong>`, `font-weight`), italic, sizes in px or pt, line and paragraph
/// breaks and character references.
pub fn from_html(src: &str) -> Vec<RichRun> {
    #[derive(Clone, Default)]
    struct St {
        font: Option<String>,
        bold: bool,
        italic: bool,
        size: Option<f64>,
    }
    let mut stack: Vec<(String, St)> = vec![];
    let mut st = St::default();
    let mut runs: Vec<RichRun> = vec![];
    let mut skip_depth = 0usize;
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut push = |runs: &mut Vec<RichRun>, st: &St, s: &str| {
        if s.is_empty() {
            return;
        }
        match runs.last_mut() {
            Some(r) if r.font == st.font && r.bold == st.bold && r.italic == st.italic && r.size == st.size => r.text.push_str(s),
            _ => runs.push(RichRun { text: s.to_string(), font: st.font.clone(), bold: st.bold, italic: st.italic, size: st.size }),
        }
    };
    let style_value = |tag: &str, key: &str| -> Option<String> {
        let lower = tag.to_lowercase();
        let at = lower.find(&format!("{key}:"))?;
        let rest = &tag[at + key.len() + 1..];
        let end = rest.find([';', '"', '\'']).map(|e| {
            // A quoted family list ('Helvetica Neue', Arial): up to the closing semicolon.
            if key == "font-family" { rest.find([';', '"']).unwrap_or(e) } else { e }
        });
        Some(rest[..end.unwrap_or(rest.len())].trim().to_string())
    };
    while i < chars.len() {
        if chars[i] == '<' {
            let end = chars[i..].iter().position(|c| *c == '>').map(|p| i + p).unwrap_or(chars.len() - 1);
            let tag: String = chars[i + 1..end].iter().collect();
            i = end + 1;
            let closing = tag.starts_with('/');
            let name: String = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
            if matches!(name.as_str(), "style" | "script" | "head" | "title") {
                if closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else {
                    skip_depth += 1;
                }
                continue;
            }
            if name == "br" {
                push(&mut runs, &st, "\n");
                continue;
            }
            if closing {
                if matches!(name.as_str(), "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr") {
                    push(&mut runs, &st, "\n");
                }
                if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                    st = stack[pos].1.clone();
                    stack.truncate(pos);
                }
                continue;
            }
            if tag.ends_with('/') || matches!(name.as_str(), "meta" | "img" | "hr" | "link" | "input") {
                continue;
            }
            stack.push((name.clone(), st.clone()));
            match name.as_str() {
                "b" | "strong" => st.bold = true,
                "i" | "em" => st.italic = true,
                _ => {}
            }
            if let Some(face) = tag.to_lowercase().find("face=").map(|p| tag[p + 5..].trim_start_matches(['"', '\'']).split(['"', '\'', ',']).next().unwrap_or("").to_string()) {
                if !face.is_empty() {
                    st.font = Some(face);
                }
            }
            if let Some(f) = style_value(&tag, "font-family") {
                let first = f.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).replace("&quot;", "").trim().to_string();
                if !first.is_empty() && !matches!(first.as_str(), "serif" | "sans-serif" | "monospace" | "inherit" | "initial") {
                    st.font = Some(first);
                }
            }
            if let Some(w) = style_value(&tag, "font-weight") {
                st.bold = w == "bold" || w.parse::<u32>().map(|v| v >= 600).unwrap_or(false);
            }
            if let Some(s) = style_value(&tag, "font-style") {
                st.italic = s == "italic" || s == "oblique";
            }
            if let Some(s) = style_value(&tag, "font-size") {
                let v: f64 = s.trim_end_matches(|c: char| c.is_alphabetic()).trim().parse().unwrap_or(0.0);
                if v > 0.0 {
                    st.size = Some(if s.ends_with("px") { v * 0.75 } else { v });
                }
            }
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i] != '<' {
            i += 1;
        }
        if skip_depth > 0 {
            continue;
        }
        let raw: String = chars[start..i].iter().collect();
        let text = decode_entities(&raw.replace(['\r', '\n'], " "));
        push(&mut runs, &st, &text);
    }
    if let Some(r) = runs.last_mut() {
        while r.text.ends_with('\n') || r.text.ends_with(' ') {
            r.text.pop();
        }
    }
    runs.retain(|r| !r.text.is_empty());
    runs
}

fn decode_entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let tail = &rest[p..];
        let Some(end) = tail.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{00A0}'),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// A pasted font name as one of PressCraft's families and a style: the family itself, or a
/// PostScript name ("Helvetica-BoldOblique") or full name ("Helvetica Bold") split into family
/// and style.
pub fn resolve_font(fonts: &crate::text::FontDb, name: &str, bold: bool, italic: bool) -> Option<(String, String)> {
    let names = fonts.family_names();
    let pick_style = |family: &str, hint: &str| -> String {
        let styles = fonts.styles(family);
        let want = |s: &str| {
            let l = s.to_lowercase();
            let b = bold || hint.contains("bold") || hint.contains("black") || hint.contains("heavy");
            let it = italic || hint.contains("italic") || hint.contains("oblique");
            (l.contains("bold") || l.contains("black") || l.contains("heavy")) == b && (l.contains("italic") || l.contains("oblique")) == it
        };
        let hinted = styles.iter().find(|s| !hint.is_empty() && s.to_lowercase().replace(' ', "") == hint.replace(' ', ""));
        hinted.or_else(|| styles.iter().find(|s| want(s) && matches!(s.to_lowercase().as_str(), "regular" | "roman" | "book" | "normal" | "bold" | "italic" | "bold italic" | "oblique" | "bold oblique"))).or_else(|| styles.iter().find(|s| want(s))).or_else(|| styles.first()).cloned().unwrap_or_else(|| "Regular".into())
    };
    if let Some(f) = names.iter().find(|f| f.eq_ignore_ascii_case(name)) {
        return Some((f.clone(), pick_style(f, "")));
    }
    // "Family-Style" or "Family Style": the longest family the name starts with.
    let compact = name.replace(['-', '_'], " ").to_lowercase();
    let squeezed = compact.replace(' ', "");
    let mut best: Option<&String> = None;
    for f in &names {
        let fl = f.to_lowercase();
        if (compact.starts_with(&fl) || squeezed.starts_with(&fl.replace(' ', ""))) && best.is_none_or(|b| f.len() > b.len()) {
            best = Some(f);
        }
    }
    let f = best?;
    let hint = squeezed[f.replace(' ', "").len().min(squeezed.len())..].to_string();
    Some((f.clone(), pick_style(f, &hint)))
}
