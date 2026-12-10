//! Reads word-processor documents into a neutral form (the IR below) that the text model then
//! maps into PressCraft's own: DOCX/DOCM/DOTX/DOTM (Word), ODT/OTT and flat FODT (OpenDocument),
//! RTF, and plain text (TXT, TEXT, MD). Only std, zip and roxmltree. No reader panics on a
//! damaged file: each returns a short Spanish message for the person instead.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;

type XNode<'a, 'i> = roxmltree::Node<'a, 'i>;

// =================================================================================================
// The IR
// =================================================================================================

/// Character formatting; None: not set here (inherited from the style or the defaults).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpChar {
    pub font: Option<String>,
    /// Points.
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub double_underline: Option<bool>,
    pub strike: Option<bool>,
    /// All capitals / small capitals.
    pub caps: Option<bool>,
    pub small_caps: Option<bool>,
    /// 1 superscript, -1 subscript, 0 normal.
    pub position: Option<i8>,
    pub color: Option<[u8; 3]>,
    /// Some(None): explicitly no highlight.
    pub highlight: Option<Option<[u8; 3]>>,
    /// Extra space between letters, points (negative: tighter).
    pub spacing: Option<f64>,
    /// Raised (positive) or lowered, points.
    pub raise: Option<f64>,
    /// Horizontal scale, percent.
    pub hscale: Option<f64>,
    /// Language tag ("es", "es-ES", "en-US"...).
    pub lang: Option<String>,
    pub hidden: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpAlign {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpLine {
    /// Times the single line (1.0, 1.15, 1.5, 2.0...).
    Multiple(f64),
    /// Points, exactly.
    Exact(f64),
    /// Points, at least.
    AtLeast(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpTabKind {
    Left,
    Center,
    Right,
    Decimal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImpTab {
    /// Points from the paragraph's left edge (as the format defines it).
    pub pos: f64,
    pub kind: ImpTabKind,
    /// The fill character ('.', '-', '_', '·'), if any.
    pub leader: Option<char>,
}

/// Paragraph formatting; None: not set here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpPara {
    pub align: Option<ImpAlign>,
    /// Points. `first` is the first line's extra indent (negative: hanging).
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub first: Option<f64>,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub line: Option<ImpLine>,
    pub keep_next: Option<bool>,
    pub keep_together: Option<bool>,
    pub page_break_before: Option<bool>,
    pub column_break_before: Option<bool>,
    pub widow_control: Option<bool>,
    /// Replaces the inherited stops when Some.
    pub tabs: Option<Vec<ImpTab>>,
    /// Background colour behind the paragraph.
    pub shading: Option<[u8; 3]>,
    /// Heading level (0: level 1), from outline levels or heading styles.
    pub outline_level: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpStyleKind {
    Paragraph,
    Character,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImpStyle {
    /// What the document refers to it by (DOCX styleId, ODT style:name, RTF "s3"/"cs10").
    pub id: String,
    /// The name people see (translated to Spanish for built-in styles, see below).
    pub name: String,
    pub kind: ImpStyleKind,
    /// Ids.
    pub based_on: Option<String>,
    pub next: Option<String>,
    pub para: ImpPara,
    pub chars: ImpChar,
    /// A list the style itself puts on its paragraphs (Word's heading numbering, ODT's list-style-name).
    pub list: Option<ImpList>,
    /// The document's default paragraph style (Word's "Normal", ODT's "Standard"/"Default Paragraph Style").
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpNumFmt {
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImpListKind {
    /// The bullet character, as Unicode (Symbol/Wingdings private-use bullets mapped: U+F0B7 → '•', U+F0A7 → '▪', 'o' in Courier New → '◦', U+F0D8 → '➢', U+F0FC → '✓', etc.).
    Bullet(String),
    Number(ImpNumFmt),
}

/// A paragraph's list membership.
#[derive(Clone, Debug, PartialEq)]
pub struct ImpList {
    /// Which list (paragraphs with the same id count on together).
    pub id: String,
    /// 0: the first level.
    pub level: u32,
    pub kind: ImpListKind,
    pub start: u32,
    /// The numbers of the levels above go first ("%1.%2." in Word, display-levels > 1 in ODT).
    pub chain: bool,
    /// Text after the number ("." or ")" or "" ...), and before it ("(" ...).
    pub suffix: String,
    pub prefix: String,
    /// The level's own indents, points (left edge of the text, and the hanging room for the mark).
    pub left: Option<f64>,
    pub hanging: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpRun {
    /// Text. Special characters: '\t' tab; '\u{2028}' line break; '\u{000C}' page break;
    /// '\u{E000}' column break; '\u{00AD}' soft hyphen; '\u{2011}' non-breaking hyphen;
    /// '\u{00A0}' no-break space; '\u{E010}' page-number field; '\u{E011}' page-count field.
    pub text: String,
    /// Character style id.
    pub style: Option<String>,
    /// Direct formatting.
    pub fmt: ImpChar,
    /// A footnote or endnote mark here: index into ImpDoc::notes (text is then empty).
    pub note: Option<usize>,
    /// An inline picture here: index into ImpDoc::images (text is then empty).
    pub image: Option<usize>,
    /// A hyperlink's target (URL or "#bookmark").
    pub link: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpParagraph {
    /// Paragraph style id.
    pub style: Option<String>,
    /// Direct formatting.
    pub fmt: ImpPara,
    pub runs: Vec<ImpRun>,
    pub list: Option<ImpList>,
    /// Added to the contract: explicitly in no list, even when its style puts one on it
    /// (Word's numId 0 on a numbered heading; ODT paragraphs outside text:list).
    pub no_list: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpCell {
    pub paras: Vec<ImpParagraph>,
    /// Columns and rows it spans (1: itself). A cell covered by another's span is not listed
    /// (rows hold only the cells that start there, in column order).
    pub colspan: u32,
    pub rowspan: u32,
    pub shading: Option<[u8; 3]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpTable {
    pub rows: Vec<Vec<ImpCell>>,
    /// Leading rows that repeat as a header.
    pub header_rows: usize,
    /// Points, one per grid column (may be empty when unknown).
    pub col_widths: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum ImpBlock {
    Para(ImpParagraph),
    Table(ImpTable),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpNote {
    /// An endnote (else a footnote).
    pub end: bool,
    pub paras: Vec<ImpParagraph>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpImage {
    /// The picture file's bytes as stored (PNG, JPEG, GIF...), and its lowercase extension.
    pub data: Vec<u8>,
    pub ext: String,
    /// Shown size, points (0 when unknown).
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpPage {
    /// Points.
    pub w: f64,
    pub h: f64,
    /// Top, right, bottom, left.
    pub margins: [f64; 4],
    pub columns: u32,
    pub gutter: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImpDoc {
    pub styles: Vec<ImpStyle>,
    /// The document's defaults under every style (Word's docDefaults, ODT's default-style).
    pub default_chars: ImpChar,
    pub default_para: ImpPara,
    pub blocks: Vec<ImpBlock>,
    pub notes: Vec<ImpNote>,
    pub images: Vec<ImpImage>,
    pub page: Option<ImpPage>,
    /// The first section's default header and footer paragraphs.
    pub header: Vec<ImpParagraph>,
    pub footer: Vec<ImpParagraph>,
    pub title: Option<String>,
    /// What couldn't be brought in (said in Spanish, short), e.g. "3 objetos de dibujo no se importaron".
    pub warnings: Vec<String>,
}

// =================================================================================================
// Entry points
// =================================================================================================

/// The file extensions read.
pub const EXTENSIONS: [&str; 11] =
    ["docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "txt", "text", "md"];

/// Reads a file by its extension: rtf; txt, text, md; docx, docm, dotx, dotm; odt, ott; fodt.
pub fn read_file(path: &Path) -> Result<ImpDoc, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(if ext.is_empty() {
            "PressCraft no sabe qué clase de documento es: el archivo no tiene extensión.".into()
        } else {
            format!("PressCraft no sabe leer documentos «.{ext}».")
        });
    }
    let len = std::fs::metadata(path)
        .map_err(|e| format!("No se pudo abrir el archivo: {e}."))?
        .len();
    if len > MAX_FILE {
        return Err("El archivo es demasiado grande para importarlo (más de 1 GB).".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer el archivo: {e}."))?;
    read_bytes(&bytes, &ext)
}

/// The same from bytes; `ext` lowercase without the dot. Misnamed files are read by their
/// content (an RTF saved as .docx, a DOCX saved as .odt...).
pub fn read_bytes(bytes: &[u8], ext: &str) -> Result<ImpDoc, String> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let rtf = looks_rtf(bytes);
    match ext.as_str() {
        "docx" | "docm" | "dotx" | "dotm" if rtf => read_rtf(bytes),
        "docx" | "docm" | "dotx" | "dotm" => read_docx(bytes),
        "odt" | "ott" if rtf => read_rtf(bytes),
        "odt" | "ott" => read_odt(bytes),
        "fodt" if rtf => read_rtf(bytes),
        "fodt" if is_zip(bytes) => read_odt(bytes),
        "fodt" => read_fodt(&xml_string(bytes)),
        "rtf" if is_zip(bytes) => read_docx(bytes),
        "rtf" => read_rtf(bytes),
        "txt" | "text" | "md" => read_txt(bytes),
        _ => Err(format!("PressCraft no sabe leer documentos «.{ext}».")),
    }
}

// =================================================================================================
// Shared helpers
// =================================================================================================

/// No zip entry is read past this size (decompressed).
const MAX_ENTRY: u64 = 64 << 20;
/// All pictures together.
const MAX_IMAGES: usize = 256 << 20;
const MAX_FILE: u64 = 1 << 30;
/// How deep the XML walkers descend (nested sections, spans, notes inside frames...).
const MAX_DEPTH: usize = 64;

fn is_zip(b: &[u8]) -> bool {
    b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06")
}

fn looks_rtf(b: &[u8]) -> bool {
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    let start = b.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(b.len());
    b[start..].starts_with(b"{\\rtf")
}

fn not_zip(kind: &str, bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        "El documento está protegido con contraseña o tiene un formato antiguo (como el .doc de \
         Word 97-2003). Ábralo en su programa y guárdelo como DOCX u ODT."
            .into()
    } else if bytes.is_empty() {
        format!("El archivo {kind} está vacío.")
    } else {
        format!("El archivo {kind} está dañado: no es un archivo ZIP válido.")
    }
}

fn num(s: &str) -> Option<f64> {
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

fn num_u32(s: &str) -> Option<u32> {
    let v = num(s)?;
    (v >= 0.0).then(|| v.min(u32::MAX as f64) as u32)
}

/// Twips ("1440") or, in Strict OOXML, a length with its unit ("1in", "72pt").
fn twips(s: &str) -> Option<f64> {
    num(s).map(|v| v / 20.0).or_else(|| length_pt(s))
}

/// A length with its unit ("2cm", "0.5in", "12pt", "3mm", "1pc", "16px") in points.
/// A bare number is taken as points.
pub fn length_pt(s: &str) -> Option<f64> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
    let (n, unit) = s.split_at(split);
    let v = num(n)?;
    let factor = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "pt" => 1.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "in" | "inch" => 72.0,
        "pc" | "pi" => 12.0,
        "px" => 0.75,
        _ => return None,
    };
    let pt = v * factor;
    pt.is_finite().then_some(pt)
}

/// "C00000" or "#c00000".
fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn percent(s: &str) -> Option<f64> {
    num(s.trim().strip_suffix('%')?)
}

fn merge_char(base: &mut ImpChar, over: &ImpChar) {
    macro_rules! m {
        ($($f:ident),*) => { $( if over.$f.is_some() { base.$f = over.$f.clone(); } )* };
    }
    m!(font, size, bold, italic, underline, double_underline, strike, caps, small_caps, position,
       color, highlight, spacing, raise, hscale, lang, hidden);
}

/// Adds text to the paragraph, joining it to the last run when everything else is the same.
fn push_text(runs: &mut Vec<ImpRun>, text: &str, style: Option<&str>, fmt: &ImpChar, link: Option<&str>) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut() {
        if last.note.is_none()
            && last.image.is_none()
            && last.style.as_deref() == style
            && last.link.as_deref() == link
            && last.fmt == *fmt
        {
            last.text.push_str(text);
            return;
        }
    }
    runs.push(ImpRun {
        text: text.to_string(),
        style: style.map(String::from),
        fmt: fmt.clone(),
        link: link.map(String::from),
        ..Default::default()
    });
}

/// Tables inside notes, headers and cells become their cells' paragraphs.
fn flatten(blocks: Vec<ImpBlock>, out: &mut Vec<ImpParagraph>) {
    for b in blocks {
        match b {
            ImpBlock::Para(p) => out.push(p),
            ImpBlock::Table(t) => {
                for row in t.rows {
                    for cell in row {
                        out.extend(cell.paras);
                    }
                }
            }
        }
    }
}

/// The note's own mark is left out; the space or tab after it goes too.
fn trim_note_start(paras: &mut [ImpParagraph]) {
    let Some(p) = paras.first_mut() else { return };
    while let Some(r) = p.runs.first_mut() {
        if r.note.is_some() || r.image.is_some() {
            return;
        }
        let t = r.text.trim_start_matches([' ', '\t', '\u{00A0}']).to_string();
        if t.is_empty() {
            p.runs.remove(0);
        } else {
            r.text = t;
            return;
        }
    }
}

// ---- Built-in style names in Spanish -------------------------------------------------------------

/// The Spanish name of a well-known built-in style (Word or LibreOffice), if it is one.
fn spanish_style_name(name: &str) -> Option<String> {
    let n = decode_odf_name(name).to_lowercase();
    let n = n.trim();
    let level = |prefix: &str| -> Option<u32> {
        let rest = n.strip_prefix(prefix)?.trim();
        let v: u32 = rest.parse().ok()?;
        (1..=10).contains(&v).then_some(v)
    };
    if let Some(v) = level("heading ") {
        return Some(format!("Título {v}"));
    }
    if let Some(v) = level("toc ") {
        return Some(format!("TDC {v}"));
    }
    let s = match n {
        "normal" => "Normal",
        "title" => "Título",
        "subtitle" => "Subtítulo",
        "quote" => "Cita",
        "intense quote" => "Cita destacada",
        "list paragraph" => "Párrafo de lista",
        "no spacing" => "Sin espaciado",
        "caption" => "Descripción",
        "footnote text" | "footnote" => "Texto de nota al pie",
        "endnote text" | "endnote" => "Texto de nota al final",
        "footnote reference" | "footnote symbol" | "footnote anchor" | "footnote characters" => {
            "Referencia de nota al pie"
        }
        "endnote reference" | "endnote symbol" | "endnote anchor" | "endnote characters" => {
            "Referencia de nota al final"
        }
        "header" => "Encabezado",
        "footer" => "Pie de página",
        "hyperlink" | "internet link" => "Hipervínculo",
        "strong" => "Texto en negrita",
        "emphasis" => "Énfasis",
        "subtle emphasis" => "Énfasis sutil",
        "intense emphasis" => "Énfasis intenso",
        "subtle reference" => "Referencia sutil",
        "intense reference" => "Referencia intensa",
        "book title" => "Título del libro",
        "toc heading" => "Título de TDC",
        "standard" | "default paragraph style" | "default style" => "Predeterminado",
        "text body" | "body text" => "Cuerpo de texto",
        "heading" => "Encabezado",
        "quotations" | "block quotation" => "Citas",
        "list" => "Lista",
        "list contents" => "Contenido de lista",
        "table contents" => "Contenido de la tabla",
        "table heading" => "Encabezado de la tabla",
        "strong emphasis" => "Énfasis fuerte",
        _ => return None,
    };
    Some(s.to_string())
}

/// Translates built-in style names. A translation that would repeat a name another style of
/// the same kind already has keeps its original name, so no two styles look alike.
fn translate_styles(styles: &mut [ImpStyle]) {
    let tr: Vec<Option<String>> = styles.iter().map(|s| spanish_style_name(&s.name)).collect();
    let key = |s: &ImpStyle, name: &str| (s.kind == ImpStyleKind::Paragraph, name.to_lowercase());
    let mut taken: HashSet<(bool, String)> = styles
        .iter()
        .zip(&tr)
        .filter(|(_, t)| t.is_none())
        .map(|(s, _)| key(s, &s.name))
        .collect();
    for (s, t) in styles.iter_mut().zip(tr) {
        let Some(t) = t else { continue };
        let k = key(s, &t);
        if taken.contains(&k) {
            taken.insert(key(s, &s.name));
        } else {
            taken.insert(k);
            s.name = t;
        }
    }
}

/// A heading style ("heading 2", "Heading_20_2") gets its outline level unless it has one.
fn heading_level(name: &str) -> Option<u8> {
    let n = decode_odf_name(name).to_lowercase();
    let v: u8 = n.trim().strip_prefix("heading ")?.trim().parse().ok()?;
    (1..=9).contains(&v).then(|| v - 1)
}

/// ODF names encode characters as "_xx_" hex ("Text_20_body" → "Text body").
fn decode_odf_name(name: &str) -> String {
    if !name.contains('_') {
        return name.to_string();
    }
    let mut out = String::new();
    let mut rest = name;
    while let Some(i) = rest.find('_') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let decoded = after.find('_').and_then(|j| {
            let hex = &after[..j];
            if hex.is_empty() || hex.len() > 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let c = char::from_u32(u32::from_str_radix(hex, 16).ok()?)?;
            Some((c, j))
        });
        match decoded {
            Some((c, j)) => {
                out.push(c);
                rest = &after[j + 1..];
            }
            None => {
                out.push('_');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

// ---- Symbol fonts ---------------------------------------------------------------------------

fn is_symbol_font(font: &str) -> bool {
    let f = font.trim().to_ascii_lowercase();
    f == "symbol" || f.starts_with("wingdings") || f == "webdings"
}

/// Maps a character drawn in the Symbol or Wingdings font (private-use U+F0xx, or a plain
/// byte) to the Unicode character it shows.
fn symbol_char(font: Option<&str>, c: char) -> char {
    let code = c as u32;
    let low = if (0xF020..=0xF0FF).contains(&code) {
        code - 0xF000
    } else if code < 0x100 {
        code
    } else {
        return c;
    };
    let f = font.map(|f| f.trim().to_ascii_lowercase()).unwrap_or_default();
    let mapped = if f == "symbol" {
        symbol_font_char(low)
    } else if f.starts_with("wingdings") {
        wingdings_char(low)
    } else if code >= 0xF000 {
        wingdings_char(low).filter(|_| low != 0xB7).or_else(|| symbol_font_char(low))
    } else {
        None
    };
    mapped.unwrap_or(c)
}

fn symbol_font_char(b: u32) -> Option<char> {
    const GREEK_UPPER: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
    const GREEK_LOWER: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
    Some(match b {
        0x41..=0x5A => GREEK_UPPER.chars().nth((b - 0x41) as usize)?,
        0x61..=0x7A => GREEK_LOWER.chars().nth((b - 0x61) as usize)?,
        0x22 => '∀',
        0x24 => '∃',
        0x27 => '∋',
        0x2A => '∗',
        0x2D => '−',
        0x40 => '≅',
        0x5C => '∴',
        0x5E => '⊥',
        0x7E => '∼',
        0xA2 => '′',
        0xA3 => '≤',
        0xA5 => '∞',
        0xA6 => 'ƒ',
        0xA7 => '♣',
        0xA8 => '♦',
        0xA9 => '♥',
        0xAA => '♠',
        0xAB => '↔',
        0xAC => '←',
        0xAD => '↑',
        0xAE => '→',
        0xAF => '↓',
        0xB0 => '°',
        0xB1 => '±',
        0xB2 => '″',
        0xB3 => '≥',
        0xB4 => '×',
        0xB5 => '∝',
        0xB6 => '∂',
        0xB7 => '•',
        0xB8 => '÷',
        0xB9 => '≠',
        0xBA => '≡',
        0xBB => '≈',
        0xBC => '…',
        0xC0 => 'ℵ',
        0xC4 => '⊗',
        0xC5 => '⊕',
        0xC6 => '∅',
        0xC7 => '∩',
        0xC8 => '∪',
        0xC9 => '⊃',
        0xCA => '⊇',
        0xCC => '⊂',
        0xCD => '⊆',
        0xCE => '∈',
        0xCF => '∉',
        0xD0 => '∠',
        0xD1 => '∇',
        0xD2 | 0xE2 => '®',
        0xD3 | 0xE3 => '©',
        0xD4 | 0xE4 => '™',
        0xD5 => '∏',
        0xD6 => '√',
        0xD7 => '⋅',
        0xD8 => '¬',
        0xD9 => '∧',
        0xDA => '∨',
        0xDB => '⇔',
        0xDC => '⇐',
        0xDD => '⇑',
        0xDE => '⇒',
        0xDF => '⇓',
        0xE0 => '◊',
        0xE1 => '〈',
        0xE5 => '∑',
        0xF1 => '〉',
        0xF2 => '∫',
        _ => return None,
    })
}

fn wingdings_char(b: u32) -> Option<char> {
    Some(match b {
        0x4A => '☺',
        0x4C => '☹',
        0x6C => '●',
        0x6E => '■',
        0x6F => '□',
        0x71 => '❑',
        0x72 => '❒',
        0x75 => '◆',
        0x76 => '❖',
        0x77 => '⬥',
        0x9F | 0xB7 => '•',
        0xA1 => '○',
        0xA7 => '▪',
        0xA8 => '◻',
        0xD8 => '➢',
        0xE8 => '➔',
        0xFB => '✗',
        0xFC => '✓',
        0xFD => '☒',
        0xFE => '☑',
        _ => return None,
    })
}

/// A list's bullet text, with symbol-font characters mapped.
fn bullet_text(text: &str, font: Option<&str>) -> String {
    let courier = font.is_some_and(|f| f.trim().eq_ignore_ascii_case("courier new"));
    text.chars()
        .map(|c| if courier && c == 'o' { '◦' } else { symbol_char(font, c) })
        .collect()
}

/// Splits a number template ("%1.", "(%1)", "%1.%2.") around its level placeholders:
/// (prefix, suffix, whether the levels above go first, whether it shows a number at all).
/// `ph` says which character positions are placeholders and for which level.
fn split_number_template(units: &[(char, Option<u32>)], own: u32) -> (String, String, bool, bool) {
    let first = units.iter().position(|u| u.1.is_some());
    let last = units.iter().rposition(|u| u.1.is_some());
    match (first, last) {
        (Some(f), Some(l)) => {
            let prefix: String = units[..f].iter().filter(|u| u.1.is_none()).map(|u| u.0).collect();
            let suffix: String = units[l + 1..].iter().filter(|u| u.1.is_none()).map(|u| u.0).collect();
            let chain = units.iter().any(|u| u.1.is_some_and(|lv| lv != own));
            (prefix, suffix, chain, true)
        }
        _ => (units.iter().map(|u| u.0).collect(), String::new(), false, false),
    }
}

fn field_kind(instr: &str) -> FieldKind {
    let mut toks = field_tokens(instr).into_iter();
    let Some(first) = toks.next() else { return FieldKind::Other };
    match first.to_ascii_uppercase().as_str() {
        "PAGE" => FieldKind::Page,
        "NUMPAGES" => FieldKind::NumPages,
        "HYPERLINK" => {
            let mut url = None;
            let mut anchor = None;
            let mut rest = toks.peekable();
            while let Some(t) = rest.next() {
                if t == "\\l" {
                    anchor = rest.next();
                } else if t.starts_with('\\') {
                    if matches!(t.as_str(), "\\o" | "\\t") {
                        rest.next();
                    }
                } else if url.is_none() {
                    url = Some(t);
                }
            }
            match (url, anchor) {
                (Some(u), Some(a)) => FieldKind::Link(format!("{u}#{a}")),
                (Some(u), None) => FieldKind::Link(u),
                (None, Some(a)) => FieldKind::Link(format!("#{a}")),
                (None, None) => FieldKind::Other,
            }
        }
        _ => FieldKind::Other,
    }
}

/// Field instruction words: quoted strings stay whole.
fn field_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' | '\u{201C}' | '\u{201D}' => {
                if quoted {
                    out.push(std::mem::take(&mut cur));
                }
                quoted = !quoted;
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum FieldKind {
    Other,
    Page,
    NumPages,
    Link(String),
}

impl FieldKind {
    /// The special character a page field becomes.
    fn special(&self) -> Option<char> {
        match self {
            FieldKind::Page => Some('\u{E010}'),
            FieldKind::NumPages => Some('\u{E011}'),
            _ => None,
        }
    }
}

// ---- Warnings -------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum W {
    Drawing,
    Floating,
    Metafile,
    BadImage,
    MissingImage,
    ImageCap,
    LinkedImage,
    TextBox,
    Object,
    Equation,
    NestedTable,
    Comment,
    BigPart,
    DamagedPart,
    AltChunk,
}

/// Counts what couldn't be brought in, said once per kind at the end.
#[derive(Default)]
struct Warn {
    counts: Vec<(W, usize)>,
}

impl Warn {
    fn add(&mut self, w: W) {
        match self.counts.iter_mut().find(|c| c.0 == w) {
            Some(c) => c.1 += 1,
            None => self.counts.push((w, 1)),
        }
    }

    fn messages(&self) -> Vec<String> {
        self.counts
            .iter()
            .map(|&(w, n)| {
                let (one, many) = match w {
                    W::Drawing => ("1 objeto de dibujo no se importó", "{} objetos de dibujo no se importaron"),
                    W::Floating => (
                        "1 imagen flotante se colocó en línea con el texto",
                        "{} imágenes flotantes se colocaron en línea con el texto",
                    ),
                    W::Metafile => ("1 imagen WMF/EMF no se importó", "{} imágenes WMF/EMF no se importaron"),
                    W::BadImage => (
                        "1 imagen en un formato no compatible no se importó",
                        "{} imágenes en formatos no compatibles no se importaron",
                    ),
                    W::MissingImage => (
                        "1 imagen no se encontró dentro del archivo",
                        "{} imágenes no se encontraron dentro del archivo",
                    ),
                    W::ImageCap => (
                        "1 imagen no se importó: las imágenes superan 256 MB",
                        "{} imágenes no se importaron: las imágenes superan 256 MB",
                    ),
                    W::LinkedImage => (
                        "1 imagen enlazada (fuera del archivo) no se importó",
                        "{} imágenes enlazadas (fuera del archivo) no se importaron",
                    ),
                    W::TextBox => (
                        "1 cuadro de texto se importó como párrafos normales",
                        "{} cuadros de texto se importaron como párrafos normales",
                    ),
                    W::Object => ("1 objeto incrustado no se importó", "{} objetos incrustados no se importaron"),
                    W::Equation => ("1 ecuación se importó como texto", "{} ecuaciones se importaron como texto"),
                    W::NestedTable => (
                        "1 tabla anidada se importó como texto de su celda",
                        "{} tablas anidadas se importaron como texto de sus celdas",
                    ),
                    W::Comment => ("1 comentario no se importó", "{} comentarios no se importaron"),
                    W::BigPart => (
                        "1 parte del archivo supera 64 MB y no se leyó",
                        "{} partes del archivo superan 64 MB y no se leyeron",
                    ),
                    W::DamagedPart => (
                        "1 parte dañada del archivo no se pudo leer",
                        "{} partes dañadas del archivo no se pudieron leer",
                    ),
                    W::AltChunk => (
                        "1 documento incrustado no se importó",
                        "{} documentos incrustados no se importaron",
                    ),
                };
                if n == 1 { one.to_string() } else { many.replace("{}", &n.to_string()) }
            })
            .collect()
    }
}

// ---- Pictures -------------------------------------------------------------------------------

#[derive(Default)]
struct Images {
    list: Vec<ImpImage>,
    total: usize,
    known: HashMap<String, usize>,
}

impl Images {
    fn key(src: &str, w: f64, h: f64) -> String {
        format!("{src}|{w:.2}|{h:.2}")
    }

    /// A picture already brought in from the same place at the same size.
    fn known(&self, src: &str, w: f64, h: f64) -> Option<usize> {
        self.known.get(&Self::key(src, w, h)).copied()
    }

    /// Adds a picture; metafiles and pictures past the size cap are left out with a warning.
    fn add(&mut self, warn: &mut Warn, src: Option<&str>, data: Vec<u8>, name: &str, w: f64, h: f64) -> Option<usize> {
        let w = if w.is_finite() && w > 0.0 { w } else { 0.0 };
        let h = if h.is_finite() && h > 0.0 { h } else { 0.0 };
        if let Some(i) = src.and_then(|s| self.known(s, w, h)) {
            return Some(i);
        }
        if data.is_empty() {
            warn.add(W::MissingImage);
            return None;
        }
        let ext = match sniff_image(&data) {
            Some(e) => e.to_string(),
            None => name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default(),
        };
        if matches!(ext.as_str(), "wmf" | "emf" | "wmz" | "emz" | "svm" | "pict" | "pct") {
            warn.add(W::Metafile);
            return None;
        }
        if ext.is_empty() || ext.len() > 5 {
            warn.add(W::BadImage);
            return None;
        }
        if self.total + data.len() > MAX_IMAGES {
            warn.add(W::ImageCap);
            return None;
        }
        self.total += data.len();
        self.list.push(ImpImage { data, ext, w, h });
        let i = self.list.len() - 1;
        if let Some(s) = src {
            self.known.insert(Self::key(s, w, h), i);
        }
        Some(i)
    }
}

/// The picture kind by its first bytes.
fn sniff_image(d: &[u8]) -> Option<&'static str> {
    if d.starts_with(b"\x89PNG") {
        Some("png")
    } else if d.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if d.starts_with(b"GIF8") {
        Some("gif")
    } else if d.starts_with(b"II*\0") || d.starts_with(b"MM\0*") {
        Some("tif")
    } else if d.len() > 12 && &d[0..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        Some("webp")
    } else if d.len() > 44 && d[0..4] == [1, 0, 0, 0] && &d[40..44] == b" EMF" {
        Some("emf")
    } else if d.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) || d.starts_with(&[1, 0, 9, 0]) || d.starts_with(&[2, 0, 9, 0]) {
        Some("wmf")
    } else if d.starts_with(b"VCLMTF") {
        Some("svm")
    } else if d.starts_with(b"BM") && d.len() > 26 {
        Some("bmp")
    } else if d.starts_with(b"%PDF") {
        Some("pdf")
    } else {
        let head = &d[..d.len().min(1024)];
        let text = String::from_utf8_lossy(head);
        (text.contains("<svg") || text.contains(":svg")).then_some("svg")
    }
}

fn is_raster(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "webp")
}

/// Standard or URL-safe base64; whitespace and anything unexpected is skipped.
fn base64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

// ---- Zip ------------------------------------------------------------------------------------

struct Zip<'a> {
    ar: zip::ZipArchive<Cursor<&'a [u8]>>,
    /// Lowercase names (OPC names are case-insensitive) to entry indexes.
    index: HashMap<String, usize>,
}

impl<'a> Zip<'a> {
    fn open(bytes: &'a [u8]) -> Option<Self> {
        let ar = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
        let mut index = HashMap::new();
        for (i, n) in ar.file_names().enumerate() {
            if let Ok(n) = n {
                index.entry(n.trim_start_matches('/').to_ascii_lowercase()).or_insert(i);
            }
        }
        Some(Zip { ar, index })
    }

    fn find(&self, name: &str) -> Option<usize> {
        let n = name.trim_start_matches('/').trim_start_matches("./").to_ascii_lowercase();
        self.index.get(&n).or_else(|| self.index.get(&percent_decode(&n))).copied()
    }

    fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// An entry's bytes; None when it's missing, damaged or over the size cap.
    fn read(&mut self, name: &str, warn: &mut Warn) -> Option<Vec<u8>> {
        let i = self.find(name)?;
        let Ok(mut f) = self.ar.by_index(i) else {
            warn.add(W::DamagedPart);
            return None;
        };
        if f.size() > MAX_ENTRY {
            warn.add(W::BigPart);
            return None;
        }
        let mut buf = Vec::with_capacity(f.size().min(MAX_ENTRY) as usize);
        if (&mut f).take(MAX_ENTRY + 1).read_to_end(&mut buf).is_err() {
            warn.add(W::DamagedPart);
            return None;
        }
        if buf.len() as u64 > MAX_ENTRY {
            warn.add(W::BigPart);
            return None;
        }
        Some(buf)
    }
}

fn percent_decode(s: &str) -> String {
    let hex = |c: u8| (c as char).to_digit(16).map(|v| v as u8);
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- XML ------------------------------------------------------------------------------------

/// XML bytes as text: UTF-8 (with or without BOM) or UTF-16 with BOM.
fn xml_string(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        utf16(rest, false)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        utf16(rest, true)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, String> {
    let opt = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 5_000_000, ..Default::default() };
    roxmltree::Document::parse_with_options(text, opt).map_err(|e| e.to_string())
}

fn local<'a>(n: &XNode<'a, '_>) -> &'a str {
    n.tag_name().name()
}

/// All the text inside an element.
fn all_text(n: XNode) -> String {
    n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect()
}

// ---- Code pages -----------------------------------------------------------------------------

fn utf16(b: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| if big_endian { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
        .collect();
    String::from_utf16_lossy(&units)
}

/// One byte in a single-byte code page (1252 when the page isn't one of those known).
fn codepage_char(cp: u32, b: u8) -> char {
    let v = if b < 0x80 {
        b as u16
    } else {
        match cp {
            1250 => CP1250_HI[(b - 0x80) as usize],
            1251 => CP1251_HI[(b - 0x80) as usize],
            10000 => MAC_ROMAN_HI[(b - 0x80) as usize],
            _ if b < 0xA0 => CP1252_80[(b - 0x80) as usize],
            _ => b as u16,
        }
    };
    char::from_u32(v as u32).unwrap_or('\u{FFFD}')
}

const CP1252_80: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D, 0x017D, 0x008F,
    0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];
const CP1250_HI: [u16; 128] = [
    0x20AC, 0x0081, 0x201A, 0x0083, 0x201E, 0x2026, 0x2020, 0x2021, 0x0088, 0x2030, 0x0160, 0x2039, 0x015A, 0x0164, 0x017D, 0x0179,
    0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x0098, 0x2122, 0x0161, 0x203A, 0x015B, 0x0165, 0x017E, 0x017A,
    0x00A0, 0x02C7, 0x02D8, 0x0141, 0x00A4, 0x0104, 0x00A6, 0x00A7, 0x00A8, 0x00A9, 0x015E, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x017B,
    0x00B0, 0x00B1, 0x02DB, 0x0142, 0x00B4, 0x00B5, 0x00B6, 0x00B7, 0x00B8, 0x0105, 0x015F, 0x00BB, 0x013D, 0x02DD, 0x013E, 0x017C,
    0x0154, 0x00C1, 0x00C2, 0x0102, 0x00C4, 0x0139, 0x0106, 0x00C7, 0x010C, 0x00C9, 0x0118, 0x00CB, 0x011A, 0x00CD, 0x00CE, 0x010E,
    0x0110, 0x0143, 0x0147, 0x00D3, 0x00D4, 0x0150, 0x00D6, 0x00D7, 0x0158, 0x016E, 0x00DA, 0x0170, 0x00DC, 0x00DD, 0x0162, 0x00DF,
    0x0155, 0x00E1, 0x00E2, 0x0103, 0x00E4, 0x013A, 0x0107, 0x00E7, 0x010D, 0x00E9, 0x0119, 0x00EB, 0x011B, 0x00ED, 0x00EE, 0x010F,
    0x0111, 0x0144, 0x0148, 0x00F3, 0x00F4, 0x0151, 0x00F6, 0x00F7, 0x0159, 0x016F, 0x00FA, 0x0171, 0x00FC, 0x00FD, 0x0163, 0x02D9,
];
const CP1251_HI: [u16; 128] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039, 0x040A, 0x040C, 0x040B, 0x040F,
    0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x0098, 0x2122, 0x0459, 0x203A, 0x045A, 0x045C, 0x045B, 0x045F,
    0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9, 0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407,
    0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7, 0x0451, 0x2116, 0x0454, 0x00BB, 0x0458, 0x0405, 0x0455, 0x0457,
    0x0410, 0x0411, 0x0412, 0x0413, 0x0414, 0x0415, 0x0416, 0x0417, 0x0418, 0x0419, 0x041A, 0x041B, 0x041C, 0x041D, 0x041E, 0x041F,
    0x0420, 0x0421, 0x0422, 0x0423, 0x0424, 0x0425, 0x0426, 0x0427, 0x0428, 0x0429, 0x042A, 0x042B, 0x042C, 0x042D, 0x042E, 0x042F,
    0x0430, 0x0431, 0x0432, 0x0433, 0x0434, 0x0435, 0x0436, 0x0437, 0x0438, 0x0439, 0x043A, 0x043B, 0x043C, 0x043D, 0x043E, 0x043F,
    0x0440, 0x0441, 0x0442, 0x0443, 0x0444, 0x0445, 0x0446, 0x0447, 0x0448, 0x0449, 0x044A, 0x044B, 0x044C, 0x044D, 0x044E, 0x044F,
];
const MAC_ROMAN_HI: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8,
    0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC,
    0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8,
    0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8,
    0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153,
    0x2013, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02,
    0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC, 0x00D3, 0x00D4,
    0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

// =================================================================================================
// TXT (also .text and .md)
// =================================================================================================

/// Plain text: one paragraph per line, no formatting; a form feed stays as a page break.
pub fn read_txt(bytes: &[u8]) -> Result<ImpDoc, String> {
    let text = decode_text(bytes);
    let mut doc = ImpDoc::default();
    let mut lines: Vec<&str> = text.split("\r\n").flat_map(|l| l.split(['\r', '\n'])).collect();
    if lines.len() > 1 && lines.last() == Some(&"") {
        lines.pop();
    }
    for line in lines {
        let clean: String = line
            .chars()
            .filter(|&c| c == '\t' || c == '\u{000C}' || !c.is_control())
            .collect();
        let mut p = ImpParagraph::default();
        if !clean.is_empty() {
            p.runs.push(ImpRun { text: clean, ..Default::default() });
        }
        doc.blocks.push(ImpBlock::Para(p));
    }
    Ok(doc)
}

/// UTF-8/UTF-16 by BOM; UTF-16 without BOM when zero bytes sit at alternating places;
/// valid UTF-8; else Windows-1252.
fn decode_text(b: &[u8]) -> String {
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, false);
    }
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, true);
    }
    let head = &b[..b.len().min(8192)];
    let pairs = head.len() / 2;
    if pairs >= 2 {
        let zero_odd = head.chunks_exact(2).filter(|c| c[1] == 0).count();
        let zero_even = head.chunks_exact(2).filter(|c| c[0] == 0).count();
        if zero_odd * 10 >= pairs * 3 && zero_even * 4 <= zero_odd {
            return utf16(b, false);
        }
        if zero_even * 10 >= pairs * 3 && zero_odd * 4 <= zero_even {
            return utf16(b, true);
        }
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| codepage_char(1252, c)).collect(),
    }
}

// =================================================================================================
// DOCX (WordprocessingML)
// =================================================================================================

const NS_W: [&str; 2] = [
    "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "http://purl.oclc.org/ooxml/wordprocessingml/main",
];
const NS_R: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const NS_MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const NS_DC: &str = "http://purl.org/dc/elements/1.1/";

fn w_ns(n: &XNode) -> bool {
    n.is_element() && n.tag_name().namespace().is_some_and(|ns| NS_W.contains(&ns))
}

fn is_w(n: &XNode, name: &str) -> bool {
    w_ns(n) && local(n) == name
}

/// A w: attribute (unqualified ones are accepted too, as some writers leave the prefix out).
fn wa<'a>(n: &XNode<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == name && a.namespace().is_none_or(|ns| NS_W.contains(&ns)))
        .map(|a| a.value())
}

fn ra<'a>(n: &XNode<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == name && a.namespace().is_some_and(|ns| NS_R.contains(&ns)))
        .map(|a| a.value())
}

fn wchild<'a, 'i>(n: XNode<'a, 'i>, name: &str) -> Option<XNode<'a, 'i>> {
    n.children().find(|c| is_w(c, name))
}

fn wval<'a>(n: XNode<'a, '_>, child: &str) -> Option<&'a str> {
    wchild(n, child).and_then(|c| wa(&c, "val"))
}

/// Toggle properties are on unless w:val says "0", "false" or "off".
fn on(n: &XNode) -> bool {
    !matches!(wa(n, "val"), Some("0" | "false" | "off" | "none"))
}

fn truthy(v: &str) -> bool {
    matches!(v, "1" | "true" | "on")
}

/// The branch of an mc:AlternateContent to read: the first Choice whose requirements are
/// understood here, else the Fallback.
fn mc_pick<'a, 'i>(n: XNode<'a, 'i>) -> Option<XNode<'a, 'i>> {
    const KNOWN: [&str; 10] = ["wps", "wpg", "wpc", "wp14", "w14", "w15", "w16se", "a14", "v", "w10"];
    let mut fallback = None;
    for c in n.children().filter(|c| c.is_element() && c.tag_name().namespace() == Some(NS_MC)) {
        match local(&c) {
            "Choice" => {
                let req = c.attribute("Requires").unwrap_or("");
                if req.split_whitespace().all(|r| KNOWN.contains(&r)) {
                    return Some(c);
                }
            }
            "Fallback" => fallback = Some(c),
            _ => {}
        }
    }
    fallback
}

fn is_mc_alt(n: &XNode) -> bool {
    n.is_element() && local(n) == "AlternateContent" && n.tag_name().namespace() == Some(NS_MC)
}

fn emu_pt(v: Option<&str>) -> f64 {
    v.and_then(num).map(|e| e / 12700.0).unwrap_or(0.0)
}

fn docx_align(v: &str) -> Option<ImpAlign> {
    Some(match v {
        "left" | "start" => ImpAlign::Left,
        "center" => ImpAlign::Center,
        "right" | "end" => ImpAlign::Right,
        "both" | "distribute" | "justify" | "lowKashida" | "mediumKashida" | "highKashida" | "thaiDistribute" => {
            ImpAlign::Justify
        }
        _ => return None,
    })
}

fn highlight_named(v: &str) -> Option<[u8; 3]> {
    Some(match v {
        "yellow" => [255, 255, 0],
        "green" => [0, 255, 0],
        "cyan" => [0, 255, 255],
        "magenta" => [255, 0, 255],
        "blue" => [0, 0, 255],
        "red" => [255, 0, 0],
        "darkBlue" => [0, 0, 128],
        "darkCyan" => [0, 128, 128],
        "darkGreen" => [0, 128, 0],
        "darkMagenta" => [128, 0, 128],
        "darkRed" => [128, 0, 0],
        "darkYellow" => [128, 128, 0],
        "darkGray" => [128, 128, 128],
        "lightGray" => [192, 192, 192],
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        _ => return None,
    })
}

/// A w:shd's colour: the pattern colour when solid, else the fill.
fn shd_color(n: &XNode) -> Option<[u8; 3]> {
    match wa(n, "val").unwrap_or("clear") {
        "nil" => None,
        "solid" => wa(n, "color").and_then(hex_rgb).or_else(|| wa(n, "fill").and_then(hex_rgb)),
        _ => wa(n, "fill").and_then(hex_rgb),
    }
}

/// "%1.%2." → placeholders by level (0-based).
fn docx_level_units(text: &str) -> Vec<(char, Option<u32>)> {
    let cs: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '%' && i + 1 < cs.len() && ('1'..='9').contains(&cs[i + 1]) {
            out.push(('%', Some(cs[i + 1] as u32 - '1' as u32)));
            i += 2;
        } else {
            out.push((cs[i], None));
            i += 1;
        }
    }
    out
}

/// "width:56.6pt;height:40pt" (a VML shape's style) → points.
fn vml_size(style: &str) -> (f64, f64) {
    let mut w = 0.0;
    let mut h = 0.0;
    for part in style.split(';') {
        if let Some((k, v)) = part.split_once(':') {
            match k.trim() {
                "width" => w = length_pt(v).unwrap_or(0.0),
                "height" => h = length_pt(v).unwrap_or(0.0),
                _ => {}
            }
        }
    }
    (w, h)
}

fn resolve_part(base_dir: &str, target: &str) -> String {
    let t = target.replace('\\', "/");
    let mut parts: Vec<&str> =
        if t.starts_with('/') { Vec::new() } else { base_dir.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in t.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

#[derive(Clone, Debug)]
struct Rel {
    target: String,
    external: bool,
    kind: String,
}

type Rels = HashMap<String, Rel>;

fn rel_of_kind(rels: &Rels, kind: &str) -> Option<String> {
    let mut found: Vec<(&String, &Rel)> = rels.iter().filter(|(_, r)| !r.external && r.kind == kind).collect();
    found.sort_by(|a, b| a.0.cmp(b.0));
    found.first().map(|(_, r)| r.target.clone())
}

#[derive(Clone, Debug)]
struct Lvl {
    fmt: String,
    text: String,
    start: Option<u32>,
    font: Option<String>,
    left: Option<f64>,
    hanging: Option<f64>,
}

#[derive(Default)]
struct AbsNum {
    levels: HashMap<u32, Lvl>,
    style_link: Option<String>,
}

#[derive(Default)]
struct NumInst {
    abs: String,
    starts: HashMap<u32, u32>,
    levels: HashMap<u32, Lvl>,
}

#[derive(Clone, Debug)]
enum TabOp {
    Set(ImpTab),
    Clear(f64),
}

fn apply_tab_ops(mut tabs: Vec<ImpTab>, ops: &[TabOp]) -> Vec<ImpTab> {
    for op in ops {
        match op {
            TabOp::Clear(p) => tabs.retain(|t| (t.pos - p).abs() > 0.5),
            TabOp::Set(t) => {
                tabs.retain(|x| (x.pos - t.pos).abs() > 0.5);
                tabs.push(t.clone());
            }
        }
    }
    tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    tabs
}

#[derive(Default)]
struct PPr {
    style: Option<String>,
    para: ImpPara,
    tabs: Option<Vec<TabOp>>,
    num_id: Option<String>,
    ilvl: Option<u32>,
    sect: bool,
}

struct DField {
    instr: String,
    result: bool,
    kind: FieldKind,
}

struct Docx<'z> {
    zip: Zip<'z>,
    warn: Warn,
    images: Images,
    minor_font: Option<String>,
    major_font: Option<String>,
    abs: HashMap<String, AbsNum>,
    nums: HashMap<String, NumInst>,
    /// Each style's own numPr, basedOn, and tab changes.
    style_num: HashMap<String, (Option<String>, Option<u32>)>,
    style_parent: HashMap<String, String>,
    style_tab_ops: HashMap<String, Vec<TabOp>>,
    style_tabs: HashMap<String, Vec<ImpTab>>,
    default_style: Option<String>,
    default_tabs: Vec<ImpTab>,
    /// Styles left out (Word's empty "Default Paragraph Font").
    skipped: HashSet<String>,
    foot: HashMap<String, Vec<ImpParagraph>>,
    endn: HashMap<String, Vec<ImpParagraph>>,
    notes: Vec<ImpNote>,
    /// Complex fields open at this point (they may span runs and paragraphs).
    fields: Vec<DField>,
    /// Text-box paragraphs waiting to follow the current paragraph.
    extra: Vec<ImpParagraph>,
    /// How each section starts ('p' new page, 'c' new column, None continuous).
    sect_starts: Vec<Option<char>>,
    sect_i: usize,
    pending_break: Option<char>,
}

/// Word documents (DOCX, DOCM, DOTX, DOTM).
pub fn read_docx(bytes: &[u8]) -> Result<ImpDoc, String> {
    let Some(zip) = Zip::open(bytes) else { return Err(not_zip("DOCX", bytes)) };
    let mut d = Docx {
        zip,
        warn: Warn::default(),
        images: Images::default(),
        minor_font: None,
        major_font: None,
        abs: HashMap::new(),
        nums: HashMap::new(),
        style_num: HashMap::new(),
        style_parent: HashMap::new(),
        style_tab_ops: HashMap::new(),
        style_tabs: HashMap::new(),
        default_style: None,
        default_tabs: Vec::new(),
        skipped: HashSet::new(),
        foot: HashMap::new(),
        endn: HashMap::new(),
        notes: Vec::new(),
        fields: Vec::new(),
        extra: Vec::new(),
        sect_starts: Vec::new(),
        sect_i: 0,
        pending_break: None,
    };
    let root_rels = d.rels_of("");
    let main = rel_of_kind(&root_rels, "officeDocument")
        .filter(|p| d.zip.has(p))
        .unwrap_or_else(|| "word/document.xml".into());
    let Some(main_bytes) = d.zip.read(&main, &mut d.warn) else {
        if d.zip.has("content.xml") {
            return read_odt(bytes);
        }
        if d.zip.has("xl/workbook.xml") {
            return Err("Este archivo es una hoja de cálculo de Excel, no un documento de texto.".into());
        }
        if d.zip.has("ppt/presentation.xml") {
            return Err("Este archivo es una presentación de PowerPoint, no un documento de texto.".into());
        }
        return Err("El archivo DOCX está dañado: no tiene word/document.xml.".into());
    };
    let text = xml_string(&main_bytes);
    drop(main_bytes);
    let x = parse_xml(&text)
        .map_err(|e| format!("El archivo DOCX está dañado: word/document.xml no se puede leer ({e})."))?;
    let body = wchild(x.root_element(), "body")
        .ok_or("El archivo DOCX está dañado: word/document.xml no tiene el cuerpo del documento.")?;
    let rels = d.rels_of(&main);
    let mut doc = ImpDoc::default();

    if let Some(p) = rel_of_kind(&rels, "theme") {
        d.read_theme(&p);
    }
    let styles_part = rel_of_kind(&rels, "styles")
        .or_else(|| d.zip.has("word/styles.xml").then(|| "word/styles.xml".to_string()));
    if let Some(p) = styles_part {
        d.read_styles(&p, &mut doc);
    }
    if doc.default_chars.size.is_none() {
        doc.default_chars.size = Some(10.0);
    }
    if let Some(p) = rel_of_kind(&rels, "numbering") {
        d.read_numbering(&p);
    }
    for st in doc.styles.iter_mut() {
        if let Some((Some(id), ilvl)) = d.style_num.get(&st.id) {
            if id != "0" {
                st.list = d.list_for(id, ilvl.unwrap_or(0));
            }
        }
    }
    if let Some(p) = rel_of_kind(&rels, "footnotes") {
        d.foot = d.read_notes(&p);
    }
    if let Some(p) = rel_of_kind(&rels, "endnotes") {
        d.endn = d.read_notes(&p);
    }

    // Sections in order: a paragraph's sectPr ends its section; the body's own is the last.
    let sects: Vec<XNode> = body
        .descendants()
        .filter(|n| {
            is_w(n, "sectPr")
                && n.parent().is_some_and(|p| {
                    is_w(&p, "body") || (is_w(&p, "pPr") && p.parent().is_some_and(|pp| is_w(&pp, "p")))
                })
        })
        .collect();
    d.sect_starts = sects
        .iter()
        .map(|s| match wval(*s, "type") {
            Some("continuous") => None,
            Some("nextColumn") => Some('c'),
            _ => Some('p'),
        })
        .collect();
    d.fields.clear();
    d.blocks(body, &rels, &mut doc.blocks, 0);

    if let Some(last) = sects.last() {
        doc.page = docx_page(*last);
    }
    if let Some(first) = sects.first() {
        d.pending_break = None;
        doc.header = d.header_footer(*first, &rels, "headerReference");
        doc.footer = d.header_footer(*first, &rels, "footerReference");
    }
    doc.title = d.core_title(&root_rels);
    doc.notes = std::mem::take(&mut d.notes);
    doc.images = std::mem::take(&mut d.images.list);
    translate_styles(&mut doc.styles);
    doc.warnings = d.warn.messages();
    Ok(doc)
}

fn docx_page(s: XNode) -> Option<ImpPage> {
    let sz = wchild(s, "pgSz")?;
    let w = wa(&sz, "w").and_then(twips)?;
    let h = wa(&sz, "h").and_then(twips)?;
    let mut page = ImpPage { w, h, margins: [72.0; 4], columns: 1, gutter: 36.0 };
    if let Some(m) = wchild(s, "pgMar") {
        for (i, k) in ["top", "right", "bottom", "left"].iter().enumerate() {
            if let Some(v) = wa(&m, k).and_then(twips) {
                page.margins[i] = v.abs();
            }
        }
    }
    if let Some(c) = wchild(s, "cols") {
        if let Some(n) = wa(&c, "num").and_then(num_u32) {
            page.columns = n.clamp(1, 20);
        }
        if let Some(g) = wa(&c, "space").and_then(twips) {
            page.gutter = g;
        }
    }
    Some(page)
}

fn lvl_def(l: XNode) -> Lvl {
    let fmt = wval(l, "numFmt")
        .or_else(|| {
            l.descendants()
                .find(|d| is_w(d, "numFmt") && d.ancestors().any(|a| a.is_element() && local(&a) == "Fallback"))
                .and_then(|d| wa(&d, "val"))
        })
        .unwrap_or("decimal")
        .to_string();
    let font = wchild(l, "rPr")
        .and_then(|r| wchild(r, "rFonts"))
        .and_then(|f| wa(&f, "ascii").or_else(|| wa(&f, "hAnsi")))
        .map(String::from);
    let ind = wchild(l, "pPr").and_then(|p| wchild(p, "ind"));
    let left = ind.and_then(|i| wa(&i, "left").or_else(|| wa(&i, "start"))).and_then(twips);
    let hanging =
        ind.and_then(|i| wa(&i, "hanging").and_then(twips).or_else(|| wa(&i, "firstLine").and_then(twips).map(|v| -v)));
    Lvl {
        fmt,
        text: wval(l, "lvlText").unwrap_or("").to_string(),
        start: wval(l, "start").and_then(num_u32),
        font,
        left,
        hanging,
    }
}

fn tab_ops(tabs: XNode) -> Vec<TabOp> {
    let mut out = Vec::new();
    for t in tabs.children().filter(|c| is_w(c, "tab")) {
        let Some(pos) = wa(&t, "pos").and_then(twips) else { continue };
        let kind = match wa(&t, "val").unwrap_or("left") {
            "clear" => {
                out.push(TabOp::Clear(pos));
                continue;
            }
            "bar" => continue,
            "center" => ImpTabKind::Center,
            "right" | "end" => ImpTabKind::Right,
            "decimal" => ImpTabKind::Decimal,
            _ => ImpTabKind::Left,
        };
        let leader = match wa(&t, "leader") {
            Some("dot") => Some('.'),
            Some("hyphen") => Some('-'),
            Some("underscore" | "heavy") => Some('_'),
            Some("middleDot") => Some('·'),
            _ => None,
        };
        out.push(TabOp::Set(ImpTab { pos, kind, leader }));
    }
    out
}

fn hyperlink_target(h: XNode, rels: &Rels) -> Option<String> {
    let anchor = wa(&h, "anchor").filter(|a| !a.is_empty());
    let url = ra(&h, "id").and_then(|id| rels.get(id)).map(|r| r.target.clone());
    match (url, anchor) {
        (Some(u), Some(a)) => Some(format!("{u}#{a}")),
        (Some(u), None) => Some(u),
        (None, Some(a)) => Some(format!("#{a}")),
        (None, None) => None,
    }
}

/// A picture's own size inside a group (its a:xfrm/a:ext), points.
fn blip_size(blip: XNode) -> Option<(f64, f64)> {
    let pic = blip.ancestors().find(|a| a.is_element() && local(a) == "pic")?;
    let ext = pic.descendants().find(|d| d.is_element() && local(d) == "ext" && d.attribute("cx").is_some())?;
    Some((emu_pt(ext.attribute("cx")), emu_pt(ext.attribute("cy"))))
}

/// The text boxes in a drawing, leaving out boxes nested inside them.
fn outer_text_boxes<'a, 'i>(n: XNode<'a, 'i>) -> Vec<XNode<'a, 'i>> {
    n.descendants()
        .filter(|d| is_w(d, "txbxContent"))
        .filter(|d| !d.ancestors().skip(1).take_while(|a| *a != n).any(|a| is_w(&a, "txbxContent")))
        .collect()
}

/// Rows of a table or cells of a row, looking through content controls and custom XML.
fn w_collect<'a, 'i>(n: XNode<'a, 'i>, name: &str, out: &mut Vec<XNode<'a, 'i>>, depth: usize) {
    for c in n.children().filter(|c| w_ns(c)) {
        if local(&c) == name {
            out.push(c);
        } else if depth < 8 && matches!(local(&c), "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo") {
            w_collect(c, name, out, depth + 1);
        }
    }
}

impl Docx<'_> {
    fn part_text(&mut self, part: &str) -> Option<String> {
        self.zip.read(part, &mut self.warn).map(|b| xml_string(&b))
    }

    /// A part's relationships (targets inside the package made absolute).
    fn rels_of(&mut self, part: &str) -> Rels {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let name = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let mut out = Rels::new();
        let Some(text) = self.part_text(&name) else { return out };
        let Ok(x) = parse_xml(&text) else {
            self.warn.add(W::DamagedPart);
            return out;
        };
        for r in x.root_element().children().filter(|c| c.is_element() && local(c) == "Relationship") {
            let (Some(id), Some(target)) = (r.attribute("Id"), r.attribute("Target")) else { continue };
            let external = r.attribute("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External"));
            let kind = r.attribute("Type").unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            let target = if external { target.to_string() } else { resolve_part(dir, target) };
            out.insert(id.to_string(), Rel { target, external, kind });
        }
        out
    }

    fn read_theme(&mut self, part: &str) {
        let Some(text) = self.part_text(part) else { return };
        let Ok(x) = parse_xml(&text) else { return };
        for n in x.descendants().filter(|n| n.is_element()) {
            let major = match local(&n) {
                "majorFont" => true,
                "minorFont" => false,
                _ => continue,
            };
            let face = n
                .children()
                .find(|c| c.is_element() && local(c) == "latin")
                .and_then(|c| c.attribute("typeface"))
                .filter(|f| !f.is_empty())
                .map(String::from);
            if major {
                self.major_font = face;
            } else {
                self.minor_font = face;
            }
        }
    }

    fn read_styles(&mut self, part: &str, doc: &mut ImpDoc) {
        let Some(text) = self.part_text(part) else { return };
        let Ok(x) = parse_xml(&text) else {
            self.warn.add(W::DamagedPart);
            return;
        };
        let root = x.root_element();
        if let Some(dd) = wchild(root, "docDefaults") {
            if let Some(rpr) = wchild(dd, "rPrDefault").and_then(|n| wchild(n, "rPr")) {
                doc.default_chars = self.rpr(rpr).1;
            }
            if let Some(ppr) = wchild(dd, "pPrDefault").and_then(|n| wchild(n, "pPr")) {
                let p = self.ppr(ppr);
                if let Some(ops) = &p.tabs {
                    self.default_tabs = apply_tab_ops(Vec::new(), ops);
                }
                doc.default_para = p.para;
                doc.default_para.tabs = None;
            }
        }
        for s in root.children().filter(|n| is_w(n, "style")) {
            let kind = match wa(&s, "type") {
                Some("paragraph") => ImpStyleKind::Paragraph,
                Some("character") => ImpStyleKind::Character,
                _ => continue,
            };
            let Some(id) = wa(&s, "styleId").filter(|i| !i.is_empty()) else { continue };
            let name = wval(s, "name").unwrap_or(id).to_string();
            if kind == ImpStyleKind::Character && name.eq_ignore_ascii_case("Default Paragraph Font") {
                self.skipped.insert(id.to_string());
                continue;
            }
            let mut st = ImpStyle {
                id: id.to_string(),
                name,
                kind,
                based_on: wval(s, "basedOn").map(String::from),
                next: wval(s, "next").map(String::from),
                para: ImpPara::default(),
                chars: ImpChar::default(),
                list: None,
                is_default: kind == ImpStyleKind::Paragraph && wa(&s, "default").is_some_and(truthy),
            };
            if st.is_default && self.default_style.is_none() {
                self.default_style = Some(st.id.clone());
            }
            if let Some(ppr) = wchild(s, "pPr") {
                let p = self.ppr(ppr);
                st.para = p.para;
                if let Some(ops) = p.tabs {
                    self.style_tab_ops.insert(st.id.clone(), ops);
                }
                if p.num_id.is_some() || p.ilvl.is_some() {
                    self.style_num.insert(st.id.clone(), (p.num_id, p.ilvl));
                }
            }
            if let Some(rpr) = wchild(s, "rPr") {
                st.chars = self.rpr(rpr).1;
            }
            if st.para.outline_level.is_none() && kind == ImpStyleKind::Paragraph {
                st.para.outline_level = heading_level(&st.name);
            }
            if let Some(b) = &st.based_on {
                self.style_parent.insert(st.id.clone(), b.clone());
            }
            doc.styles.push(st);
        }
        // LibreOffice doesn't mark Word's "Normal" as the default; take it by name then.
        if self.default_style.is_none() {
            if let Some(st) = doc.styles.iter_mut().find(|s| {
                s.kind == ImpStyleKind::Paragraph && (s.id == "Normal" || s.name.eq_ignore_ascii_case("normal"))
            }) {
                st.is_default = true;
                self.default_style = Some(st.id.clone());
            }
        }
        let ids: HashSet<String> = doc.styles.iter().map(|s| s.id.clone()).collect();
        for st in doc.styles.iter_mut() {
            if st.based_on.as_ref().is_some_and(|b| !ids.contains(b) || b == &st.id) {
                st.based_on = None;
            }
            if st.next.as_ref().is_some_and(|b| !ids.contains(b)) {
                st.next = None;
            }
            if self.style_tab_ops.contains_key(&st.id) {
                let id = st.id.clone();
                st.para.tabs = Some(self.resolve_tabs(&id, 0));
            }
        }
    }

    /// A style's tab stops with everything it inherits.
    fn resolve_tabs(&mut self, id: &str, depth: usize) -> Vec<ImpTab> {
        if let Some(t) = self.style_tabs.get(id) {
            return t.clone();
        }
        let base = match self.style_parent.get(id).cloned() {
            Some(p) if depth < 12 && p != id => self.resolve_tabs(&p, depth + 1),
            _ => self.default_tabs.clone(),
        };
        let tabs = match self.style_tab_ops.get(id) {
            Some(ops) => apply_tab_ops(base, ops),
            None => base,
        };
        self.style_tabs.insert(id.to_string(), tabs.clone());
        tabs
    }

    /// The numbering a style puts on paragraphs, looking through what it's based on.
    fn style_num_chain(&self, style: Option<&str>) -> (Option<String>, Option<u32>) {
        let mut cur = style.map(String::from);
        let (mut id, mut lvl) = (None, None);
        for _ in 0..12 {
            let Some(s) = cur else { break };
            if let Some((i, l)) = self.style_num.get(&s) {
                id = id.or(i.clone());
                lvl = lvl.or(*l);
            }
            if id.is_some() && lvl.is_some() {
                break;
            }
            cur = self.style_parent.get(&s).cloned();
        }
        (id, lvl)
    }

    fn read_numbering(&mut self, part: &str) {
        let Some(text) = self.part_text(part) else { return };
        let Ok(x) = parse_xml(&text) else {
            self.warn.add(W::DamagedPart);
            return;
        };
        for n in x.root_element().children().filter(|c| w_ns(c)) {
            match local(&n) {
                "abstractNum" => {
                    let Some(id) = wa(&n, "abstractNumId") else { continue };
                    let mut a = AbsNum { style_link: wval(n, "numStyleLink").map(String::from), ..Default::default() };
                    for l in n.children().filter(|c| is_w(c, "lvl")) {
                        let ilvl = wa(&l, "ilvl").and_then(num_u32).unwrap_or(0);
                        a.levels.insert(ilvl, lvl_def(l));
                    }
                    self.abs.insert(id.to_string(), a);
                }
                "num" => {
                    let Some(id) = wa(&n, "numId") else { continue };
                    let mut inst =
                        NumInst { abs: wval(n, "abstractNumId").unwrap_or("").to_string(), ..Default::default() };
                    for o in n.children().filter(|c| is_w(c, "lvlOverride")) {
                        let ilvl = wa(&o, "ilvl").and_then(num_u32).unwrap_or(0);
                        if let Some(s) = wval(o, "startOverride").and_then(num_u32) {
                            inst.starts.insert(ilvl, s);
                        }
                        if let Some(l) = wchild(o, "lvl") {
                            inst.levels.insert(ilvl, lvl_def(l));
                        }
                    }
                    self.nums.insert(id.to_string(), inst);
                }
                _ => {}
            }
        }
    }

    fn list_for(&self, num_id: &str, ilvl: u32) -> Option<ImpList> {
        let inst = self.nums.get(num_id)?;
        let mut abs = self.abs.get(&inst.abs)?;
        // A list that only points at a numbering style takes that style's numbering.
        for _ in 0..4 {
            let Some(link) = &abs.style_link else { break };
            let next = self
                .style_num
                .get(link)
                .and_then(|(nid, _)| nid.as_ref())
                .and_then(|nid| self.nums.get(nid))
                .and_then(|i| self.abs.get(&i.abs));
            match next {
                Some(n) if !std::ptr::eq(n, abs) => abs = n,
                _ => break,
            }
        }
        let ilvl = ilvl.min(8);
        let lvl = inst.levels.get(&ilvl).or_else(|| abs.levels.get(&ilvl))?;
        let start = inst.starts.get(&ilvl).copied().or(lvl.start).unwrap_or(0);
        let units = docx_level_units(&lvl.text);
        let (mut prefix, mut suffix, mut chain, has_num) = split_number_template(&units, ilvl);
        let kind = match lvl.fmt.as_str() {
            "bullet" => ImpListKind::Bullet(bullet_text(&lvl.text, lvl.font.as_deref())),
            "none" => ImpListKind::Bullet(units.iter().filter(|u| u.1.is_none()).map(|u| u.0).collect()),
            _ if !has_num => ImpListKind::Bullet(prefix.clone()),
            f => ImpListKind::Number(match f {
                "lowerLetter" => ImpNumFmt::LowerAlpha,
                "upperLetter" => ImpNumFmt::UpperAlpha,
                "lowerRoman" => ImpNumFmt::LowerRoman,
                "upperRoman" => ImpNumFmt::UpperRoman,
                _ => ImpNumFmt::Decimal,
            }),
        };
        if matches!(kind, ImpListKind::Bullet(_)) {
            prefix.clear();
            suffix.clear();
            chain = false;
        }
        Some(ImpList {
            id: num_id.to_string(),
            level: ilvl,
            kind,
            start,
            chain,
            suffix,
            prefix,
            left: lvl.left,
            hanging: lvl.hanging,
        })
    }

    fn read_notes(&mut self, part: &str) -> HashMap<String, Vec<ImpParagraph>> {
        let mut out = HashMap::new();
        let Some(text) = self.part_text(part) else { return out };
        let Ok(x) = parse_xml(&text) else {
            self.warn.add(W::DamagedPart);
            return out;
        };
        let rels = self.rels_of(part);
        for n in x.root_element().children().filter(|c| is_w(c, "footnote") || is_w(c, "endnote")) {
            if matches!(wa(&n, "type"), Some("separator" | "continuationSeparator" | "continuationNotice")) {
                continue;
            }
            let Some(id) = wa(&n, "id") else { continue };
            self.fields.clear();
            let mut blocks = Vec::new();
            self.blocks(n, &rels, &mut blocks, 1);
            let mut paras = Vec::new();
            flatten(blocks, &mut paras);
            trim_note_start(&mut paras);
            out.insert(id.to_string(), paras);
        }
        self.fields.clear();
        out
    }

    fn header_footer(&mut self, sect: XNode, rels: &Rels, kind: &str) -> Vec<ImpParagraph> {
        let refs: Vec<XNode> = sect.children().filter(|c| is_w(c, kind)).collect();
        let chosen = refs.iter().find(|r| wa(r, "type") == Some("default")).or(refs.first());
        let Some(rel) = chosen.and_then(|r| ra(r, "id")).and_then(|id| rels.get(id)) else { return Vec::new() };
        if rel.external {
            return Vec::new();
        }
        let part = rel.target.clone();
        let Some(text) = self.part_text(&part) else { return Vec::new() };
        let Ok(x) = parse_xml(&text) else {
            self.warn.add(W::DamagedPart);
            return Vec::new();
        };
        let prels = self.rels_of(&part);
        self.fields.clear();
        let mut blocks = Vec::new();
        self.blocks(x.root_element(), &prels, &mut blocks, 1);
        self.fields.clear();
        let mut out = Vec::new();
        flatten(blocks, &mut out);
        out
    }

    fn core_title(&mut self, root_rels: &Rels) -> Option<String> {
        let part = rel_of_kind(root_rels, "core-properties").unwrap_or_else(|| "docProps/core.xml".into());
        let text = self.part_text(&part)?;
        let x = parse_xml(&text).ok()?;
        let t = x
            .descendants()
            .find(|n| n.is_element() && local(n) == "title" && n.tag_name().namespace() == Some(NS_DC))?;
        let s = all_text(t).trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    // ---- Formatting ----

    fn font_of(&self, f: &XNode) -> Option<String> {
        let theme = wa(f, "asciiTheme").or_else(|| wa(f, "hAnsiTheme")).and_then(|t| {
            if t.starts_with("major") {
                self.major_font.clone()
            } else if t.starts_with("minor") {
                self.minor_font.clone()
            } else {
                None
            }
        });
        theme.or_else(|| wa(f, "ascii").or_else(|| wa(f, "hAnsi")).filter(|s| !s.is_empty()).map(String::from))
    }

    /// Run properties: (character style, formatting).
    fn rpr(&self, rpr: XNode) -> (Option<String>, ImpChar) {
        let mut c = ImpChar::default();
        let mut style = None;
        let mut highlight = None;
        let mut shd = None;
        let mut strike: Option<bool> = None;
        for n in rpr.children().filter(|n| w_ns(n)) {
            match local(&n) {
                "rStyle" => style = wa(&n, "val").map(String::from),
                "rFonts" => {
                    if let Some(f) = self.font_of(&n) {
                        c.font = Some(f);
                    }
                }
                "b" => c.bold = Some(on(&n)),
                "i" => c.italic = Some(on(&n)),
                "caps" => c.caps = Some(on(&n)),
                "smallCaps" => c.small_caps = Some(on(&n)),
                "strike" | "dstrike" => {
                    let v = on(&n);
                    strike = Some(strike.map_or(v, |s| s || v));
                }
                "vanish" => c.hidden = Some(on(&n)),
                "u" => {
                    let (u, d) = match wa(&n, "val").unwrap_or("single") {
                        "none" | "0" | "false" => (false, false),
                        "double" => (true, true),
                        _ => (true, false),
                    };
                    c.underline = Some(u);
                    c.double_underline = Some(d);
                }
                "vertAlign" => {
                    c.position = match wa(&n, "val") {
                        Some("superscript") => Some(1),
                        Some("subscript") => Some(-1),
                        Some("baseline") => Some(0),
                        _ => c.position,
                    }
                }
                "color" => {
                    if let Some(rgb) = wa(&n, "val").and_then(hex_rgb) {
                        c.color = Some(rgb);
                    }
                }
                "highlight" => highlight = Some(highlight_named(wa(&n, "val").unwrap_or("none"))),
                "shd" => shd = shd_color(&n),
                "sz" => c.size = wa(&n, "val").and_then(num).map(|v| v / 2.0).filter(|v| *v > 0.0),
                "spacing" => c.spacing = wa(&n, "val").and_then(twips),
                "position" => c.raise = wa(&n, "val").and_then(num).map(|v| v / 2.0),
                "w" => c.hscale = wa(&n, "val").and_then(|v| num(v.trim_end_matches('%'))),
                "lang" => c.lang = wa(&n, "val").filter(|v| !v.is_empty()).map(String::from),
                _ => {}
            }
        }
        c.strike = strike;
        c.highlight = highlight.or(shd.map(Some));
        (style, c)
    }

    /// Paragraph properties.
    fn ppr(&self, ppr: XNode) -> PPr {
        let mut out = PPr::default();
        let mut p = ImpPara::default();
        for c in ppr.children().filter(|c| w_ns(c)) {
            match local(&c) {
                "pStyle" => out.style = wa(&c, "val").map(String::from),
                "jc" => p.align = wa(&c, "val").and_then(docx_align),
                "ind" => {
                    if let Some(v) = wa(&c, "left").or_else(|| wa(&c, "start")).and_then(twips) {
                        p.left = Some(v);
                    }
                    if let Some(v) = wa(&c, "right").or_else(|| wa(&c, "end")).and_then(twips) {
                        p.right = Some(v);
                    }
                    if let Some(v) = wa(&c, "hanging").and_then(twips) {
                        p.first = Some(0.0 - v);
                    } else if let Some(v) = wa(&c, "firstLine").or_else(|| wa(&c, "first-line")).and_then(twips) {
                        p.first = Some(v);
                    }
                }
                "spacing" => {
                    if let Some(v) = wa(&c, "before").and_then(twips) {
                        p.before = Some(v);
                    }
                    if let Some(v) = wa(&c, "after").and_then(twips) {
                        p.after = Some(v);
                    }
                    if wa(&c, "beforeAutospacing").is_some_and(truthy) {
                        p.before = Some(14.0);
                    }
                    if wa(&c, "afterAutospacing").is_some_and(truthy) {
                        p.after = Some(14.0);
                    }
                    if let Some(l) = wa(&c, "line").and_then(num) {
                        p.line = Some(match wa(&c, "lineRule") {
                            Some("exact") => ImpLine::Exact(l.abs() / 20.0),
                            Some("atLeast") => ImpLine::AtLeast(l / 20.0),
                            _ => ImpLine::Multiple(l / 240.0),
                        });
                    }
                }
                "keepNext" => p.keep_next = Some(on(&c)),
                "keepLines" => p.keep_together = Some(on(&c)),
                "pageBreakBefore" => p.page_break_before = Some(on(&c)),
                "widowControl" => p.widow_control = Some(on(&c)),
                "tabs" => out.tabs = Some(tab_ops(c)),
                "shd" => p.shading = shd_color(&c),
                "numPr" => {
                    out.num_id = wval(c, "numId").map(String::from);
                    out.ilvl = wval(c, "ilvl").and_then(num_u32);
                }
                "outlineLvl" => {
                    p.outline_level = wa(&c, "val").and_then(num_u32).filter(|v| *v < 9).map(|v| v as u8)
                }
                "sectPr" => out.sect = true,
                _ => {}
            }
        }
        out.para = p;
        out
    }

    // ---- Content ----

    fn blocks(&mut self, parent: XNode, rels: &Rels, out: &mut Vec<ImpBlock>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in parent.children().filter(|c| c.is_element()) {
            if is_mc_alt(&c) {
                if let Some(ch) = mc_pick(c) {
                    self.blocks(ch, rels, out, depth + 1);
                }
                continue;
            }
            if !w_ns(&c) {
                continue;
            }
            match local(&c) {
                "p" => {
                    let saved = std::mem::take(&mut self.extra);
                    let (mut p, sect) = self.paragraph(c, rels, depth);
                    match self.pending_break.take() {
                        Some('c') => p.fmt.column_break_before = Some(true),
                        Some(_) => p.fmt.page_break_before = Some(true),
                        None => {}
                    }
                    out.push(ImpBlock::Para(p));
                    let extra = std::mem::replace(&mut self.extra, saved);
                    out.extend(extra.into_iter().map(ImpBlock::Para));
                    if sect {
                        self.sect_i += 1;
                        self.pending_break = self.sect_starts.get(self.sect_i).copied().flatten();
                    }
                }
                "tbl" => {
                    let t = self.table(c, rels, depth + 1);
                    out.push(ImpBlock::Table(t));
                }
                "sdt" => {
                    if let Some(sc) = wchild(c, "sdtContent") {
                        self.blocks(sc, rels, out, depth + 1);
                    }
                }
                "customXml" | "ins" | "moveTo" | "smartTag" => self.blocks(c, rels, out, depth + 1),
                "altChunk" => self.warn.add(W::AltChunk),
                _ => {}
            }
        }
    }

    /// A paragraph, and whether it ends a section.
    fn paragraph(&mut self, p: XNode, rels: &Rels, depth: usize) -> (ImpParagraph, bool) {
        let mut para = ImpParagraph::default();
        let mut sect = false;
        if let Some(ppr) = wchild(p, "pPr") {
            let pp = self.ppr(ppr);
            sect = pp.sect;
            para.style = pp.style.filter(|s| !self.skipped.contains(s));
            para.fmt = pp.para;
            let style_id = para.style.clone().or_else(|| self.default_style.clone());
            if let Some(ops) = pp.tabs {
                let base = match &style_id {
                    Some(id) => self.resolve_tabs(id, 0),
                    None => self.default_tabs.clone(),
                };
                para.fmt.tabs = Some(apply_tab_ops(base, &ops));
            }
            if pp.num_id.is_some() || pp.ilvl.is_some() {
                let (sid, slvl) = self.style_num_chain(style_id.as_deref());
                let ilvl = pp.ilvl.or(slvl).unwrap_or(0);
                match pp.num_id.or(sid) {
                    Some(id) if id == "0" => para.no_list = true,
                    Some(id) => para.list = self.list_for(&id, ilvl),
                    None => {}
                }
            }
        }
        let mut runs = Vec::new();
        self.inline(p, rels, &mut runs, None, depth + 1);
        // A field still waiting for its instruction can't go on past the paragraph.
        self.fields.retain(|f| f.result);
        para.runs = runs;
        (para, sect)
    }

    fn visible(&self) -> bool {
        self.fields.iter().all(|f| f.result && f.kind.special().is_none())
    }

    fn field_link(&self) -> Option<String> {
        self.fields.iter().rev().find_map(|f| match &f.kind {
            FieldKind::Link(u) if f.result => Some(u.clone()),
            _ => None,
        })
    }

    fn out_text(&self, runs: &mut Vec<ImpRun>, text: &str, style: Option<&str>, fmt: &ImpChar, link: Option<&str>) {
        if !self.visible() {
            return;
        }
        let flink = self.field_link();
        push_text(runs, text, style, fmt, flink.as_deref().or(link));
    }

    fn inline(&mut self, parent: XNode, rels: &Rels, runs: &mut Vec<ImpRun>, link: Option<&str>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in parent.children().filter(|c| c.is_element()) {
            if is_mc_alt(&c) {
                if let Some(ch) = mc_pick(c) {
                    self.inline(ch, rels, runs, link, depth + 1);
                }
                continue;
            }
            if c.tag_name().namespace() == Some(NS_MATH) && matches!(local(&c), "oMath" | "oMathPara") {
                let t: String = c
                    .descendants()
                    .filter(|d| d.is_element() && local(d) == "t" && d.tag_name().namespace() == Some(NS_MATH))
                    .map(all_text)
                    .collect();
                self.out_text(runs, &t, None, &ImpChar::default(), link);
                self.warn.add(W::Equation);
                continue;
            }
            if !w_ns(&c) {
                continue;
            }
            match local(&c) {
                "r" => {
                    let (style, fmt) = wchild(c, "rPr").map(|p| self.rpr(p)).unwrap_or_default();
                    let style = style.filter(|s| !self.skipped.contains(s));
                    self.run_content(c, rels, runs, style.as_deref(), &fmt, link, depth + 1);
                }
                "hyperlink" => {
                    let target = hyperlink_target(c, rels);
                    self.inline(c, rels, runs, target.as_deref().or(link), depth + 1);
                }
                "fldSimple" => {
                    let kind = field_kind(wa(&c, "instr").unwrap_or(""));
                    if let Some(ch) = kind.special() {
                        let (st, fmt) = c
                            .children()
                            .find(|r| is_w(r, "r"))
                            .and_then(|r| wchild(r, "rPr"))
                            .map(|rp| self.rpr(rp))
                            .unwrap_or_default();
                        self.out_text(runs, &ch.to_string(), st.as_deref(), &fmt, link);
                    } else if let FieldKind::Link(u) = &kind {
                        self.inline(c, rels, runs, Some(u), depth + 1);
                    } else {
                        self.inline(c, rels, runs, link, depth + 1);
                    }
                }
                "sdt" => {
                    if let Some(sc) = wchild(c, "sdtContent") {
                        self.inline(sc, rels, runs, link, depth + 1);
                    }
                }
                "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" => {
                    self.inline(c, rels, runs, link, depth + 1)
                }
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_content(
        &mut self,
        r: XNode,
        rels: &Rels,
        runs: &mut Vec<ImpRun>,
        style: Option<&str>,
        fmt: &ImpChar,
        link: Option<&str>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in r.children().filter(|c| c.is_element()) {
            if is_mc_alt(&c) {
                if let Some(ch) = mc_pick(c) {
                    self.run_content(ch, rels, runs, style, fmt, link, depth + 1);
                }
                continue;
            }
            if !w_ns(&c) {
                continue;
            }
            let special: Option<&str> = match local(&c) {
                "tab" | "ptab" => Some("\t"),
                "br" => Some(match wa(&c, "type") {
                    Some("page") => "\u{000C}",
                    Some("column") => "\u{E000}",
                    _ => "\u{2028}",
                }),
                "cr" => Some("\u{2028}"),
                "noBreakHyphen" => Some("\u{2011}"),
                "softHyphen" => Some("\u{00AD}"),
                "pgNum" => Some("\u{E010}"),
                _ => None,
            };
            if let Some(t) = special {
                self.out_text(runs, t, style, fmt, link);
                continue;
            }
            match local(&c) {
                "t" => {
                    let mut t = all_text(c).replace('\r', "").replace('\n', " ");
                    // Without xml:space="preserve" Word drops the spaces at both ends.
                    if c.attribute((O_XML, "space")) != Some("preserve") {
                        t = t.trim_matches([' ', '\t']).to_string();
                    }
                    self.out_text(runs, &t, style, fmt, link);
                }
                "sym" => {
                    let ch = wa(&c, "char")
                        .and_then(|h| u32::from_str_radix(h.trim(), 16).ok())
                        .and_then(char::from_u32);
                    if let Some(ch) = ch {
                        let s = symbol_char(wa(&c, "font"), ch).to_string();
                        self.out_text(runs, &s, style, fmt, link);
                    }
                }
                "fldChar" => self.fld_char(c, runs, style, fmt, link),
                "instrText" => {
                    if let Some(f) = self.fields.last_mut() {
                        if !f.result {
                            f.instr.push_str(&all_text(c));
                        }
                    }
                }
                "footnoteReference" | "endnoteReference" => {
                    if !self.visible() || self.notes.len() >= 20_000 {
                        continue;
                    }
                    let end = local(&c) == "endnoteReference";
                    let id = wa(&c, "id").unwrap_or("");
                    let paras = if end { self.endn.get(id) } else { self.foot.get(id) }.cloned().unwrap_or_default();
                    self.notes.push(ImpNote { end, paras });
                    runs.push(ImpRun {
                        note: Some(self.notes.len() - 1),
                        style: style.map(String::from),
                        fmt: fmt.clone(),
                        link: link.map(String::from),
                        ..Default::default()
                    });
                }
                "drawing" => self.drawing(c, rels, runs, (style, fmt, link), depth),
                "pict" => self.vml(c, rels, runs, (style, fmt, link), depth, false),
                "object" => self.vml(c, rels, runs, (style, fmt, link), depth, true),
                "ruby" => {
                    if let Some(b) = wchild(c, "rubyBase") {
                        self.inline(b, rels, runs, link, depth + 1);
                    }
                }
                "commentReference" => self.warn.add(W::Comment),
                _ => {}
            }
        }
    }

    fn fld_char(&mut self, c: XNode, runs: &mut Vec<ImpRun>, style: Option<&str>, fmt: &ImpChar, link: Option<&str>) {
        match wa(&c, "fldCharType") {
            Some("begin") => {
                if self.fields.len() < 64 {
                    self.fields.push(DField { instr: String::new(), result: false, kind: FieldKind::Other });
                }
            }
            Some("separate") => {
                let Some(i) = self.fields.len().checked_sub(1) else { return };
                if self.fields[i].result {
                    return;
                }
                let kind = field_kind(&self.fields[i].instr);
                // A page field shows its special character where its result starts.
                self.fields[i].result = true;
                if let Some(ch) = kind.special() {
                    self.out_text(runs, &ch.to_string(), style, fmt, link);
                }
                self.fields[i].kind = kind;
            }
            Some("end") => {
                if let Some(f) = self.fields.pop() {
                    if !f.result {
                        if let Some(ch) = field_kind(&f.instr).special() {
                            self.out_text(runs, &ch.to_string(), style, fmt, link);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn out_image(&self, runs: &mut Vec<ImpRun>, i: usize, (style, fmt, link): RunLook) {
        if !self.visible() {
            return;
        }
        runs.push(ImpRun {
            image: Some(i),
            style: style.map(String::from),
            fmt: fmt.clone(),
            link: self.field_link().or_else(|| link.map(String::from)),
            ..Default::default()
        });
    }

    fn image_by_rel(&mut self, rels: &Rels, rid: &str, w: f64, h: f64) -> Option<usize> {
        let Some(rel) = rels.get(rid) else {
            self.warn.add(W::MissingImage);
            return None;
        };
        if rel.external {
            self.warn.add(W::LinkedImage);
            return None;
        }
        let target = rel.target.clone();
        if let Some(i) = self.images.known(&target, w, h) {
            return Some(i);
        }
        let Some(data) = self.zip.read(&target, &mut self.warn) else {
            self.warn.add(W::MissingImage);
            return None;
        };
        self.images.add(&mut self.warn, Some(&target), data, &target, w, h)
    }

    fn drawing(&mut self, dr: XNode, rels: &Rels, runs: &mut Vec<ImpRun>, look: RunLook, depth: usize) {
        for frame in dr.children().filter(|c| c.is_element() && matches!(local(c), "inline" | "anchor")) {
            let floating = local(&frame) == "anchor";
            let (ew, eh) = frame
                .children()
                .find(|c| c.is_element() && local(c) == "extent")
                .map(|e| (emu_pt(e.attribute("cx")), emu_pt(e.attribute("cy"))))
                .unwrap_or((0.0, 0.0));
            let blips: Vec<XNode> = frame.descendants().filter(|d| d.is_element() && local(d) == "blip").collect();
            let mut added = false;
            for b in &blips {
                let (w, h) = if blips.len() == 1 { (ew, eh) } else { blip_size(*b).unwrap_or((ew, eh)) };
                if let Some(rid) = ra(b, "embed") {
                    if let Some(i) = self.image_by_rel(rels, rid, w, h) {
                        self.out_image(runs, i, look);
                        added = true;
                    }
                } else if ra(b, "link").is_some() {
                    self.warn.add(W::LinkedImage);
                }
            }
            if added {
                if floating {
                    self.warn.add(W::Floating);
                }
                continue;
            }
            let boxes = outer_text_boxes(frame);
            if !boxes.is_empty() {
                for b in boxes {
                    self.text_box(b, rels, depth);
                }
            } else if blips.is_empty() {
                self.warn.add(W::Drawing);
            }
        }
    }

    /// Legacy VML pictures (w:pict) and OLE objects' previews (w:object).
    fn vml(&mut self, node: XNode, rels: &Rels, runs: &mut Vec<ImpRun>, look: RunLook, depth: usize, ole: bool) {
        let mut added = false;
        for im in node.descendants().filter(|d| d.is_element() && local(d) == "imagedata") {
            let rid = ra(&im, "id").or_else(|| im.attributes().find(|a| a.name() == "relid").map(|a| a.value()));
            let Some(rid) = rid else { continue };
            let metafile = rels.get(rid).is_some_and(|r| {
                let t = r.target.to_ascii_lowercase();
                t.ends_with(".wmf") || t.ends_with(".emf")
            });
            if ole && metafile {
                continue;
            }
            let (w, h) = im.parent().and_then(|s| s.attribute("style")).map(vml_size).unwrap_or((0.0, 0.0));
            if let Some(i) = self.image_by_rel(rels, rid, w, h) {
                self.out_image(runs, i, look);
                added = true;
            }
        }
        if added {
            return;
        }
        let boxes = outer_text_boxes(node);
        if !boxes.is_empty() {
            for b in boxes {
                self.text_box(b, rels, depth);
            }
            return;
        }
        self.warn.add(if ole { W::Object } else { W::Drawing });
    }

    /// A text box's paragraphs follow the paragraph that holds it.
    fn text_box(&mut self, b: XNode, rels: &Rels, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        self.warn.add(W::TextBox);
        let fields = std::mem::take(&mut self.fields);
        let brk = self.pending_break.take();
        let extra = std::mem::take(&mut self.extra);
        let mut blocks = Vec::new();
        self.blocks(b, rels, &mut blocks, depth + 1);
        self.fields = fields;
        self.pending_break = brk;
        self.extra = extra;
        flatten(blocks, &mut self.extra);
    }

    fn table(&mut self, tbl: XNode, rels: &Rels, depth: usize) -> ImpTable {
        let mut t = ImpTable::default();
        if let Some(g) = wchild(tbl, "tblGrid") {
            t.col_widths =
                g.children().filter(|c| is_w(c, "gridCol")).map(|c| wa(&c, "w").and_then(twips).unwrap_or(0.0)).collect();
        }
        let mut owner: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut header = true;
        let mut rows = Vec::new();
        w_collect(tbl, "tr", &mut rows, 0);
        for tr in rows {
            let trpr = wchild(tr, "trPr");
            if trpr.is_some_and(|p| wchild(p, "del").is_some()) {
                continue;
            }
            let is_header = trpr.and_then(|p| wchild(p, "tblHeader")).is_some_and(|h| on(&h));
            let before = trpr.and_then(|p| wval(p, "gridBefore")).and_then(num_u32).unwrap_or(0).min(1000);
            let ri = t.rows.len();
            let mut cells: Vec<ImpCell> = Vec::new();
            let mut col = before as usize;
            if before > 0 {
                cells.push(ImpCell { paras: vec![ImpParagraph::default()], colspan: before, rowspan: 1, shading: None });
            }
            let mut tcs = Vec::new();
            w_collect(tr, "tc", &mut tcs, 0);
            for tc in tcs {
                let tcpr = wchild(tc, "tcPr");
                let span = tcpr.and_then(|p| wval(p, "gridSpan")).and_then(num_u32).unwrap_or(1).clamp(1, 1000);
                let vmerge = tcpr.and_then(|p| wchild(p, "vMerge")).map(|v| wa(&v, "val").unwrap_or("continue"));
                let hmerge = tcpr.and_then(|p| wchild(p, "hMerge")).map(|v| wa(&v, "val").unwrap_or("continue"));
                if hmerge == Some("continue") {
                    if let Some(last) = cells.last_mut() {
                        last.colspan = last.colspan.saturating_add(span);
                        col += span as usize;
                        continue;
                    }
                }
                if vmerge == Some("continue") {
                    if let Some(&(r0, c0)) = owner.get(&col) {
                        if let Some(cell) = t.rows.get_mut(r0).and_then(|r| r.get_mut(c0)) {
                            cell.rowspan = cell.rowspan.saturating_add(1);
                            col += span as usize;
                            continue;
                        }
                    }
                }
                let shading = tcpr.and_then(|p| wchild(p, "shd")).and_then(|s| shd_color(&s));
                let mut blocks = Vec::new();
                self.blocks(tc, rels, &mut blocks, depth + 1);
                let mut paras = Vec::new();
                for b in blocks {
                    match b {
                        ImpBlock::Para(p) => paras.push(p),
                        nested => {
                            self.warn.add(W::NestedTable);
                            flatten(vec![nested], &mut paras);
                        }
                    }
                }
                if paras.is_empty() {
                    paras.push(ImpParagraph::default());
                }
                if vmerge == Some("restart") {
                    owner.insert(col, (ri, cells.len()));
                } else {
                    owner.remove(&col);
                }
                cells.push(ImpCell { paras, colspan: span, rowspan: 1, shading });
                col += span as usize;
            }
            if header && is_header {
                t.header_rows += 1;
            } else {
                header = false;
            }
            t.rows.push(cells);
        }
        t
    }
}

/// How a run looks: its character style, direct formatting and link.
type RunLook<'a> = (Option<&'a str>, &'a ImpChar, Option<&'a str>);

// =================================================================================================
// ODT, OTT and FODT (OpenDocument text)
// =================================================================================================

const O_OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const O_STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const O_TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const O_TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const O_DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const O_DR3D: &str = "urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0";
const O_FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const O_SVG: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const O_XLINK: &str = "http://www.w3.org/1999/xlink";
const O_XML: &str = "http://www.w3.org/XML/1998/namespace";

fn is_o(n: &XNode, ns: &str, name: &str) -> bool {
    n.is_element() && local(n) == name && n.tag_name().namespace() == Some(ns)
}

fn oa<'a>(n: &XNode<'a, '_>, ns: &str, name: &str) -> Option<&'a str> {
    n.attribute((ns, name))
}

/// One OpenDocument style (common or automatic) as read.
#[derive(Clone, Debug, Default)]
struct OStyle {
    parent: Option<String>,
    next: Option<String>,
    display: Option<String>,
    /// Some(""): explicitly no list.
    list_style: Option<String>,
    outline: Option<u8>,
    master: Option<String>,
    para: ImpPara,
    chars: ImpChar,
    /// A font size given as a percentage of the parent's.
    size_pct: Option<f64>,
    break_after: Option<char>,
    cell_bg: Option<[u8; 3]>,
    col_width: Option<f64>,
    rel_width: Option<f64>,
    table_width: Option<f64>,
}

#[derive(Clone, Debug)]
struct OLevel {
    kind: ImpListKind,
    start: u32,
    chain: bool,
    prefix: String,
    suffix: String,
    left: Option<f64>,
    hanging: Option<f64>,
}

type OListStyle = HashMap<u32, OLevel>;
type SKey = (String, String);

fn skey(family: &str, name: &str) -> SKey {
    (family.to_string(), name.to_string())
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Styles,
    Content,
    Both,
}

/// A paragraph's style as the body sees it: an automatic style is direct formatting over
/// its parent.
#[derive(Default)]
struct PStyle {
    common: Option<String>,
    fmt: ImpPara,
    chars: ImpChar,
    list_style: Option<String>,
    master: bool,
    break_after: Option<char>,
}

#[derive(Clone, Default)]
struct OCtx {
    style: Option<String>,
    fmt: ImpChar,
    link: Option<String>,
    base_size: Option<f64>,
}

/// XML whitespace collapses: leading spaces go, runs of spaces become one.
struct Ws {
    last_space: bool,
    soft_tail: bool,
}

#[derive(Clone)]
struct OListCtx {
    style: Option<String>,
    id: String,
    level: u32,
    start: Option<u32>,
}

enum ListArg<'a> {
    None,
    Item(&'a OListCtx),
    /// A further paragraph of a list item, or a list header: indented, no mark.
    Continue(&'a OListCtx),
}

enum ImgData {
    Found(Vec<u8>, Option<String>),
    Linked,
    Missing,
}

struct Odt<'z> {
    zip: Option<Zip<'z>>,
    warn: Warn,
    images: Images,
    fonts: HashMap<String, String>,
    common: HashMap<SKey, OStyle>,
    common_order: Vec<SKey>,
    /// Automatic styles of content.xml and of styles.xml (the same map in a flat file).
    auto_c: HashMap<SKey, OStyle>,
    auto_s: HashMap<SKey, OStyle>,
    lists_common: HashMap<String, OListStyle>,
    lists_c: HashMap<String, OListStyle>,
    lists_s: HashMap<String, OListStyle>,
    outline: OListStyle,
    layouts: HashMap<String, ImpPage>,
    in_styles: bool,
    default_chars: ImpChar,
    default_para: ImpPara,
    note_style: [Option<String>; 2],
    notes: Vec<ImpNote>,
    list_counter: usize,
    list_xml_ids: HashMap<String, String>,
    last_list: HashMap<String, String>,
    text_width: f64,
    break_next: Option<char>,
    first_block: bool,
    extra: Vec<ImpParagraph>,
    /// Spaces text:s may still add (a tiny file can't ask for gigabytes of them).
    space_budget: usize,
    /// Table cells that repeated rows and columns may still add.
    cell_budget: usize,
}

fn odt_para_props(pp: XNode) -> (ImpPara, Option<char>) {
    let mut p = ImpPara::default();
    let fo = |n: &str| oa(&pp, O_FO, n);
    p.align = fo("text-align").and_then(|v| match v {
        "start" | "left" => Some(ImpAlign::Left),
        "center" => Some(ImpAlign::Center),
        "end" | "right" => Some(ImpAlign::Right),
        "justify" => Some(ImpAlign::Justify),
        _ => None,
    });
    if let Some(m) = fo("margin").and_then(length_pt) {
        p.left = Some(m);
        p.right = Some(m);
        p.before = Some(m);
        p.after = Some(m);
    }
    for (attr, slot) in [
        ("margin-left", &mut p.left),
        ("margin-right", &mut p.right),
        ("margin-top", &mut p.before),
        ("margin-bottom", &mut p.after),
        ("text-indent", &mut p.first),
    ] {
        if let Some(v) = fo(attr).and_then(length_pt) {
            *slot = Some(v);
        }
    }
    p.line = match fo("line-height") {
        Some("normal") => Some(ImpLine::Multiple(1.0)),
        Some(v) => percent(v).map(|pc| ImpLine::Multiple(pc / 100.0)).or_else(|| length_pt(v).map(ImpLine::Exact)),
        None => oa(&pp, O_STYLE, "line-height-at-least").and_then(length_pt).map(ImpLine::AtLeast),
    };
    p.keep_next = fo("keep-with-next").map(|v| v == "always");
    p.keep_together = fo("keep-together").map(|v| v == "always");
    match fo("break-before") {
        Some("page") => p.page_break_before = Some(true),
        Some("column") => p.column_break_before = Some(true),
        Some("auto") => p.page_break_before = Some(false),
        _ => {}
    }
    let break_after = match fo("break-after") {
        Some("page") => Some('p'),
        Some("column") => Some('c'),
        _ => None,
    };
    let widows = fo("widows").and_then(num);
    let orphans = fo("orphans").and_then(num);
    if widows.is_some() || orphans.is_some() {
        p.widow_control = Some(widows.unwrap_or(0.0) > 0.0 || orphans.unwrap_or(0.0) > 0.0);
    }
    p.shading = fo("background-color").and_then(hex_rgb);
    if let Some(ts) = pp.children().find(|c| is_o(c, O_STYLE, "tab-stops")) {
        p.tabs = Some(ts.children().filter(|c| is_o(c, O_STYLE, "tab-stop")).filter_map(odt_tab).collect());
    }
    (p, break_after)
}

fn odt_tab(t: XNode) -> Option<ImpTab> {
    let pos = oa(&t, O_STYLE, "position").and_then(length_pt)?;
    let kind = match oa(&t, O_STYLE, "type") {
        Some("center") => ImpTabKind::Center,
        Some("right") => ImpTabKind::Right,
        Some("char") => ImpTabKind::Decimal,
        _ => ImpTabKind::Left,
    };
    let style = oa(&t, O_STYLE, "leader-style");
    let text = oa(&t, O_STYLE, "leader-text").and_then(|s| s.chars().next()).filter(|c| *c != ' ');
    let leader = match style {
        Some("none") => None,
        _ => text.or(match style {
            Some("dotted" | "dot-dash" | "dot-dot-dash") => Some('.'),
            Some("dash" | "long-dash") => Some('-'),
            Some("solid" | "wave") => Some('_'),
            _ => None,
        }),
    };
    Some(ImpTab { pos, kind, leader })
}

/// "super 58%", "sub 58%", "33%", "-33% 100%" → 1, -1, 1, -1.
fn text_position(v: &str) -> Option<i8> {
    let first = v.split_whitespace().next()?;
    match first {
        "super" => Some(1),
        "sub" => Some(-1),
        _ => {
            let p = percent(first)?;
            Some(if p > 0.0 {
                1
            } else if p < 0.0 {
                -1
            } else {
                0
            })
        }
    }
}

/// The first family of a CSS-like list, unquoted.
fn clean_family(f: &str) -> String {
    f.split(',').next().unwrap_or(f).trim().trim_matches(['\'', '"']).to_string()
}

/// OpenDocument text (ODT) and templates (OTT).
pub fn read_odt(bytes: &[u8]) -> Result<ImpDoc, String> {
    let Some(mut zip) = Zip::open(bytes) else { return Err(not_zip("ODT", bytes)) };
    let mut warn = Warn::default();
    if !zip.has("content.xml") {
        if zip.has("word/document.xml") || zip.has("[Content_Types].xml") {
            return read_docx(bytes);
        }
        return Err("El archivo ODT está dañado: no tiene content.xml.".into());
    }
    if let Some(m) = zip.read("META-INF/manifest.xml", &mut warn) {
        if String::from_utf8_lossy(&m).contains("encryption-data") {
            return Err("El documento está protegido con contraseña. Ábralo en LibreOffice, quítele la \
                        contraseña y vuelva a importarlo."
                .into());
        }
    }
    let styles_text = zip.read("styles.xml", &mut warn).map(|b| xml_string(&b));
    let content_text = zip
        .read("content.xml", &mut warn)
        .map(|b| xml_string(&b))
        .ok_or("El archivo ODT está dañado: content.xml no se puede leer.")?;
    let meta_text = zip.read("meta.xml", &mut warn).map(|b| xml_string(&b));
    let content = parse_xml(&content_text)
        .map_err(|e| format!("El archivo ODT está dañado: content.xml no se puede leer ({e})."))?;
    let styles = styles_text.as_deref().and_then(|t| match parse_xml(t) {
        Ok(x) => Some(x),
        Err(_) => {
            warn.add(W::DamagedPart);
            None
        }
    });
    let body = odt_body(content.root_element())?;
    let mut o = Odt::new(Some(zip), warn);
    let mut doc = ImpDoc::default();
    if let Some(sx) = &styles {
        o.read_top(sx.root_element(), Scope::Styles);
    }
    o.read_top(content.root_element(), Scope::Content);
    o.finish_styles(&mut doc);
    if let Some(sx) = &styles {
        o.in_styles = true;
        o.masters(sx.root_element(), &mut doc);
        o.in_styles = false;
    }
    o.body(body, &mut doc);
    doc.title = meta_text.as_deref().and_then(|t| parse_xml(t).ok().and_then(|x| odt_title(x.root_element())));
    o.finish(&mut doc);
    Ok(doc)
}

/// Flat OpenDocument text: the whole document in one XML file.
pub fn read_fodt(xml: &str) -> Result<ImpDoc, String> {
    let x = parse_xml(xml).map_err(|e| format!("El archivo FODT está dañado: su XML no se puede leer ({e})."))?;
    let root = x.root_element();
    let body = odt_body(root)?;
    let mut o = Odt::new(None, Warn::default());
    let mut doc = ImpDoc::default();
    o.read_top(root, Scope::Both);
    o.finish_styles(&mut doc);
    o.masters(root, &mut doc);
    o.body(body, &mut doc);
    doc.title = odt_title(root);
    o.finish(&mut doc);
    Ok(doc)
}

/// The office:text inside office:body; other kinds of OpenDocument say what they are.
fn odt_body<'a, 'i>(root: XNode<'a, 'i>) -> Result<XNode<'a, 'i>, String> {
    let body = root
        .children()
        .find(|c| is_o(c, O_OFFICE, "body"))
        .ok_or("El archivo OpenDocument está dañado: no tiene el cuerpo del documento (office:body).")?;
    for c in body.children().filter(|c| c.is_element()) {
        match local(&c) {
            "text" => return Ok(c),
            "spreadsheet" => return Err("Este archivo es una hoja de cálculo, no un documento de texto.".into()),
            "presentation" => return Err("Este archivo es una presentación, no un documento de texto.".into()),
            "drawing" => return Err("Este archivo es un dibujo, no un documento de texto.".into()),
            _ => {}
        }
    }
    Err("El archivo OpenDocument está dañado: no tiene texto (office:text).".into())
}

fn odt_title(root: XNode) -> Option<String> {
    let t = root.descendants().find(|n| n.is_element() && local(n) == "title" && n.tag_name().namespace() == Some(NS_DC))?;
    let s = all_text(t).trim().to_string();
    (!s.is_empty()).then_some(s)
}

impl<'z> Odt<'z> {
    fn new(zip: Option<Zip<'z>>, warn: Warn) -> Self {
        Odt {
            zip,
            warn,
            images: Images::default(),
            fonts: HashMap::new(),
            common: HashMap::new(),
            common_order: Vec::new(),
            auto_c: HashMap::new(),
            auto_s: HashMap::new(),
            lists_common: HashMap::new(),
            lists_c: HashMap::new(),
            lists_s: HashMap::new(),
            outline: HashMap::new(),
            layouts: HashMap::new(),
            in_styles: false,
            default_chars: ImpChar::default(),
            default_para: ImpPara::default(),
            note_style: [None, None],
            notes: Vec::new(),
            list_counter: 0,
            list_xml_ids: HashMap::new(),
            last_list: HashMap::new(),
            text_width: 0.0,
            break_next: None,
            first_block: true,
            extra: Vec::new(),
            space_budget: 16 << 20,
            cell_budget: 1_000_000,
        }
    }

    /// Font declarations and styles of one XML file, in document order.
    fn read_top(&mut self, root: XNode, scope: Scope) {
        for c in root.children().filter(|c| c.tag_name().namespace() == Some(O_OFFICE)) {
            match local(&c) {
                "font-face-decls" => {
                    for f in c.children().filter(|f| is_o(f, O_STYLE, "font-face")) {
                        if let (Some(name), Some(fam)) = (oa(&f, O_STYLE, "name"), oa(&f, O_SVG, "font-family")) {
                            self.fonts.insert(name.to_string(), clean_family(fam));
                        }
                    }
                }
                "styles" => self.read_styles_block(c, None),
                "automatic-styles" => self.read_styles_block(c, Some(scope)),
                _ => {}
            }
        }
    }

    /// office:styles (scope None) or office:automatic-styles.
    fn read_styles_block(&mut self, block: XNode, scope: Option<Scope>) {
        for c in block.children().filter(|c| c.is_element()) {
            let ns = c.tag_name().namespace().unwrap_or("");
            match (ns, local(&c)) {
                (O_STYLE, "style") => {
                    let (Some(family), Some(name)) = (oa(&c, O_STYLE, "family"), oa(&c, O_STYLE, "name")) else {
                        continue;
                    };
                    let st = self.read_style(c);
                    let key = skey(family, name);
                    match scope {
                        None => {
                            if !self.common.contains_key(&key) {
                                self.common_order.push(key.clone());
                            }
                            self.common.insert(key, st);
                        }
                        Some(Scope::Styles) => {
                            self.auto_s.insert(key, st);
                        }
                        Some(Scope::Content) => {
                            self.auto_c.insert(key, st);
                        }
                        Some(Scope::Both) => {
                            self.auto_s.insert(key.clone(), st.clone());
                            self.auto_c.insert(key, st);
                        }
                    }
                }
                (O_STYLE, "default-style") if oa(&c, O_STYLE, "family") == Some("paragraph") => {
                    let st = self.read_style(c);
                    self.default_para = st.para;
                    self.default_chars = st.chars;
                }
                (O_TEXT, "list-style") => {
                    let Some(name) = oa(&c, O_STYLE, "name") else { continue };
                    let ls = self.read_list_style(c);
                    match scope {
                        None => {
                            self.lists_common.insert(name.to_string(), ls);
                        }
                        Some(Scope::Styles) => {
                            self.lists_s.insert(name.to_string(), ls);
                        }
                        Some(Scope::Content) => {
                            self.lists_c.insert(name.to_string(), ls);
                        }
                        Some(Scope::Both) => {
                            self.lists_s.insert(name.to_string(), ls.clone());
                            self.lists_c.insert(name.to_string(), ls);
                        }
                    }
                }
                (O_TEXT, "outline-style") => self.outline = self.read_list_style(c),
                (O_TEXT, "notes-configuration") => {
                    let end = oa(&c, O_TEXT, "note-class") == Some("endnote");
                    self.note_style[end as usize] = oa(&c, O_TEXT, "citation-body-style-name").map(String::from);
                }
                (O_STYLE, "page-layout") => {
                    if let Some(name) = oa(&c, O_STYLE, "name") {
                        self.layouts.insert(name.to_string(), odt_layout(c));
                    }
                }
                _ => {}
            }
        }
    }

    fn read_style(&self, s: XNode) -> OStyle {
        let st = |n: &str| oa(&s, O_STYLE, n).map(String::from);
        let mut o = OStyle {
            parent: st("parent-style-name").filter(|v| !v.is_empty()),
            next: st("next-style-name").filter(|v| !v.is_empty()),
            display: st("display-name").filter(|v| !v.is_empty()),
            list_style: st("list-style-name"),
            outline: oa(&s, O_STYLE, "default-outline-level")
                .and_then(num_u32)
                .filter(|v| (1..=10).contains(v))
                .map(|v| (v - 1) as u8),
            master: st("master-page-name"),
            ..Default::default()
        };
        for c in s.children().filter(|c| c.is_element() && c.tag_name().namespace() == Some(O_STYLE)) {
            match local(&c) {
                "paragraph-properties" => {
                    let (p, brk) = odt_para_props(c);
                    o.para = p;
                    o.break_after = brk;
                }
                "text-properties" => {
                    let (ch, pct) = self.text_props(c);
                    o.chars = ch;
                    o.size_pct = pct;
                }
                "table-cell-properties" => o.cell_bg = oa(&c, O_FO, "background-color").and_then(hex_rgb),
                "table-column-properties" => {
                    o.col_width = oa(&c, O_STYLE, "column-width").and_then(length_pt);
                    o.rel_width = oa(&c, O_STYLE, "rel-column-width").and_then(|v| num(v.trim_end_matches('*')));
                }
                "table-properties" => o.table_width = oa(&c, O_STYLE, "width").and_then(length_pt),
                _ => {}
            }
        }
        o
    }

    fn text_props(&self, tp: XNode) -> (ImpChar, Option<f64>) {
        let fo = |n: &str| oa(&tp, O_FO, n);
        let st = |n: &str| oa(&tp, O_STYLE, n);
        let mut c = ImpChar::default();
        if let Some(f) = st("font-name") {
            c.font = Some(self.fonts.get(f).cloned().unwrap_or_else(|| f.to_string()));
        } else if let Some(f) = fo("font-family") {
            c.font = Some(clean_family(f));
        }
        let mut pct = None;
        if let Some(s) = fo("font-size") {
            match percent(s) {
                Some(p) => pct = Some(p),
                None => c.size = length_pt(s).filter(|v| *v > 0.0),
            }
        }
        c.bold = fo("font-weight").map(|w| w == "bold" || w.parse::<u32>().is_ok_and(|v| v >= 600));
        c.italic = fo("font-style").map(|s| s == "italic" || s == "oblique");
        if let Some(u) = st("text-underline-style") {
            let on = u != "none";
            c.underline = Some(on);
            c.double_underline = Some(on && st("text-underline-type") == Some("double"));
        }
        if let Some(s) = st("text-line-through-style") {
            c.strike = Some(s != "none" && st("text-line-through-type") != Some("none"));
        }
        match fo("text-transform") {
            Some("uppercase") => c.caps = Some(true),
            Some("none") => c.caps = Some(false),
            _ => {}
        }
        match fo("font-variant") {
            Some("small-caps") => c.small_caps = Some(true),
            Some("normal") => c.small_caps = Some(false),
            _ => {}
        }
        c.position = st("text-position").and_then(text_position);
        c.color = fo("color").and_then(hex_rgb);
        if let Some(bg) = fo("background-color") {
            c.highlight = if bg == "transparent" { Some(None) } else { hex_rgb(bg).map(Some) };
        }
        if let Some(ls) = fo("letter-spacing") {
            c.spacing = if ls == "normal" { Some(0.0) } else { length_pt(ls) };
        }
        c.hscale = st("text-scale").and_then(percent);
        if let Some(lang) = fo("language").filter(|l| !matches!(*l, "zxx" | "none" | "")) {
            c.lang = Some(match fo("country").filter(|c| !matches!(*c, "none" | "")) {
                Some(co) => format!("{lang}-{co}"),
                None => lang.to_string(),
            });
        }
        if let Some(d) = oa(&tp, O_TEXT, "display") {
            c.hidden = Some(d == "none");
        }
        (c, pct)
    }

    fn read_list_style(&self, ls: XNode) -> OListStyle {
        let mut out = HashMap::new();
        for lv in ls.children().filter(|c| c.is_element() && c.tag_name().namespace() == Some(O_TEXT)) {
            let level = oa(&lv, O_TEXT, "level").and_then(num_u32).unwrap_or(1).clamp(1, 10) - 1;
            let mut prefix = oa(&lv, O_STYLE, "num-prefix").unwrap_or("").to_string();
            let mut suffix = oa(&lv, O_STYLE, "num-suffix").unwrap_or("").to_string();
            let (kind, start, chain) = match local(&lv) {
                "list-level-style-bullet" => {
                    let font = lv
                        .children()
                        .find(|c| is_o(c, O_STYLE, "text-properties"))
                        .and_then(|t| oa(&t, O_STYLE, "font-name"))
                        .map(|f| self.fonts.get(f).cloned().unwrap_or_else(|| f.to_string()));
                    let ch = oa(&lv, O_TEXT, "bullet-char").unwrap_or("•");
                    (ImpListKind::Bullet(bullet_text(ch, font.as_deref())), 1, false)
                }
                "list-level-style-number" | "outline-level-style" => {
                    let kind = match oa(&lv, O_STYLE, "num-format").unwrap_or("") {
                        "" => ImpListKind::Bullet(String::new()),
                        "a" => ImpListKind::Number(ImpNumFmt::LowerAlpha),
                        "A" => ImpListKind::Number(ImpNumFmt::UpperAlpha),
                        "i" => ImpListKind::Number(ImpNumFmt::LowerRoman),
                        "I" => ImpListKind::Number(ImpNumFmt::UpperRoman),
                        _ => ImpListKind::Number(ImpNumFmt::Decimal),
                    };
                    let start = oa(&lv, O_TEXT, "start-value").and_then(num_u32).unwrap_or(1);
                    let chain = oa(&lv, O_TEXT, "display-levels").and_then(num_u32).unwrap_or(1) > 1;
                    (kind, start, chain)
                }
                "list-level-style-image" => (ImpListKind::Bullet("•".into()), 1, false),
                _ => continue,
            };
            // A level without a number shows only its prefix and suffix.
            let kind = match kind {
                ImpListKind::Bullet(b) if b.is_empty() && !(prefix.is_empty() && suffix.is_empty()) => {
                    ImpListKind::Bullet(format!("{prefix}{suffix}"))
                }
                k => k,
            };
            if matches!(kind, ImpListKind::Bullet(_)) {
                prefix.clear();
                suffix.clear();
            }
            let (mut left, mut hanging) = (None, None);
            if let Some(pr) = lv.children().find(|c| is_o(c, O_STYLE, "list-level-properties")) {
                if oa(&pr, O_TEXT, "list-level-position-and-space-mode") == Some("label-alignment") {
                    if let Some(al) = pr.children().find(|c| is_o(c, O_STYLE, "list-level-label-alignment")) {
                        left = oa(&al, O_FO, "margin-left").and_then(length_pt);
                        hanging = oa(&al, O_FO, "text-indent").and_then(length_pt).map(|v| 0.0 - v);
                    }
                } else {
                    let before = oa(&pr, O_TEXT, "space-before").and_then(length_pt);
                    let label = oa(&pr, O_TEXT, "min-label-width").and_then(length_pt);
                    if before.is_some() || label.is_some() {
                        left = Some(before.unwrap_or(0.0) + label.unwrap_or(0.0));
                        hanging = label;
                    }
                }
            }
            out.insert(level, OLevel { kind, start, chain: chain && level > 0, prefix, suffix, left, hanging });
        }
        out
    }

    fn auto_get(&self, family: &str, name: &str) -> Option<&OStyle> {
        let key = skey(family, name);
        if self.in_styles { self.auto_s.get(&key) } else { self.auto_c.get(&key) }
    }

    fn style_get(&self, family: &str, name: &str) -> Option<&OStyle> {
        self.auto_get(family, name).or_else(|| self.common.get(&skey(family, name)))
    }

    fn list_style(&self, name: &str) -> Option<&OListStyle> {
        let scoped = if self.in_styles { self.lists_s.get(name) } else { self.lists_c.get(name) };
        scoped.or_else(|| self.lists_common.get(name))
    }

    /// A common paragraph style's font size with everything it inherits.
    fn style_size(&self, name: Option<&str>) -> Option<f64> {
        let mut chain = Vec::new();
        let mut cur = name.map(String::from);
        while let Some(n) = cur {
            let Some(s) = self.common.get(&skey("paragraph", &n)) else { break };
            if chain.len() > 16 {
                break;
            }
            chain.push(s);
            cur = s.parent.clone();
        }
        let mut size = self.default_chars.size;
        for s in chain.iter().rev() {
            if let Some(v) = s.chars.size {
                size = Some(v);
            } else if let Some(p) = s.size_pct {
                size = size.map(|b| b * p / 100.0);
            }
        }
        size
    }

    /// The list style a common paragraph style puts on its paragraphs (None: none, or "").
    fn style_list_style(&self, name: Option<&str>) -> Option<String> {
        let mut cur = name.map(String::from);
        for _ in 0..16 {
            let Some(n) = cur else { break };
            let s = self.common.get(&skey("paragraph", &n))?;
            if let Some(ls) = &s.list_style {
                return (!ls.is_empty()).then(|| ls.clone());
            }
            cur = s.parent.clone();
        }
        None
    }

    fn finish_styles(&self, doc: &mut ImpDoc) {
        doc.default_para = self.default_para.clone();
        doc.default_chars = self.default_chars.clone();
        for key in &self.common_order {
            let kind = match key.0.as_str() {
                "paragraph" => ImpStyleKind::Paragraph,
                "text" => ImpStyleKind::Character,
                _ => continue,
            };
            let Some(s) = self.common.get(key) else { continue };
            let name = s.display.clone().unwrap_or_else(|| decode_odf_name(&key.1));
            let mut chars = s.chars.clone();
            if let Some(p) = s.size_pct {
                let base =
                    if kind == ImpStyleKind::Paragraph { self.style_size(s.parent.as_deref()) } else { self.default_chars.size };
                chars.size = base.map(|b| b * p / 100.0);
            }
            let mut para = s.para.clone();
            let mut list = None;
            if kind == ImpStyleKind::Paragraph {
                para.outline_level = para.outline_level.or(s.outline).or_else(|| heading_level(&name));
                list = self.style_list(s, para.outline_level);
            }
            let exists = |id: &String| self.common.contains_key(&skey(&key.0, id)) && id != &key.1;
            doc.styles.push(ImpStyle {
                id: key.1.clone(),
                name,
                kind,
                based_on: s.parent.clone().filter(exists),
                next: s.next.clone().filter(|n| self.common.contains_key(&skey(&key.0, n))),
                para,
                chars,
                list,
                is_default: kind == ImpStyleKind::Paragraph && key.1 == "Standard",
            });
        }
    }

    /// The list a paragraph style puts on: its list style, else a numbered outline level.
    fn style_list(&self, s: &OStyle, outline: Option<u8>) -> Option<ImpList> {
        // Headings take their numbers from the outline style, even with list-style-name="".
        let (id, level, lvl) = match s.list_style.as_deref() {
            Some(ls) if !ls.is_empty() => (ls.to_string(), 0, self.lists_common.get(ls)?.get(&0)?),
            _ => {
                let ol = outline? as u32;
                let l = self.outline.get(&ol)?;
                if matches!(&l.kind, ImpListKind::Bullet(b) if b.is_empty()) {
                    return None;
                }
                ("Outline".to_string(), ol, l)
            }
        };
        Some(ImpList {
            id,
            level,
            kind: lvl.kind.clone(),
            start: lvl.start,
            chain: lvl.chain,
            suffix: lvl.suffix.clone(),
            prefix: lvl.prefix.clone(),
            left: lvl.left,
            hanging: lvl.hanging,
        })
    }

    /// The page from the "Standard" master page (or the first), with its header and footer.
    fn masters(&mut self, root: XNode, doc: &mut ImpDoc) {
        let Some(ms) = root.children().find(|c| is_o(c, O_OFFICE, "master-styles")) else { return };
        let pages: Vec<XNode> = ms.children().filter(|c| is_o(c, O_STYLE, "master-page")).collect();
        let Some(mp) = pages.iter().find(|p| oa(p, O_STYLE, "name") == Some("Standard")).or(pages.first()).copied()
        else {
            return;
        };
        if let Some(page) = oa(&mp, O_STYLE, "page-layout-name").and_then(|l| self.layouts.get(l)) {
            self.text_width = (page.w - page.margins[1] - page.margins[3]).max(0.0);
            doc.page = Some(page.clone());
        }
        for (name, slot) in [("header", &mut doc.header), ("footer", &mut doc.footer)] {
            let Some(hf) = mp.children().find(|c| is_o(c, O_STYLE, name)) else { continue };
            if oa(&hf, O_STYLE, "display") == Some("false") {
                continue;
            }
            let mut blocks = Vec::new();
            self.o_blocks(hf, &mut blocks, 1);
            flatten(blocks, slot);
        }
        self.break_next = None;
    }

    fn body(&mut self, text: XNode, doc: &mut ImpDoc) {
        self.in_styles = false;
        self.first_block = true;
        self.break_next = None;
        self.o_blocks(text, &mut doc.blocks, 0);
    }

    fn finish(&mut self, doc: &mut ImpDoc) {
        doc.notes = std::mem::take(&mut self.notes);
        doc.images = std::mem::take(&mut self.images.list);
        translate_styles(&mut doc.styles);
        doc.warnings = self.warn.messages();
    }

    // ---- Content ----

    fn o_blocks(&mut self, parent: XNode, out: &mut Vec<ImpBlock>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in parent.children().filter(|c| c.is_element()) {
            self.o_block(c, out, depth);
        }
    }

    fn o_block(&mut self, c: XNode, out: &mut Vec<ImpBlock>, depth: usize) {
        let ns = c.tag_name().namespace().unwrap_or("");
        match (ns, local(&c)) {
            (O_TEXT, "p") => self.o_paragraph(c, false, ListArg::None, out, depth),
            (O_TEXT, "h") => self.o_paragraph(c, true, ListArg::None, out, depth),
            (O_TEXT, "list") => self.o_list(c, None, out, depth + 1),
            (O_TEXT, "numbered-paragraph") => {
                let level = oa(&c, O_TEXT, "level").and_then(num_u32).unwrap_or(1).clamp(1, 10) - 1;
                let key = format!("np:{}", oa(&c, O_TEXT, "list-id").unwrap_or(""));
                let id = match self.list_xml_ids.get(&key) {
                    Some(id) => id.clone(),
                    None => {
                        let id = self.new_list_id("");
                        self.list_xml_ids.insert(key, id.clone());
                        id
                    }
                };
                let ctx = OListCtx {
                    style: oa(&c, O_TEXT, "style-name").map(String::from),
                    id,
                    level,
                    start: oa(&c, O_TEXT, "start-value").and_then(num_u32),
                };
                for p in c.children().filter(|p| is_o(p, O_TEXT, "p") || is_o(p, O_TEXT, "h")) {
                    self.o_paragraph(p, local(&p) == "h", ListArg::Item(&ctx), out, depth + 1);
                }
            }
            (O_TABLE, "table") => {
                let t = self.o_table(c, depth + 1);
                out.push(ImpBlock::Table(t));
            }
            (O_TEXT, "section" | "index-body" | "index-title") => self.o_blocks(c, out, depth + 1),
            (
                O_TEXT,
                "table-of-content" | "illustration-index" | "table-index" | "object-index" | "user-index"
                | "alphabetical-index" | "bibliography",
            ) => {
                for b in c.children().filter(|b| is_o(b, O_TEXT, "index-body")) {
                    self.o_blocks(b, out, depth + 1);
                }
            }
            (O_DRAW, "frame" | "a") => {
                // A picture anchored to the page or paragraph, outside any paragraph.
                let mut runs = Vec::new();
                let ctx = OCtx::default();
                let mut ws = Ws { last_space: true, soft_tail: false };
                if local(&c) == "frame" {
                    self.o_frame(c, &ctx, &mut runs, depth + 1);
                } else {
                    let sub = OCtx { link: oa(&c, O_XLINK, "href").map(String::from), ..ctx };
                    self.o_inline(c, &sub, &mut runs, &mut ws, depth + 1);
                }
                if !runs.is_empty() {
                    out.push(ImpBlock::Para(ImpParagraph { runs, ..Default::default() }));
                }
                out.extend(self.extra.drain(..).map(ImpBlock::Para));
            }
            (O_DRAW | O_DR3D, _) => self.warn.add(W::Drawing),
            _ => {}
        }
    }

    fn new_list_id(&mut self, key: &str) -> String {
        self.list_counter += 1;
        format!("{}#{}", if key.is_empty() { "lista" } else { key }, self.list_counter)
    }

    fn o_list(&mut self, l: XNode, parent: Option<&OListCtx>, out: &mut Vec<ImpBlock>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let own = oa(&l, O_TEXT, "style-name").map(String::from);
        let mut ctx = match parent {
            Some(p) => OListCtx { style: own.or_else(|| p.style.clone()), id: p.id.clone(), level: (p.level + 1).min(9), start: None },
            None => {
                let key = own.clone().unwrap_or_default();
                let cont = oa(&l, O_TEXT, "continue-list").and_then(|x| self.list_xml_ids.get(x).cloned()).or_else(|| {
                    (oa(&l, O_TEXT, "continue-numbering") == Some("true")).then(|| self.last_list.get(&key).cloned()).flatten()
                });
                let id = match cont {
                    Some(id) => id,
                    None => self.new_list_id(&key),
                };
                if let Some(x) = oa(&l, O_XML, "id") {
                    self.list_xml_ids.insert(x.to_string(), id.clone());
                }
                self.last_list.insert(key, id.clone());
                OListCtx { style: own, id, level: 0, start: None }
            }
        };
        for item in l.children().filter(|c| c.is_element()) {
            let header = is_o(&item, O_TEXT, "list-header");
            if !header && !is_o(&item, O_TEXT, "list-item") {
                continue;
            }
            if let Some(sv) = oa(&item, O_TEXT, "start-value").and_then(num_u32) {
                if parent.is_none() {
                    let key = ctx.style.clone().unwrap_or_default();
                    ctx.id = self.new_list_id(&key);
                    self.last_list.insert(key, ctx.id.clone());
                }
                ctx.start = Some(sv);
            }
            let mut first = !header;
            for c in item.children().filter(|c| c.is_element()) {
                if is_o(&c, O_TEXT, "p") || is_o(&c, O_TEXT, "h") {
                    let arg = if first { ListArg::Item(&ctx) } else { ListArg::Continue(&ctx) };
                    self.o_paragraph(c, local(&c) == "h", arg, out, depth + 1);
                    first = false;
                } else if is_o(&c, O_TEXT, "list") {
                    self.o_list(c, Some(&ctx), out, depth + 1);
                    first = false;
                } else {
                    self.o_block(c, out, depth + 1);
                }
            }
        }
    }

    fn list_entry(&self, ctx: &OListCtx, para_list_style: Option<&str>) -> ImpList {
        let ls = ctx.style.as_deref().or(para_list_style).and_then(|s| self.list_style(s));
        let lvl = ls.and_then(|l| l.get(&ctx.level).or_else(|| (0..ctx.level).rev().find_map(|k| l.get(&k))));
        match lvl {
            Some(l) => ImpList {
                id: ctx.id.clone(),
                level: ctx.level,
                kind: l.kind.clone(),
                start: ctx.start.unwrap_or(l.start),
                chain: l.chain,
                suffix: l.suffix.clone(),
                prefix: l.prefix.clone(),
                left: l.left,
                hanging: l.hanging,
            },
            None => ImpList {
                id: ctx.id.clone(),
                level: ctx.level,
                kind: ImpListKind::Bullet("•".into()),
                start: ctx.start.unwrap_or(1),
                chain: false,
                suffix: String::new(),
                prefix: String::new(),
                left: None,
                hanging: None,
            },
        }
    }

    fn para_style(&self, name: Option<&str>) -> PStyle {
        let Some(name) = name else { return PStyle::default() };
        let Some(a) = self.auto_get("paragraph", name) else {
            return PStyle { common: Some(name.to_string()), ..Default::default() };
        };
        let mut ps = PStyle {
            common: a.parent.clone(),
            fmt: a.para.clone(),
            chars: a.chars.clone(),
            list_style: a.list_style.clone(),
            master: a.master.as_deref().is_some_and(|m| !m.is_empty()),
            break_after: a.break_after,
        };
        if ps.fmt.outline_level.is_none() {
            ps.fmt.outline_level = a.outline;
        }
        if let Some(p) = a.size_pct {
            ps.chars.size = self.style_size(ps.common.as_deref()).map(|b| b * p / 100.0);
        }
        ps
    }

    fn o_paragraph(&mut self, p: XNode, heading: bool, list: ListArg, out: &mut Vec<ImpBlock>, depth: usize) {
        let ps = self.para_style(oa(&p, O_TEXT, "style-name"));
        let mut para = ImpParagraph { style: ps.common.clone(), fmt: ps.fmt.clone(), ..Default::default() };
        if heading {
            let lvl = oa(&p, O_TEXT, "outline-level").and_then(num_u32).unwrap_or(1).clamp(1, 10);
            para.fmt.outline_level = Some((lvl - 1) as u8);
        }
        match self.break_next.take() {
            Some('c') => para.fmt.column_break_before = Some(true),
            Some(_) => para.fmt.page_break_before = Some(true),
            None => {}
        }
        if ps.master && !self.first_block {
            para.fmt.page_break_before = Some(true);
        }
        self.first_block = false;
        let own_list = match &ps.list_style {
            Some(ls) if !ls.is_empty() => Some(ls.clone()),
            Some(_) => None,
            None => self.style_list_style(ps.common.as_deref()),
        };
        match list {
            ListArg::Item(ctx) => para.list = Some(self.list_entry(ctx, own_list.as_deref())),
            ListArg::Continue(ctx) => {
                para.no_list = true;
                if para.fmt.left.is_none() {
                    para.fmt.left = self.list_entry(ctx, own_list.as_deref()).left;
                }
            }
            ListArg::None => {
                // Outside text:list a paragraph is in no list, whatever its style says; a
                // heading keeps its outline number unless it's marked as unnumbered.
                let unnumbered = oa(&p, O_TEXT, "is-list-header") == Some("true");
                if (!heading && (own_list.is_some() || ps.list_style.as_deref() == Some(""))) || unnumbered {
                    para.no_list = true;
                }
            }
        }
        let ctx = OCtx { style: None, fmt: ps.chars.clone(), link: None, base_size: self.style_size(ps.common.as_deref()) };
        let mut runs = Vec::new();
        let mut ws = Ws { last_space: true, soft_tail: false };
        self.o_inline(p, &ctx, &mut runs, &mut ws, depth + 1);
        if ws.soft_tail {
            trim_soft_space(&mut runs);
        }
        para.runs = runs;
        if let Some(b) = ps.break_after {
            self.break_next = Some(b);
        }
        out.push(ImpBlock::Para(para));
        out.extend(self.extra.drain(..).map(ImpBlock::Para));
    }

    fn span_ctx(&self, ctx: &OCtx, name: Option<&str>) -> OCtx {
        let mut sub = ctx.clone();
        let Some(name) = name else { return sub };
        if let Some(a) = self.auto_get("text", name) {
            let mut ch = a.chars.clone();
            if let Some(p) = a.size_pct {
                ch.size = ctx.fmt.size.or(ctx.base_size).map(|b| b * p / 100.0);
            }
            merge_char(&mut sub.fmt, &ch);
            if let Some(parent) = &a.parent {
                sub.style = Some(parent.clone());
            }
        } else if self.common.contains_key(&skey("text", name)) {
            sub.style = Some(name.to_string());
        }
        sub
    }

    fn o_inline(&mut self, node: XNode, ctx: &OCtx, runs: &mut Vec<ImpRun>, ws: &mut Ws, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let push = |runs: &mut Vec<ImpRun>, ws: &mut Ws, t: &str| {
            push_text(runs, t, ctx.style.as_deref(), &ctx.fmt, ctx.link.as_deref());
            ws.last_space = false;
            ws.soft_tail = false;
        };
        for c in node.children() {
            if c.is_text() {
                let mut s = String::new();
                for ch in c.text().unwrap_or("").chars() {
                    if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                        if !ws.last_space {
                            s.push(' ');
                            ws.last_space = true;
                            ws.soft_tail = true;
                        }
                    } else {
                        s.push(ch);
                        ws.last_space = false;
                        ws.soft_tail = false;
                    }
                }
                push_text(runs, &s, ctx.style.as_deref(), &ctx.fmt, ctx.link.as_deref());
                continue;
            }
            if !c.is_element() {
                continue;
            }
            let ns = c.tag_name().namespace().unwrap_or("");
            match (ns, local(&c)) {
                (O_TEXT, "span") => {
                    let sub = self.span_ctx(ctx, oa(&c, O_TEXT, "style-name"));
                    self.o_inline(c, &sub, runs, ws, depth + 1);
                }
                (O_TEXT, "a") => {
                    let mut sub = ctx.clone();
                    if let Some(h) = oa(&c, O_XLINK, "href") {
                        sub.link = Some(h.to_string());
                    }
                    if let Some(sn) = oa(&c, O_TEXT, "style-name") {
                        if self.common.contains_key(&skey("text", sn)) {
                            sub.style = Some(sn.to_string());
                        }
                    }
                    self.o_inline(c, &sub, runs, ws, depth + 1);
                }
                (O_TEXT, "s") => {
                    let n = oa(&c, O_TEXT, "c").and_then(num_u32).unwrap_or(1).clamp(1, 1000) as usize;
                    let n = n.min(self.space_budget).max(1);
                    self.space_budget = self.space_budget.saturating_sub(n);
                    push(runs, ws, &" ".repeat(n));
                }
                (O_TEXT, "tab") => push(runs, ws, "\t"),
                (O_TEXT, "line-break") => push(runs, ws, "\u{2028}"),
                (O_TEXT, "page-number") => push(runs, ws, "\u{E010}"),
                (O_TEXT, "page-count") => push(runs, ws, "\u{E011}"),
                (O_TEXT, "note") => {
                    self.o_note(c, ctx, runs, depth);
                    ws.last_space = false;
                    ws.soft_tail = false;
                }
                (O_TEXT, "ruby") => {
                    if let Some(b) = c.children().find(|b| is_o(b, O_TEXT, "ruby-base")) {
                        self.o_inline(b, ctx, runs, ws, depth + 1);
                    }
                }
                (
                    O_TEXT,
                    "bookmark" | "bookmark-start" | "bookmark-end" | "reference-mark" | "reference-mark-start"
                    | "reference-mark-end" | "toc-mark" | "toc-mark-start" | "toc-mark-end" | "alphabetical-index-mark"
                    | "alphabetical-index-mark-start" | "alphabetical-index-mark-end" | "user-index-mark"
                    | "user-index-mark-start" | "user-index-mark-end" | "bibliography-mark" | "soft-page-break"
                    | "change" | "change-start" | "change-end" | "number" | "hidden-text" | "hidden-paragraph"
                    | "list" | "p" | "h",
                ) => {}
                (O_OFFICE, "annotation") => self.warn.add(W::Comment),
                (O_DRAW, "frame") => {
                    self.o_frame(c, ctx, runs, depth + 1);
                    ws.last_space = false;
                    ws.soft_tail = false;
                }
                (O_DRAW, "a") => {
                    let mut sub = ctx.clone();
                    if let Some(h) = oa(&c, O_XLINK, "href") {
                        sub.link = Some(h.to_string());
                    }
                    self.o_inline(c, &sub, runs, ws, depth + 1);
                }
                (O_DRAW | O_DR3D, _) => self.warn.add(W::Drawing),
                // Fields and metadata show their text.
                (O_TEXT, _) => self.o_inline(c, ctx, runs, ws, depth + 1),
                _ => {}
            }
        }
    }

    fn o_note(&mut self, n: XNode, ctx: &OCtx, runs: &mut Vec<ImpRun>, depth: usize) {
        let end = oa(&n, O_TEXT, "note-class") == Some("endnote");
        let Some(body) = n.children().find(|c| is_o(c, O_TEXT, "note-body")) else { return };
        let brk = self.break_next.take();
        let extra = std::mem::take(&mut self.extra);
        let first = self.first_block;
        let mut blocks = Vec::new();
        self.o_blocks(body, &mut blocks, depth + 1);
        self.break_next = brk;
        self.extra = extra;
        self.first_block = first;
        let mut paras = Vec::new();
        flatten(blocks, &mut paras);
        trim_note_start(&mut paras);
        self.notes.push(ImpNote { end, paras });
        let cite = self.note_style[end as usize].clone().filter(|s| self.common.contains_key(&skey("text", s)));
        runs.push(ImpRun {
            note: Some(self.notes.len() - 1),
            style: cite.or_else(|| ctx.style.clone()),
            fmt: ctx.fmt.clone(),
            ..Default::default()
        });
    }

    fn o_image_data(&mut self, im: XNode) -> ImgData {
        if let Some(href) = oa(&im, O_XLINK, "href").filter(|h| !h.is_empty()) {
            let h = href.trim_start_matches("./");
            if h.contains("://") || h.starts_with('/') || h.starts_with("..") {
                return ImgData::Linked;
            }
            let Some(z) = self.zip.as_mut() else { return ImgData::Linked };
            return match z.read(h, &mut self.warn) {
                Some(d) => ImgData::Found(d, Some(h.to_string())),
                None => ImgData::Missing,
            };
        }
        if let Some(bin) = im.children().find(|c| is_o(c, O_OFFICE, "binary-data")) {
            let text = all_text(bin);
            if text.len() / 4 * 3 > MAX_IMAGES.saturating_sub(self.images.total) {
                self.warn.add(W::ImageCap);
                return ImgData::Missing;
            }
            let d = base64_decode(&text);
            if !d.is_empty() {
                return ImgData::Found(d, None);
            }
        }
        ImgData::Missing
    }

    fn o_frame(&mut self, f: XNode, ctx: &OCtx, runs: &mut Vec<ImpRun>, depth: usize) {
        let w = oa(&f, O_SVG, "width").and_then(length_pt).unwrap_or(0.0);
        let h = oa(&f, O_SVG, "height").and_then(length_pt).unwrap_or(0.0);
        let floating = !matches!(oa(&f, O_TEXT, "anchor-type"), None | Some("as-char"));
        let object = f.children().any(|c| {
            c.is_element()
                && c.tag_name().namespace() == Some(O_DRAW)
                && matches!(local(&c), "object" | "object-ole" | "plugin" | "applet" | "floating-frame")
        });
        let imgs: Vec<XNode> = f.children().filter(|c| is_o(c, O_DRAW, "image")).collect();
        if !imgs.is_empty() {
            let mut found: Vec<(Vec<u8>, String, Option<String>)> = Vec::new();
            let mut linked = false;
            for im in imgs {
                match self.o_image_data(im) {
                    ImgData::Found(d, src) => {
                        let ext = sniff_image(&d).map(String::from).unwrap_or_else(|| {
                            src.as_deref()
                                .and_then(|s| s.rsplit_once('.'))
                                .map(|(_, e)| e.to_ascii_lowercase())
                                .unwrap_or_default()
                        });
                        found.push((d, ext, src));
                    }
                    ImgData::Linked => linked = true,
                    ImgData::Missing => {}
                }
            }
            // A frame may hold the same picture twice (say SVG and a PNG fallback): take a bitmap.
            let pick = found.iter().position(|c| is_raster(&c.1)).or_else(|| {
                found.iter().position(|c| !matches!(c.1.as_str(), "wmf" | "emf" | "svm" | "pdf" | ""))
            });
            if let Some(i) = pick {
                let (data, ext, src) = found.swap_remove(i);
                let name = format!("image.{ext}");
                if let Some(idx) = self.images.add(&mut self.warn, src.as_deref(), data, &name, w, h) {
                    runs.push(ImpRun {
                        image: Some(idx),
                        style: ctx.style.clone(),
                        fmt: ctx.fmt.clone(),
                        link: ctx.link.clone(),
                        ..Default::default()
                    });
                    if floating {
                        self.warn.add(W::Floating);
                    }
                }
            } else if object {
                self.warn.add(W::Object);
            } else if !found.is_empty() {
                self.warn.add(W::Metafile);
            } else if linked {
                self.warn.add(W::LinkedImage);
            } else {
                self.warn.add(W::MissingImage);
            }
            return;
        }
        if let Some(tb) = f.children().find(|c| is_o(c, O_DRAW, "text-box")) {
            self.warn.add(W::TextBox);
            let extra = std::mem::take(&mut self.extra);
            let brk = self.break_next.take();
            let first = self.first_block;
            let mut blocks = Vec::new();
            self.o_blocks(tb, &mut blocks, depth + 1);
            self.extra = extra;
            self.break_next = brk;
            self.first_block = first;
            flatten(blocks, &mut self.extra);
            return;
        }
        self.warn.add(if object { W::Object } else { W::Drawing });
    }

    fn o_table(&mut self, t: XNode, depth: usize) -> ImpTable {
        let mut cols: Vec<(Option<f64>, Option<f64>)> = Vec::new();
        self.o_columns(t, &mut cols, 0);
        let mut out = ImpTable::default();
        self.o_rows(t, &mut out, false, depth);
        if !cols.is_empty() && cols.iter().all(|c| c.0.is_some()) {
            out.col_widths = cols.iter().map(|c| c.0.unwrap_or(0.0)).collect();
        } else if !cols.is_empty() && cols.iter().all(|c| c.1.is_some()) {
            // Only relative widths: share the table's width (or the text area's).
            let total: f64 = cols.iter().filter_map(|c| c.1).sum();
            let width = oa(&t, O_TABLE, "style-name")
                .and_then(|s| self.style_get("table", s))
                .and_then(|s| s.table_width)
                .unwrap_or(self.text_width);
            if total > 0.0 && width > 0.0 {
                out.col_widths = cols.iter().map(|c| c.1.unwrap_or(0.0) / total * width).collect();
            }
        }
        out
    }

    fn o_columns(&self, parent: XNode, cols: &mut Vec<(Option<f64>, Option<f64>)>, depth: usize) {
        for c in parent.children().filter(|c| c.is_element() && c.tag_name().namespace() == Some(O_TABLE)) {
            match local(&c) {
                "table-column" => {
                    let rep = oa(&c, O_TABLE, "number-columns-repeated").and_then(num_u32).unwrap_or(1).clamp(1, 1024);
                    let st = oa(&c, O_TABLE, "style-name").and_then(|s| self.style_get("table-column", s));
                    let w = (st.and_then(|s| s.col_width), st.and_then(|s| s.rel_width));
                    for _ in 0..rep {
                        if cols.len() < 1024 {
                            cols.push(w);
                        }
                    }
                }
                "table-columns" | "table-header-columns" | "table-column-group" if depth < 8 => {
                    self.o_columns(c, cols, depth + 1)
                }
                _ => {}
            }
        }
    }

    fn o_rows(&mut self, parent: XNode, t: &mut ImpTable, header: bool, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in parent.children().filter(|c| c.is_element() && c.tag_name().namespace() == Some(O_TABLE)) {
            match local(&c) {
                "table-header-rows" => self.o_rows(c, t, true, depth + 1),
                "table-rows" | "table-row-group" => self.o_rows(c, t, header, depth + 1),
                "table-row" => {
                    let rep = oa(&c, O_TABLE, "number-rows-repeated").and_then(num_u32).unwrap_or(1).clamp(1, 100);
                    let cells = self.o_cells(c, depth);
                    for _ in 0..rep {
                        if t.rows.len() >= 10_000 || self.cell_budget < cells.len() {
                            break;
                        }
                        self.cell_budget -= cells.len();
                        t.rows.push(cells.clone());
                        if header && t.header_rows + 1 == t.rows.len() {
                            t.header_rows += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn o_cells(&mut self, row: XNode, depth: usize) -> Vec<ImpCell> {
        let mut cells = Vec::new();
        for c in row.children().filter(|c| is_o(c, O_TABLE, "table-cell")) {
            let span = |a: &str| oa(&c, O_TABLE, a).and_then(num_u32).unwrap_or(1).clamp(1, 1000);
            let (colspan, rowspan) = (span("number-columns-spanned"), span("number-rows-spanned"));
            let rep = oa(&c, O_TABLE, "number-columns-repeated").and_then(num_u32).unwrap_or(1).clamp(1, 100);
            let shading = oa(&c, O_TABLE, "style-name").and_then(|s| self.style_get("table-cell", s)).and_then(|s| s.cell_bg);
            let mut blocks = Vec::new();
            self.o_blocks(c, &mut blocks, depth + 1);
            let mut paras = Vec::new();
            for b in blocks {
                match b {
                    ImpBlock::Para(p) => paras.push(p),
                    nested => {
                        self.warn.add(W::NestedTable);
                        flatten(vec![nested], &mut paras);
                    }
                }
            }
            if paras.is_empty() {
                paras.push(ImpParagraph::default());
            }
            for _ in 0..rep {
                if cells.len() >= 1000 {
                    break;
                }
                cells.push(ImpCell { paras: paras.clone(), colspan, rowspan, shading });
            }
        }
        cells
    }
}

fn odt_layout(pl: XNode) -> ImpPage {
    let mut page = ImpPage { w: 595.3, h: 841.9, margins: [56.7; 4], columns: 1, gutter: 0.0 };
    let Some(p) = pl.children().find(|c| is_o(c, O_STYLE, "page-layout-properties")) else { return page };
    let fo = |n: &str| oa(&p, O_FO, n).and_then(length_pt);
    if let Some(v) = fo("page-width") {
        page.w = v;
    }
    if let Some(v) = fo("page-height") {
        page.h = v;
    }
    if let Some(m) = fo("margin") {
        page.margins = [m; 4];
    }
    for (i, k) in ["margin-top", "margin-right", "margin-bottom", "margin-left"].iter().enumerate() {
        if let Some(v) = fo(k) {
            page.margins[i] = v;
        }
    }
    if let Some(c) = p.children().find(|c| is_o(c, O_STYLE, "columns")) {
        page.columns = oa(&c, O_FO, "column-count").and_then(num_u32).unwrap_or(1).clamp(1, 20);
        page.gutter = oa(&c, O_FO, "column-gap").and_then(length_pt).unwrap_or(0.0);
    }
    page
}

/// Drops the one space XML layout left at the end of a paragraph.
fn trim_soft_space(runs: &mut Vec<ImpRun>) {
    if let Some(r) = runs.last_mut() {
        if r.note.is_none() && r.image.is_none() && r.text.ends_with(' ') {
            r.text.pop();
            if r.text.is_empty() {
                runs.pop();
            }
        }
    }
}

// =================================================================================================
// RTF
// =================================================================================================

enum Tok<'a> {
    Open,
    Close,
    Word(&'a [u8], Option<i32>),
    Hex(u8),
    Sym(u8),
    Text(&'a [u8]),
    Bin(&'a [u8]),
    Eof,
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn next_tok(&mut self) -> Tok<'a> {
        loop {
            let Some(&c) = self.b.get(self.i) else { return Tok::Eof };
            match c {
                b'{' => {
                    self.i += 1;
                    return Tok::Open;
                }
                b'}' => {
                    self.i += 1;
                    return Tok::Close;
                }
                b'\\' => {
                    if let Some(t) = self.control() {
                        return t;
                    }
                }
                b'\r' | b'\n' | 0 => self.i += 1,
                _ => {
                    let s = self.i;
                    while let Some(&c) = self.b.get(self.i) {
                        if matches!(c, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0) {
                            break;
                        }
                        self.i += 1;
                    }
                    return Tok::Text(&self.b[s..self.i]);
                }
            }
        }
    }

    /// After a backslash: a control word (letters, optional signed number, one delimiting
    /// space), a control symbol, or \'hh.
    fn control(&mut self) -> Option<Tok<'a>> {
        self.i += 1;
        let Some(&c) = self.b.get(self.i) else { return Some(Tok::Eof) };
        if c.is_ascii_alphabetic() {
            let s = self.i;
            while self.i < self.b.len() && self.b[self.i].is_ascii_alphabetic() && self.i - s < 32 {
                self.i += 1;
            }
            let name = &self.b[s..self.i];
            let neg = self.b.get(self.i) == Some(&b'-') && self.b.get(self.i + 1).is_some_and(u8::is_ascii_digit);
            if neg {
                self.i += 1;
            }
            let mut param = None;
            if self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                let mut v: i64 = 0;
                while let Some(&d) = self.b.get(self.i) {
                    if !d.is_ascii_digit() {
                        break;
                    }
                    v = (v * 10 + (d - b'0') as i64).min(i32::MAX as i64);
                    self.i += 1;
                }
                param = Some(if neg { -v } else { v } as i32);
            }
            if self.b.get(self.i) == Some(&b' ') {
                self.i += 1;
            }
            if name == b"bin" {
                let n = param.unwrap_or(0).max(0) as usize;
                let end = self.i.saturating_add(n).min(self.b.len());
                let data = &self.b[self.i..end];
                self.i = end;
                return Some(Tok::Bin(data));
            }
            return Some(Tok::Word(name, param));
        }
        self.i += 1;
        Some(match c {
            b'\'' => {
                let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
                match (hex(self.b.get(self.i)), hex(self.b.get(self.i + 1))) {
                    (Some(h), Some(l)) => {
                        self.i += 2;
                        Tok::Hex((h * 16 + l) as u8)
                    }
                    _ => return None,
                }
            }
            b'\\' | b'{' | b'}' => Tok::Text(&self.b[self.i - 1..self.i]),
            b'\r' | b'\n' => Tok::Word(b"par", None),
            b'\t' => Tok::Word(b"tab", None),
            _ => Tok::Sym(c),
        })
    }
}

/// Character formatting with every value set (RTF only says what changes).
#[derive(Clone, Debug, PartialEq)]
struct RChar {
    font: Option<i32>,
    /// Half-points.
    size: i32,
    bold: bool,
    italic: bool,
    ul: bool,
    uldb: bool,
    strike: bool,
    caps: bool,
    scaps: bool,
    pos: i8,
    color: i32,
    hl: i32,
    /// Twips.
    spacing: i32,
    /// Half-points.
    raise: i32,
    hscale: i32,
    lang: Option<i32>,
    hidden: bool,
    cstyle: Option<i32>,
}

impl Default for RChar {
    fn default() -> Self {
        RChar {
            font: None,
            size: 24,
            bold: false,
            italic: false,
            ul: false,
            uldb: false,
            strike: false,
            caps: false,
            scaps: false,
            pos: 0,
            color: 0,
            hl: 0,
            spacing: 0,
            raise: 0,
            hscale: 100,
            lang: None,
            hidden: false,
            cstyle: None,
        }
    }
}

impl RChar {
    /// Unlike the defaults in every value: replaying a style's words over both tells which
    /// values the style sets.
    fn odd() -> Self {
        RChar {
            font: Some(i32::MIN),
            size: 1,
            bold: true,
            italic: true,
            ul: true,
            uldb: true,
            strike: true,
            caps: true,
            scaps: true,
            pos: 1,
            color: -1,
            hl: -1,
            spacing: -1,
            raise: -1,
            hscale: -1,
            lang: Some(-1),
            hidden: true,
            cstyle: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct RPara {
    style: Option<i32>,
    align: ImpAlign,
    li: i32,
    ri: i32,
    fi: i32,
    sb: i32,
    sa: i32,
    sl: i32,
    slmult: bool,
    sbauto: bool,
    saauto: bool,
    keepn: bool,
    keep: bool,
    pagebb: bool,
    widctl: bool,
    tabs: Vec<ImpTab>,
    tab_kind: ImpTabKind,
    tab_leader: Option<char>,
    shading: i32,
    outline: Option<u8>,
    ls: Option<i32>,
    ilvl: i32,
    intbl: bool,
}

impl Default for RPara {
    fn default() -> Self {
        RPara {
            style: None,
            align: ImpAlign::Left,
            li: 0,
            ri: 0,
            fi: 0,
            sb: 0,
            sa: 0,
            sl: 0,
            slmult: false,
            sbauto: false,
            saauto: false,
            keepn: false,
            keep: false,
            pagebb: false,
            widctl: false,
            tabs: Vec::new(),
            tab_kind: ImpTabKind::Left,
            tab_leader: None,
            shading: 0,
            outline: None,
            ls: None,
            ilvl: 0,
            intbl: false,
        }
    }
}

/// Applies a character formatting word; false when it isn't one.
fn rtf_char_word(c: &mut RChar, w: &str, p: Option<i32>) -> bool {
    let on = p != Some(0);
    let v = p.unwrap_or(0);
    match w {
        "f" => c.font = p,
        "fs" => {
            if v > 0 {
                c.size = v.min(3276);
            }
        }
        "b" => c.bold = on,
        "i" => c.italic = on,
        "ul" | "ulw" | "uld" | "uldash" | "uldashd" | "uldashdd" | "ulth" | "ulwave" | "ulhwave" | "ululdbwave"
        | "ulldash" | "ulthd" | "ulthdash" | "ulthdashd" | "ulthdashdd" | "ulthldash" => {
            c.ul = on;
            c.uldb = false;
        }
        "uldb" => {
            c.ul = on;
            c.uldb = on;
        }
        "ulnone" => {
            c.ul = false;
            c.uldb = false;
        }
        "strike" | "striked" => c.strike = on,
        "caps" => c.caps = on,
        "scaps" => c.scaps = on,
        "v" => c.hidden = on,
        "super" => c.pos = if on { 1 } else { 0 },
        "sub" => c.pos = if on { -1 } else { 0 },
        "nosupersub" => c.pos = 0,
        "up" => c.raise = p.unwrap_or(6),
        "dn" => c.raise = -p.unwrap_or(6),
        "cf" => c.color = v,
        "highlight" | "chcbpat" | "cb" => c.hl = v,
        "expnd" => c.spacing = v.saturating_mul(5),
        "expndtw" => c.spacing = v,
        "charscalex" => c.hscale = if v > 0 { v } else { 100 },
        "lang" => c.lang = p,
        _ => return false,
    }
    true
}

/// Applies a paragraph formatting word; false when it isn't one.
fn rtf_para_word(pa: &mut RPara, w: &str, p: Option<i32>) -> bool {
    let on = p != Some(0);
    let v = p.unwrap_or(0);
    match w {
        "ql" => pa.align = ImpAlign::Left,
        "qc" => pa.align = ImpAlign::Center,
        "qr" => pa.align = ImpAlign::Right,
        "qj" | "qd" => pa.align = ImpAlign::Justify,
        "li" | "lin" => pa.li = v,
        "ri" | "rin" => pa.ri = v,
        "fi" => pa.fi = v,
        "sb" => pa.sb = v,
        "sa" => pa.sa = v,
        "sbauto" => pa.sbauto = v == 1,
        "saauto" => pa.saauto = v == 1,
        "sl" => pa.sl = v,
        "slmult" => pa.slmult = v == 1,
        "keepn" => pa.keepn = on,
        "keep" => pa.keep = on,
        "pagebb" => pa.pagebb = on,
        "widctlpar" => pa.widctl = true,
        "nowidctlpar" => pa.widctl = false,
        "tqr" => pa.tab_kind = ImpTabKind::Right,
        "tqc" => pa.tab_kind = ImpTabKind::Center,
        "tqdec" => pa.tab_kind = ImpTabKind::Decimal,
        "tldot" => pa.tab_leader = Some('.'),
        "tlhyph" => pa.tab_leader = Some('-'),
        "tlul" | "tlth" => pa.tab_leader = Some('_'),
        "tlmdot" => pa.tab_leader = Some('·'),
        "tleq" => pa.tab_leader = Some('='),
        "tx" => {
            if pa.tabs.len() < 256 {
                pa.tabs.push(ImpTab { pos: v as f64 / 20.0, kind: pa.tab_kind, leader: pa.tab_leader });
            }
            pa.tab_kind = ImpTabKind::Left;
            pa.tab_leader = None;
        }
        "tb" => {
            pa.tab_kind = ImpTabKind::Left;
            pa.tab_leader = None;
        }
        "cbpat" => pa.shading = v,
        "outlinelevel" => pa.outline = (0..9).contains(&v).then_some(v as u8),
        "ls" => pa.ls = p,
        "ilvl" => pa.ilvl = v.clamp(0, 8),
        "intbl" => pa.intbl = true,
        "itap" => pa.intbl = v >= 1,
        _ => return false,
    }
    true
}

/// Windows language ids to tags.
fn lcid_tag(id: i32) -> Option<&'static str> {
    Some(match id {
        1033 => "en-US",
        2057 => "en-GB",
        1046 => "pt-BR",
        2070 => "pt-PT",
        _ => match id & 0x3FF {
            0x0A => "es",
            0x09 => "en",
            0x0C => "fr",
            0x07 => "de",
            0x10 => "it",
            0x03 => "ca",
            0x16 => "pt",
            _ => return None,
        },
    })
}

/// Windows font character sets to code pages (the single-byte ones read here).
fn charset_cp(cs: i32, doc_cp: u32) -> u32 {
    match cs {
        0 => 1252,
        238 => 1250,
        204 => 1251,
        77 => 10000,
        _ => doc_cp,
    }
}

fn diff_char(full: &ImpChar, base: &ImpChar) -> ImpChar {
    let mut out = ImpChar::default();
    macro_rules! d {
        ($($f:ident),*) => { $( if full.$f != base.$f { out.$f = full.$f.clone(); } )* };
    }
    d!(font, size, bold, italic, underline, double_underline, strike, caps, small_caps, position, color,
       highlight, spacing, raise, hscale, lang, hidden);
    // Automatic colour over a coloured style: say black.
    if full.color.is_none() && base.color.is_some() {
        out.color = Some([0, 0, 0]);
    }
    out
}

fn diff_para(full: &ImpPara, base: &ImpPara) -> ImpPara {
    let mut out = ImpPara::default();
    macro_rules! d {
        ($($f:ident),*) => { $( if full.$f != base.$f { out.$f = full.$f.clone(); } )* };
    }
    d!(align, left, right, first, before, after, line, keep_next, keep_together, page_break_before,
       column_break_before, widow_control, tabs, shading, outline_level);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dest {
    Body,
    Skip,
    /// Inside shapes and objects: words count, text doesn't.
    NoText,
    FontTbl,
    ColorTbl,
    StyleSheet,
    StyleEntry,
    Info,
    Title,
    FieldInst,
    ListTable,
    List,
    ListLevel,
    LevelText,
    ListOverrides,
    ListOverride,
    Pict,
    SpName,
    SpValue,
}

/// What closing a group finishes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum GKind {
    Plain,
    Footnote,
    Header(bool),
    Footer(bool),
    Field,
    Pict,
    StyleSheet,
    StyleEntry,
    List,
    ListLevel,
    ListOverride,
    Info,
    Title,
    Shape,
    Sp,
}

#[derive(Clone)]
struct RGroup {
    dest: Dest,
    ch: RChar,
    pa: RPara,
    uc: i32,
    kind: GKind,
}

struct RRun {
    text: String,
    ch: RChar,
    link: Option<String>,
    note: Option<usize>,
    image: Option<usize>,
}

#[derive(Clone, Debug, Default)]
struct CellDef {
    x: i32,
    hfirst: bool,
    hcont: bool,
    vfirst: bool,
    vcont: bool,
    shade: i32,
}

#[derive(Clone, Debug, Default)]
struct RowDef {
    left: i32,
    header: bool,
    cells: Vec<CellDef>,
}

type RRow = (Vec<Vec<ImpParagraph>>, RowDef);

/// Where text goes: the body, a note, a header or a footer.
#[derive(Default)]
struct Stream {
    blocks: Vec<ImpBlock>,
    runs: Vec<RRun>,
    cell_paras: Vec<ImpParagraph>,
    row_cells: Vec<Vec<ImpParagraph>>,
    rows: Vec<RRow>,
    rowdef: RowDef,
    pending_cell: CellDef,
    end_note: bool,
}

#[derive(Default)]
struct RStyleDef {
    id: i32,
    chars: bool,
    table: bool,
    name: String,
    name_done: bool,
    based: Option<i32>,
    next: Option<i32>,
    words: Vec<(String, Option<i32>)>,
}

#[derive(Clone, Debug, Default)]
struct RLevel {
    nfc: Option<i32>,
    nfcn: Option<i32>,
    start: Option<i32>,
    text: Vec<char>,
    font: Option<i32>,
    li: Option<i32>,
    fi: Option<i32>,
}

struct RField {
    instr: String,
    kind: FieldKind,
    result: bool,
    emitted: bool,
    /// The field sits in body text (not inside another field's instruction).
    in_body: bool,
}

#[derive(Default)]
struct Pict {
    kind: Option<&'static str>,
    data: Vec<u8>,
    nibble: Option<u8>,
    over: bool,
    picw: i32,
    pich: i32,
    goalw: i32,
    goalh: i32,
    scalex: i32,
    scaley: i32,
}

#[derive(Default)]
struct RPage {
    any: bool,
    doc: [Option<i32>; 6],
    sect: [Option<i32>; 6],
    cols: Option<i32>,
    colsx: Option<i32>,
}

/// Words that may follow \* and are read here (any other \* group is skipped).
static RTF_KNOWN: [&str; 39] = [
    "footnote", "fldinst", "fldrslt", "field", "shpinst", "shppict", "shp", "shpgrp", "sp", "sn", "sv", "shptxt", "cs",
    "ts", "ds", "listtable", "listoverridetable", "list", "listlevel", "leveltext", "listoverride", "ud", "upr",
    "title", "pict", "header", "headerr", "headerl", "headerf", "footer", "footerr", "footerl", "footerf", "info",
    "stylesheet", "fonttbl", "colortbl", "result", "object",
];

/// Groups whose text isn't document text.
static RTF_SKIP: [&str; 72] = [
    "author", "operator", "keywords", "comment", "doccomm", "subject", "company", "category", "manager", "hlinkbase",
    "xe", "tc", "txe", "rxe", "annotation", "atnid", "atnauthor", "atnref", "atntime", "atndate", "atnicn",
    "atrfstart", "atrfend", "revtbl", "creatim", "revtim", "printim", "buptim", "template", "docvar", "fchars",
    "lchars", "listtext", "pntext", "pn", "pnseclvl", "nonshppict", "shprslt", "objdata", "objclass", "objname",
    "objalias", "objsect", "nonesttables", "nesttableprops", "ftnsep", "ftnsepc", "ftncn", "aftnsep", "aftnsepc",
    "aftncn", "bkmkstart", "bkmkend", "fldtype", "datafield", "pgdsctbl", "rsidtbl", "generator", "xmlnstbl",
    "mmathPr", "themedata", "colorschememapping", "datastore", "latentstyles", "userprops", "falt", "panose",
    "picprop", "blipuid", "listpicture", "do", "formfield",
];

struct Rtf {
    root: RGroup,
    stack: Vec<RGroup>,
    overflow: usize,
    star: bool,
    skip: i32,
    high: Option<u32>,
    cp: u32,
    deff: Option<i32>,
    deflang: Option<i32>,
    fonts: HashMap<i32, (String, i32)>,
    font_num: Option<i32>,
    font_name: String,
    font_cs: i32,
    colors: Vec<Option<[u8; 3]>>,
    rgb: [i32; 3],
    rgb_set: bool,
    styles: Vec<RStyleDef>,
    style_cur: Option<RStyleDef>,
    para_styles: HashMap<i32, (RPara, RChar)>,
    char_words: HashMap<i32, Vec<(String, Option<i32>)>>,
    /// Character styles left out (Word's empty "Default Paragraph Font").
    skipped_cs: HashSet<i32>,
    lists: HashMap<i32, Vec<RLevel>>,
    list_levels: Vec<RLevel>,
    list_id: i32,
    level: Option<RLevel>,
    overrides: HashMap<i32, i32>,
    ov: (i32, i32),
    streams: Vec<Stream>,
    notes: Vec<ImpNote>,
    header: [Option<Vec<ImpParagraph>>; 2],
    footer: [Option<Vec<ImpParagraph>>; 2],
    title: Option<String>,
    title_buf: String,
    fields: Vec<RField>,
    picts: Vec<Pict>,
    shapes: Vec<[i32; 4]>,
    sp_name: String,
    page: RPage,
    sects: usize,
    sbk: char,
    brk_next: bool,
    nested_warned: bool,
    final_pa: Option<RPara>,
    images: Images,
    warn: Warn,
}

/// Rich Text Format.
pub fn read_rtf(bytes: &[u8]) -> Result<ImpDoc, String> {
    if !looks_rtf(bytes) {
        return Err(if bytes.iter().all(u8::is_ascii_whitespace) {
            "El archivo RTF está vacío.".into()
        } else {
            "El archivo RTF está dañado: no empieza por «{\\rtf».".into()
        });
    }
    let start = bytes.iter().position(|&b| b == b'{').unwrap_or(0);
    let mut r = Rtf::new();
    let mut lx = Lexer { b: bytes, i: start };
    loop {
        match lx.next_tok() {
            Tok::Eof => break,
            Tok::Open => r.open(),
            Tok::Close => {
                if r.close() {
                    break;
                }
            }
            Tok::Word(w, p) => r.word(w, p),
            Tok::Hex(b) => r.hex(b),
            Tok::Sym(c) => r.symbol(c),
            Tok::Text(t) => r.text(t),
            Tok::Bin(d) => r.bin(d),
        }
    }
    // A cut file: close what is still open.
    while r.stack.len() > 1 {
        r.close_top();
    }
    Ok(r.finish())
}

fn rtf_replay(words: &[(String, Option<i32>)], mut pa: RPara, mut ch: RChar) -> (RPara, RChar) {
    for (w, p) in words {
        match w.as_str() {
            "plain" => ch = RChar::default(),
            "pard" => pa = RPara::default(),
            _ => {
                if !rtf_char_word(&mut ch, w, *p) {
                    rtf_para_word(&mut pa, w, *p);
                }
            }
        }
    }
    (pa, ch)
}

impl Rtf {
    fn new() -> Self {
        let root = RGroup { dest: Dest::Body, ch: RChar::default(), pa: RPara::default(), uc: 1, kind: GKind::Plain };
        Rtf {
            stack: vec![root.clone()],
            root,
            overflow: 0,
            star: false,
            skip: 0,
            high: None,
            cp: 1252,
            deff: None,
            deflang: None,
            fonts: HashMap::new(),
            font_num: None,
            font_name: String::new(),
            font_cs: 0,
            colors: Vec::new(),
            rgb: [0; 3],
            rgb_set: false,
            styles: Vec::new(),
            style_cur: None,
            para_styles: HashMap::new(),
            char_words: HashMap::new(),
            skipped_cs: HashSet::new(),
            lists: HashMap::new(),
            list_levels: Vec::new(),
            list_id: 0,
            level: None,
            overrides: HashMap::new(),
            ov: (0, 0),
            streams: vec![Stream::default()],
            notes: Vec::new(),
            header: [None, None],
            footer: [None, None],
            title: None,
            title_buf: String::new(),
            fields: Vec::new(),
            picts: Vec::new(),
            shapes: Vec::new(),
            sp_name: String::new(),
            page: RPage::default(),
            sects: 0,
            sbk: 'p',
            brk_next: false,
            nested_warned: false,
            final_pa: None,
            images: Images::default(),
            warn: Warn::default(),
        }
    }

    fn top(&self) -> &RGroup {
        self.stack.last().unwrap_or(&self.root)
    }

    fn top_mut(&mut self) -> &mut RGroup {
        if self.stack.is_empty() {
            self.stack.push(self.root.clone());
        }
        let i = self.stack.len() - 1;
        &mut self.stack[i]
    }

    fn stream(&mut self) -> &mut Stream {
        if self.streams.is_empty() {
            self.streams.push(Stream::default());
        }
        let i = self.streams.len() - 1;
        &mut self.streams[i]
    }

    fn set_dest(&mut self, dest: Dest, kind: GKind) {
        let top = self.top_mut();
        top.dest = dest;
        top.kind = kind;
    }

    fn open(&mut self) {
        self.skip = 0;
        self.star = false;
        if self.overflow > 0 || self.stack.len() >= 1000 {
            self.overflow += 1;
            return;
        }
        let top = self.top().clone();
        let mut g = RGroup { kind: GKind::Plain, ..top };
        if g.dest == Dest::StyleSheet {
            g.dest = Dest::StyleEntry;
            g.kind = GKind::StyleEntry;
            self.style_cur = Some(RStyleDef::default());
        }
        self.stack.push(g);
    }

    /// True when the document's own group has closed.
    fn close(&mut self) -> bool {
        self.skip = 0;
        self.star = false;
        if self.overflow > 0 {
            self.overflow -= 1;
            return false;
        }
        if self.stack.len() <= 1 {
            return true;
        }
        self.close_top();
        self.stack.len() <= 1
    }

    fn close_top(&mut self) {
        if self.stack.len() <= 1 {
            return;
        }
        let Some(g) = self.stack.pop() else { return };
        if self.stack.len() == 1 {
            self.final_pa = Some(g.pa.clone());
        }
        if g.dest == Dest::FontTbl {
            self.commit_font();
        }
        match g.kind {
            GKind::Plain | GKind::Info => {}
            GKind::Footnote => {
                if self.streams.len() > 1 {
                    let st = self.end_stream(&g.pa);
                    let mut paras = Vec::new();
                    flatten(st.blocks, &mut paras);
                    trim_note_start(&mut paras);
                    self.notes.push(ImpNote { end: st.end_note, paras });
                    let note = Some(self.notes.len() - 1);
                    if !self.hidden_by_fields() {
                        let ch = self.top().ch.clone();
                        self.stream().runs.push(RRun { text: String::new(), ch, link: None, note, image: None });
                    }
                }
            }
            GKind::Header(primary) | GKind::Footer(primary) => {
                if self.streams.len() > 1 {
                    let st = self.end_stream(&g.pa);
                    let mut paras = Vec::new();
                    flatten(st.blocks, &mut paras);
                    let slot = match g.kind {
                        GKind::Header(_) => &mut self.header[!primary as usize],
                        _ => &mut self.footer[!primary as usize],
                    };
                    if slot.is_none() {
                        *slot = Some(paras);
                    }
                }
            }
            GKind::Field => {
                if let Some(f) = self.fields.pop() {
                    if !f.emitted && f.in_body {
                        if let Some(c) = field_kind(&f.instr).special() {
                            if !self.hidden_by_fields() {
                                self.push_run_text(&c.to_string());
                            }
                        }
                    }
                }
            }
            GKind::Pict => self.finish_pict(),
            GKind::StyleSheet => self.compute_styles(),
            GKind::StyleEntry => {
                if let Some(s) = self.style_cur.take() {
                    let dup = self.styles.iter().any(|o| o.id == s.id && o.chars == s.chars && !o.table);
                    if !s.table && !dup && self.styles.len() < 10_000 {
                        self.styles.push(s);
                    }
                }
            }
            GKind::List => {
                let levels = std::mem::take(&mut self.list_levels);
                self.lists.insert(self.list_id, levels);
            }
            GKind::ListLevel => {
                if let Some(l) = self.level.take() {
                    if self.list_levels.len() < 9 {
                        self.list_levels.push(l);
                    }
                }
            }
            GKind::ListOverride => {
                self.overrides.insert(self.ov.1, self.ov.0);
            }
            GKind::Title => {
                let t = self.title_buf.trim();
                if !t.is_empty() {
                    self.title = Some(t.to_string());
                }
            }
            GKind::Shape => {
                self.shapes.pop();
            }
            GKind::Sp => self.sp_name.clear(),
        }
    }

    // ---- Tokens ----

    fn word(&mut self, name: &[u8], p: Option<i32>) {
        if self.overflow > 0 {
            return;
        }
        let star = std::mem::take(&mut self.star);
        let Ok(w) = std::str::from_utf8(name) else { return };
        let dest = self.top().dest;
        if dest == Dest::Skip {
            return;
        }
        match w {
            "u" => {
                if let Some(n) = p {
                    self.unicode(n);
                }
                return;
            }
            "uc" => {
                self.top_mut().uc = p.unwrap_or(1).clamp(0, 16);
                return;
            }
            _ => {}
        }
        if star && !RTF_KNOWN.contains(&w) {
            self.top_mut().dest = Dest::Skip;
            return;
        }
        let v = p.unwrap_or(0);
        match dest {
            Dest::FontTbl => {
                match w {
                    "f" => {
                        self.commit_font();
                        self.font_num = p;
                        // No \fcharset: the document's code page.
                        self.font_cs = 1;
                    }
                    "fcharset" => self.font_cs = v,
                    _ => {}
                }
                return;
            }
            Dest::ColorTbl => {
                let i = match w {
                    "red" => 0,
                    "green" => 1,
                    "blue" => 2,
                    _ => return,
                };
                self.rgb[i] = v;
                self.rgb_set = true;
                return;
            }
            Dest::StyleEntry => return self.style_word(w, p),
            Dest::StyleSheet | Dest::Title | Dest::SpName => return,
            Dest::ListTable | Dest::List | Dest::ListLevel | Dest::LevelText | Dest::ListOverrides | Dest::ListOverride => {
                return self.list_word(w, p)
            }
            Dest::Info => {
                match w {
                    "title" => {
                        self.set_dest(Dest::Title, GKind::Title);
                        self.title_buf.clear();
                    }
                    "upr" | "ud" => {}
                    _ if self.top().kind != GKind::Info => self.top_mut().dest = Dest::Skip,
                    _ => {}
                }
                return;
            }
            Dest::Pict => return self.pict_word(w, v),
            _ => {}
        }
        if RTF_SKIP.contains(&w) {
            if w == "annotation" {
                self.warn.add(W::Comment);
            }
            self.top_mut().dest = Dest::Skip;
            return;
        }
        match w {
            "fonttbl" => self.set_dest(Dest::FontTbl, GKind::Plain),
            "colortbl" => {
                self.set_dest(Dest::ColorTbl, GKind::Plain);
                self.rgb = [0; 3];
                self.rgb_set = false;
            }
            "stylesheet" => self.set_dest(Dest::StyleSheet, GKind::StyleSheet),
            "info" => self.set_dest(Dest::Info, GKind::Info),
            "listtable" => self.set_dest(Dest::ListTable, GKind::Plain),
            "listoverridetable" => self.set_dest(Dest::ListOverrides, GKind::Plain),
            "footnote" => {
                self.set_dest(Dest::Body, GKind::Footnote);
                self.streams.push(Stream::default());
            }
            "header" | "headerr" | "headerl" | "headerf" | "footer" | "footerr" | "footerl" | "footerf" => {
                let primary = matches!(w, "header" | "headerr" | "footer" | "footerr");
                let kind = if w.starts_with("header") { GKind::Header(primary) } else { GKind::Footer(primary) };
                self.set_dest(Dest::Body, kind);
                self.streams.push(Stream::default());
            }
            "field" => {
                if self.fields.len() < 64 {
                    self.top_mut().kind = GKind::Field;
                    self.fields.push(RField {
                        instr: String::new(),
                        kind: FieldKind::Other,
                        result: false,
                        emitted: false,
                        in_body: dest == Dest::Body,
                    });
                }
            }
            "fldinst" => self.top_mut().dest = Dest::FieldInst,
            "fldrslt" => self.field_result(),
            "pict" => {
                let ok = dest == Dest::Body || (dest == Dest::SpValue && self.sp_name.trim() == "pib");
                if ok {
                    self.set_dest(Dest::Pict, GKind::Pict);
                    self.picts.push(Pict { scalex: 100, scaley: 100, ..Default::default() });
                } else {
                    self.top_mut().dest = Dest::Skip;
                }
            }
            "shppict" => {}
            "shp" | "shpgrp" => {
                self.set_dest(Dest::NoText, GKind::Shape);
                self.shapes.push([0; 4]);
            }
            "shpinst" => self.top_mut().dest = Dest::NoText,
            "sp" => {
                self.set_dest(Dest::NoText, GKind::Sp);
                self.sp_name.clear();
            }
            "sn" => {
                self.top_mut().dest = Dest::SpName;
                self.sp_name.clear();
            }
            "sv" => self.top_mut().dest = Dest::SpValue,
            "shptxt" => {
                self.top_mut().dest = Dest::Body;
                self.warn.add(W::TextBox);
            }
            "shpleft" | "shptop" | "shpright" | "shpbottom" => {
                let i = match w {
                    "shpleft" => 0,
                    "shptop" => 1,
                    "shpright" => 2,
                    _ => 3,
                };
                if let Some(s) = self.shapes.last_mut() {
                    s[i] = v;
                }
            }
            "object" => {
                self.top_mut().dest = Dest::NoText;
                self.warn.add(W::Object);
            }
            "result" => {
                if dest == Dest::NoText {
                    self.top_mut().dest = Dest::Body;
                }
            }
            _ => self.body_word(w, p, dest),
        }
    }

    fn body_word(&mut self, w: &str, p: Option<i32>, dest: Dest) {
        let v = p.unwrap_or(0);
        let special = match w {
            "line" => Some('\u{2028}'),
            "tab" => Some('\t'),
            "page" => Some('\u{000C}'),
            "column" => Some('\u{E000}'),
            "emdash" => Some('—'),
            "endash" => Some('–'),
            "bullet" => Some('•'),
            "lquote" => Some('\u{2018}'),
            "rquote" => Some('\u{2019}'),
            "ldblquote" => Some('\u{201C}'),
            "rdblquote" => Some('\u{201D}'),
            "emspace" => Some('\u{2003}'),
            "enspace" => Some('\u{2002}'),
            "qmspace" => Some('\u{2005}'),
            "zwj" => Some('\u{200D}'),
            "zwnj" => Some('\u{200C}'),
            "zwbo" => Some('\u{200B}'),
            "chpgn" => Some('\u{E010}'),
            _ => None,
        };
        if let Some(c) = special {
            self.chars(&c.to_string());
            return;
        }
        let page_slot = |w: &str| -> Option<(bool, usize)> {
            Some(match w {
                "paperw" => (false, 0),
                "paperh" => (false, 1),
                "margl" => (false, 2),
                "margr" => (false, 3),
                "margt" => (false, 4),
                "margb" => (false, 5),
                "pgwsxn" => (true, 0),
                "pghsxn" => (true, 1),
                "marglsxn" => (true, 2),
                "margrsxn" => (true, 3),
                "margtsxn" => (true, 4),
                "margbsxn" => (true, 5),
                _ => return None,
            })
        };
        if let Some((sect, i)) = page_slot(w) {
            if !sect {
                self.page.doc[i] = p;
                self.page.any = true;
            } else if self.sects == 0 {
                self.page.sect[i] = p;
                self.page.any = true;
            }
            return;
        }
        match w {
            "ansicpg" => {
                if v > 0 {
                    self.cp = v as u32;
                }
            }
            "mac" => self.cp = 10000,
            "pc" => self.cp = 437,
            "pca" => self.cp = 850,
            "deff" => self.deff = p,
            "deflang" => self.deflang = p,
            "cols" if self.sects == 0 => {
                self.page.cols = p;
                self.page.any = true;
            }
            "colsx" if self.sects == 0 => self.page.colsx = p,
            "sectd" => self.sbk = 'p',
            "sbknone" => self.sbk = 'n',
            "sbkcol" => self.sbk = 'c',
            "sbkpage" | "sbkeven" | "sbkodd" => self.sbk = 'p',
            "pard" => {
                let base = self.para_styles.get(&0).map(|(pa, _)| pa.clone()).unwrap_or_default();
                self.top_mut().pa = base;
            }
            "plain" => {
                let style = self.top().pa.style;
                let ch = style.and_then(|s| self.para_styles.get(&s)).map(|(_, c)| c.clone()).unwrap_or_default();
                self.top_mut().ch = ch;
            }
            "s" => {
                if let Some((pa, ch)) = self.para_styles.get(&v).cloned() {
                    let top = self.top_mut();
                    let (intbl, ls, ilvl) = (top.pa.intbl, top.pa.ls, top.pa.ilvl);
                    top.pa = pa;
                    top.pa.intbl |= intbl;
                    if top.pa.ls.is_none() {
                        top.pa.ls = ls;
                        top.pa.ilvl = ilvl;
                    }
                    top.ch = ch;
                }
            }
            "cs" => {
                if let Some(words) = self.char_words.get(&v).cloned() {
                    let top = self.top_mut();
                    for (w, p) in &words {
                        rtf_char_word(&mut top.ch, w, *p);
                    }
                    top.ch.cstyle = Some(v);
                }
            }
            "par" if dest == Dest::Body => self.end_para(),
            "sect" if dest == Dest::Body => {
                self.end_para();
                self.sects += 1;
                self.brk_next = true;
            }
            "cell" if dest == Dest::Body => self.end_cell(),
            "nestcell" if dest == Dest::Body => {
                let pa = self.top().pa.clone();
                let runs = std::mem::take(&mut self.stream().runs);
                let para = self.build_para(&pa, runs);
                self.stream().cell_paras.push(para);
            }
            "nestrow" => {
                if !self.nested_warned {
                    self.nested_warned = true;
                    self.warn.add(W::NestedTable);
                }
            }
            "row" if dest == Dest::Body => self.end_row(),
            "trowd" => {
                let s = self.stream();
                s.rowdef = RowDef::default();
                s.pending_cell = CellDef::default();
            }
            "trleft" => self.stream().rowdef.left = v,
            "trhdr" => self.stream().rowdef.header = true,
            "cellx" => {
                let s = self.stream();
                let mut c = std::mem::take(&mut s.pending_cell);
                c.x = v;
                if s.rowdef.cells.len() < 1000 {
                    s.rowdef.cells.push(c);
                }
            }
            "clmgf" => self.stream().pending_cell.hfirst = true,
            "clmrg" => self.stream().pending_cell.hcont = true,
            "clvmgf" => self.stream().pending_cell.vfirst = true,
            "clvmrg" => self.stream().pending_cell.vcont = true,
            "clcbpat" => self.stream().pending_cell.shade = v,
            "ftnalt" => {
                if self.streams.len() > 1 {
                    self.stream().end_note = true;
                }
            }
            _ => {
                let top = self.top_mut();
                if !rtf_char_word(&mut top.ch, w, p) {
                    rtf_para_word(&mut top.pa, w, p);
                }
            }
        }
    }

    fn style_word(&mut self, w: &str, p: Option<i32>) {
        let Some(s) = self.style_cur.as_mut() else { return };
        match w {
            "s" => {
                s.id = p.unwrap_or(0);
                s.chars = false;
            }
            "cs" => {
                s.id = p.unwrap_or(0);
                s.chars = true;
            }
            "ds" | "ts" | "tsrowd" => s.table = true,
            "sbasedon" => s.based = p,
            "snext" => s.next = p,
            "additive" | "sautoupd" | "shidden" | "slink" | "slocked" | "spersonal" | "scompose" | "sreply"
            | "styrsid" | "ssemihidden" | "sqformat" | "spriority" | "sunhideused" => {}
            _ => {
                if s.words.len() < 512 {
                    s.words.push((w.to_string(), p));
                }
            }
        }
    }

    fn list_word(&mut self, w: &str, p: Option<i32>) {
        let v = p.unwrap_or(0);
        match w {
            "list" => {
                self.set_dest(Dest::List, GKind::List);
                self.list_levels.clear();
                self.list_id = 0;
            }
            "listid" => {
                if self.top().dest == Dest::ListOverride {
                    self.ov.0 = v;
                } else {
                    self.list_id = v;
                }
            }
            "listlevel" => {
                self.set_dest(Dest::ListLevel, GKind::ListLevel);
                self.level = Some(RLevel::default());
            }
            "leveltext" => self.top_mut().dest = Dest::LevelText,
            "levelnumbers" | "listname" | "lfolevel" | "listpicture" => self.top_mut().dest = Dest::Skip,
            "listoverride" => {
                self.set_dest(Dest::ListOverride, GKind::ListOverride);
                self.ov = (0, 0);
            }
            "ls" => {
                if self.top().dest == Dest::ListOverride {
                    self.ov.1 = v;
                }
            }
            _ => {
                if let Some(l) = self.level.as_mut() {
                    match w {
                        "levelnfc" => l.nfc = p,
                        "levelnfcn" => l.nfcn = p,
                        "levelstartat" => l.start = p,
                        "f" => l.font = p,
                        "li" | "lin" => l.li = p,
                        "fi" => l.fi = p,
                        _ => {}
                    }
                }
            }
        }
    }

    fn pict_word(&mut self, w: &str, v: i32) {
        let Some(pc) = self.picts.last_mut() else { return };
        match w {
            "pngblip" => pc.kind = Some("png"),
            "jpegblip" => pc.kind = Some("jpg"),
            "emfblip" => pc.kind = Some("emf"),
            "wmetafile" => pc.kind = Some("wmf"),
            "macpict" => pc.kind = Some("pict"),
            "dibitmap" | "wbitmap" | "pmmetafile" => pc.kind = Some("raw"),
            "picw" => pc.picw = v,
            "pich" => pc.pich = v,
            "picwgoal" => pc.goalw = v,
            "pichgoal" => pc.goalh = v,
            "picscalex" => pc.scalex = v,
            "picscaley" => pc.scaley = v,
            _ => {}
        }
    }

    fn field_result(&mut self) {
        let Some(f) = self.fields.last_mut() else { return };
        f.result = true;
        f.kind = field_kind(&f.instr);
        let special = f.kind.special();
        let in_body = f.in_body;
        if in_body {
            self.top_mut().dest = Dest::Body;
            if let Some(c) = special {
                let n = self.fields.len();
                let outer_hidden = self.fields[..n - 1].iter().any(|f| f.result && f.kind.special().is_some());
                if !outer_hidden {
                    self.push_run_text(&c.to_string());
                }
                if let Some(f) = self.fields.last_mut() {
                    f.emitted = true;
                }
            }
        }
    }

    fn commit_font(&mut self) {
        if let Some(n) = self.font_num.take() {
            let name = self.font_name.trim().to_string();
            if !name.is_empty() && self.fonts.len() < 10_000 {
                self.fonts.insert(n, (name, self.font_cs));
            }
        }
        self.font_name.clear();
    }

    /// The code page and symbol font for a byte in body text.
    fn decode(&self, b: u8) -> char {
        let top = self.top();
        if top.dest == Dest::Body {
            if let Some((name, cs)) = top.ch.font.or(self.deff).and_then(|f| self.fonts.get(&f)) {
                if *cs == 2 || is_symbol_font(name) {
                    return symbol_char(Some(name), char::from(b));
                }
                return codepage_char(charset_cp(*cs, self.cp), b);
            }
        }
        codepage_char(self.cp, b)
    }

    fn text(&mut self, t: &[u8]) {
        if self.overflow > 0 {
            return;
        }
        self.star = false;
        match self.top().dest {
            Dest::Skip | Dest::NoText | Dest::SpValue => return,
            Dest::Pict => return self.pict_hex(t),
            _ => {}
        }
        let mut s = String::with_capacity(t.len());
        for &b in t {
            if self.skip > 0 {
                self.skip -= 1;
                continue;
            }
            s.push(self.decode(b));
        }
        self.chars(&s);
    }

    fn hex(&mut self, b: u8) {
        if self.overflow > 0 {
            return;
        }
        self.star = false;
        if matches!(self.top().dest, Dest::Skip | Dest::Pict | Dest::NoText | Dest::SpValue) {
            return;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        let c = self.decode(b);
        self.chars(&c.to_string());
    }

    fn symbol(&mut self, c: u8) {
        if self.overflow > 0 {
            return;
        }
        let ch = match c {
            b'*' => {
                self.star = true;
                return;
            }
            b'~' => '\u{00A0}',
            b'_' => '\u{2011}',
            b'-' => '\u{00AD}',
            _ => return,
        };
        self.star = false;
        if self.top().dest == Dest::Skip {
            return;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        self.chars(&ch.to_string());
    }

    fn unicode(&mut self, n: i32) {
        self.skip = self.top().uc;
        let u = if n < 0 { n as i64 + 65536 } else { n as i64 };
        if !(0..=0x10FFFF).contains(&u) {
            return;
        }
        let u = u as u32;
        if (0xD800..0xDC00).contains(&u) {
            self.high = Some(u);
            return;
        }
        let c = if (0xDC00..0xE000).contains(&u) {
            self.high.take().and_then(|h| char::from_u32(0x10000 + ((h - 0xD800) << 10) + (u - 0xDC00)))
        } else {
            self.high = None;
            char::from_u32(u)
        };
        let Some(mut c) = c else { return };
        let top = self.top();
        if top.dest == Dest::Body {
            if let Some((name, _)) = top.ch.font.or(self.deff).and_then(|f| self.fonts.get(&f)) {
                if is_symbol_font(name) {
                    c = symbol_char(Some(name), c);
                }
            }
        }
        self.chars(&c.to_string());
    }

    fn bin(&mut self, d: &[u8]) {
        if self.overflow > 0 || self.top().dest != Dest::Pict {
            return;
        }
        let total = self.images.total;
        if let Some(p) = self.picts.last_mut() {
            if !p.over {
                p.data.extend_from_slice(d);
                if total + p.data.len() > MAX_IMAGES {
                    p.over = true;
                    p.data = Vec::new();
                }
            }
        }
    }

    fn pict_hex(&mut self, t: &[u8]) {
        let total = self.images.total;
        let Some(p) = self.picts.last_mut() else { return };
        if p.over {
            return;
        }
        for &b in t {
            let Some(v) = (b as char).to_digit(16) else { continue };
            match p.nibble.take() {
                Some(h) => p.data.push(h * 16 + v as u8),
                None => p.nibble = Some(v as u8),
            }
        }
        if total + p.data.len() > MAX_IMAGES {
            p.over = true;
            p.data = Vec::new();
        }
    }

    /// Text for the current destination.
    fn chars(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if self.top().dest == Dest::Body {
            if !self.hidden_by_fields() {
                self.push_run_text(s);
            }
            return;
        }
        for c in s.chars() {
            match self.top().dest {
                Dest::FontTbl => {
                    if c == ';' {
                        self.commit_font();
                    } else if self.font_num.is_some() {
                        self.font_name.push(c);
                    }
                }
                Dest::ColorTbl => {
                    if c == ';' && self.colors.len() < 10_000 {
                        let [r, g, b] = self.rgb.map(|v| v.clamp(0, 255) as u8);
                        self.colors.push(self.rgb_set.then_some([r, g, b]));
                        self.rgb = [0; 3];
                        self.rgb_set = false;
                    }
                }
                Dest::StyleEntry => {
                    if let Some(st) = self.style_cur.as_mut() {
                        if c == ';' {
                            st.name_done = true;
                        } else if !st.name_done && st.name.len() < 256 {
                            st.name.push(c);
                        }
                    }
                }
                Dest::Title => {
                    if self.title_buf.len() < 4096 {
                        self.title_buf.push(c);
                    }
                }
                Dest::FieldInst => {
                    if let Some(f) = self.fields.last_mut() {
                        if !f.result && f.instr.len() < 4096 {
                            f.instr.push(c);
                        }
                    }
                }
                Dest::LevelText => {
                    if let Some(l) = self.level.as_mut() {
                        if l.text.len() < 64 {
                            l.text.push(c);
                        }
                    }
                }
                Dest::SpName if self.sp_name.len() < 64 => self.sp_name.push(c),
                _ => {}
            }
        }
    }

    fn hidden_by_fields(&self) -> bool {
        self.fields.iter().any(|f| f.result && f.kind.special().is_some())
    }

    fn field_link(&self) -> Option<String> {
        self.fields.iter().rev().find_map(|f| match &f.kind {
            FieldKind::Link(u) if f.result => Some(u.clone()),
            _ => None,
        })
    }

    fn push_run_text(&mut self, s: &str) {
        let ch = self.top().ch.clone();
        let link = self.field_link();
        let st = self.stream();
        if let Some(last) = st.runs.last_mut() {
            if last.note.is_none() && last.image.is_none() && last.ch == ch && last.link == link {
                last.text.push_str(s);
                return;
            }
        }
        st.runs.push(RRun { text: s.to_string(), ch, link, note: None, image: None });
    }

    // ---- Paragraphs and tables ----

    fn end_para(&mut self) {
        let pa = self.top().pa.clone();
        let runs = std::mem::take(&mut self.stream().runs);
        let mut para = self.build_para(&pa, runs);
        if self.streams.len() == 1 && std::mem::take(&mut self.brk_next) {
            match self.sbk {
                'p' => para.fmt.page_break_before = Some(true),
                'c' => para.fmt.column_break_before = Some(true),
                _ => {}
            }
        }
        self.place_para(para, pa.intbl);
    }

    fn place_para(&mut self, para: ImpParagraph, intbl: bool) {
        if intbl {
            self.stream().cell_paras.push(para);
        } else {
            self.flush_table();
            self.stream().blocks.push(ImpBlock::Para(para));
        }
    }

    fn end_cell(&mut self) {
        let pa = self.top().pa.clone();
        let runs = std::mem::take(&mut self.stream().runs);
        let para = self.build_para(&pa, runs);
        let s = self.stream();
        s.cell_paras.push(para);
        let cell = std::mem::take(&mut s.cell_paras);
        if s.row_cells.len() < 1000 {
            s.row_cells.push(cell);
        }
    }

    fn end_row(&mut self) {
        let s = self.stream();
        let cells = std::mem::take(&mut s.row_cells);
        let def = s.rowdef.clone();
        if s.rows.len() < 100_000 {
            s.rows.push((cells, def));
        }
    }

    fn flush_table(&mut self) {
        let s = self.stream();
        if !s.row_cells.is_empty() {
            let cells = std::mem::take(&mut s.row_cells);
            let def = s.rowdef.clone();
            s.rows.push((cells, def));
        }
        if s.rows.is_empty() {
            let loose = std::mem::take(&mut s.cell_paras);
            s.blocks.extend(loose.into_iter().map(ImpBlock::Para));
            return;
        }
        let rows = std::mem::take(&mut s.rows);
        let loose = std::mem::take(&mut s.cell_paras);
        let table = self.build_table(rows);
        let s = self.stream();
        s.blocks.push(ImpBlock::Table(table));
        s.blocks.extend(loose.into_iter().map(ImpBlock::Para));
    }

    /// Finishes the note, header or footer being read and takes it off.
    fn end_stream(&mut self, pa: &RPara) -> Stream {
        if self.streams.last().is_some_and(|s| !s.runs.is_empty()) {
            let runs = std::mem::take(&mut self.stream().runs);
            let para = self.build_para(pa, runs);
            self.place_para(para, pa.intbl);
        }
        self.flush_table();
        self.streams.pop().unwrap_or_default()
    }

    fn color(&self, i: i32) -> Option<[u8; 3]> {
        if i < 0 {
            return None;
        }
        self.colors.get(i as usize).copied().flatten()
    }

    fn font_name(&self, f: Option<i32>) -> Option<String> {
        f.or(self.deff).and_then(|f| self.fonts.get(&f)).map(|f| f.0.clone())
    }

    fn char_imp(&self, c: &RChar) -> ImpChar {
        ImpChar {
            font: self.font_name(c.font),
            size: Some(c.size as f64 / 2.0),
            bold: Some(c.bold),
            italic: Some(c.italic),
            underline: Some(c.ul || c.uldb),
            double_underline: Some(c.uldb),
            strike: Some(c.strike),
            caps: Some(c.caps),
            small_caps: Some(c.scaps),
            position: Some(c.pos),
            color: self.color(c.color),
            // TextEdit ends a highlight with a white background (\cb1): no highlight.
            highlight: Some(self.color(c.hl).filter(|rgb| *rgb != [255, 255, 255])),
            spacing: Some(c.spacing as f64 / 20.0),
            raise: Some(c.raise as f64 / 2.0),
            hscale: Some(c.hscale as f64),
            lang: c.lang.or(self.deflang).and_then(lcid_tag).map(String::from),
            hidden: Some(c.hidden),
        }
    }

    fn para_imp(&self, pa: &RPara) -> ImpPara {
        let tw = |v: i32| v as f64 / 20.0;
        let mut tabs = pa.tabs.clone();
        tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        tabs.dedup_by(|a, b| (a.pos - b.pos).abs() < 0.01);
        let line = if pa.sl == 0 {
            ImpLine::Multiple(1.0)
        } else if pa.sl < 0 {
            ImpLine::Exact((pa.sl as f64).abs() / 20.0)
        } else if pa.slmult {
            ImpLine::Multiple(pa.sl as f64 / 240.0)
        } else {
            ImpLine::AtLeast(tw(pa.sl))
        };
        ImpPara {
            align: Some(pa.align),
            left: Some(tw(pa.li)),
            right: Some(tw(pa.ri)),
            first: Some(tw(pa.fi)),
            before: Some(if pa.sbauto { 14.0 } else { tw(pa.sb) }),
            after: Some(if pa.saauto { 14.0 } else { tw(pa.sa) }),
            line: Some(line),
            keep_next: Some(pa.keepn),
            keep_together: Some(pa.keep),
            page_break_before: Some(pa.pagebb),
            column_break_before: None,
            widow_control: Some(pa.widctl),
            tabs: Some(tabs),
            shading: self.color(pa.shading),
            outline_level: pa.outline,
        }
    }

    /// A paragraph: what its style gives is left to the style; the rest is direct formatting.
    fn build_para(&self, pa: &RPara, runs: Vec<RRun>) -> ImpParagraph {
        let style = pa.style.filter(|s| self.para_styles.contains_key(s));
        let (spa, sch) = style.and_then(|s| self.para_styles.get(&s)).cloned().unwrap_or_default();
        let mut para = ImpParagraph {
            style: style.map(|s| format!("s{s}")),
            fmt: diff_para(&self.para_imp(pa), &self.para_imp(&spa)),
            ..Default::default()
        };
        let own = pa.ls.filter(|l| *l > 0).map(|l| (l, pa.ilvl));
        let from_style = spa.ls.filter(|l| *l > 0).map(|l| (l, spa.ilvl));
        if own != from_style {
            match own {
                Some((l, lv)) => para.list = self.rtf_list(l, lv),
                None => para.no_list = true,
            }
        }
        let base = self.char_imp(&sch);
        for r in runs {
            let words = r.ch.cstyle.and_then(|c| self.char_words.get(&c));
            let fmt = match words {
                Some(words) => {
                    let mut b = sch.clone();
                    for (w, p) in words {
                        rtf_char_word(&mut b, w, *p);
                    }
                    diff_char(&self.char_imp(&r.ch), &self.char_imp(&b))
                }
                None => diff_char(&self.char_imp(&r.ch), &base),
            };
            let cstyle = words.and(r.ch.cstyle).filter(|c| !self.skipped_cs.contains(c)).map(|c| format!("cs{c}"));
            if r.note.is_some() || r.image.is_some() {
                para.runs.push(ImpRun { text: String::new(), style: cstyle, fmt, note: r.note, image: r.image, link: r.link });
            } else {
                push_text(&mut para.runs, &r.text, cstyle.as_deref(), &fmt, r.link.as_deref());
            }
        }
        para
    }

    fn build_table(&self, rows: Vec<RRow>) -> ImpTable {
        // The grid: every cell edge of every row, edges closer than a point taken as one.
        let mut edges: Vec<i64> = Vec::new();
        for (_, d) in &rows {
            if !d.cells.is_empty() {
                edges.push(d.left as i64);
                edges.extend(d.cells.iter().map(|c| c.x as i64));
            }
        }
        edges.sort_unstable();
        let mut grid: Vec<i64> = Vec::new();
        for e in edges {
            if grid.last().is_none_or(|l| e - l > 20) {
                grid.push(e);
            }
        }
        let col_of = |x: i64| grid.iter().enumerate().min_by_key(|(_, g)| (x - **g).abs()).map(|(i, _)| i).unwrap_or(0);
        let mut t = ImpTable { col_widths: grid.windows(2).map(|w| (w[1] - w[0]) as f64 / 20.0).collect(), ..Default::default() };
        let mut owner: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut header = true;
        for (cells, def) in rows {
            let ri = t.rows.len();
            let mut out: Vec<ImpCell> = Vec::new();
            let mut col = 0usize;
            let mut edge = def.left as i64;
            for (ci, paras) in cells.into_iter().enumerate() {
                let cd = def.cells.get(ci).cloned();
                let (start, span) = match &cd {
                    Some(c) if !grid.is_empty() => {
                        let a = col_of(edge);
                        let b = col_of(c.x as i64);
                        edge = c.x as i64;
                        (a, b.saturating_sub(a).max(1))
                    }
                    _ => (col, 1),
                };
                col = start + span;
                let cd = cd.unwrap_or_default();
                if cd.hcont {
                    if let Some(last) = out.last_mut() {
                        last.colspan = last.colspan.saturating_add(span as u32);
                        continue;
                    }
                }
                if cd.vcont {
                    if let Some(&(r0, c0)) = owner.get(&start) {
                        if let Some(c) = t.rows.get_mut(r0).and_then(|r| r.get_mut(c0)) {
                            c.rowspan = c.rowspan.saturating_add(1);
                            continue;
                        }
                    }
                }
                if cd.vfirst {
                    owner.insert(start, (ri, out.len()));
                } else {
                    owner.remove(&start);
                }
                let paras = if paras.is_empty() { vec![ImpParagraph::default()] } else { paras };
                out.push(ImpCell { paras, colspan: span as u32, rowspan: 1, shading: self.color(cd.shade) });
            }
            if header && def.header {
                t.header_rows += 1;
            } else {
                header = false;
            }
            t.rows.push(out);
        }
        t
    }

    fn push_image(&mut self, i: usize) {
        if self.hidden_by_fields() {
            return;
        }
        let ch = self.top().ch.clone();
        let link = self.field_link();
        self.stream().runs.push(RRun { text: String::new(), ch, link, note: None, image: Some(i) });
    }

    fn finish_pict(&mut self) {
        let Some(p) = self.picts.pop() else { return };
        if p.over {
            self.warn.add(W::ImageCap);
            return;
        }
        let shape = self.shapes.last().copied();
        let size = |goal: i32, shape_len: Option<i32>, px: i32, scale: i32| -> f64 {
            let scale = if scale > 0 { scale as f64 / 100.0 } else { 1.0 };
            if goal > 0 {
                goal as f64 / 20.0 * scale
            } else if let Some(s) = shape_len.filter(|s| *s > 0) {
                s as f64 / 20.0
            } else {
                px.max(0) as f64 * 0.75 * scale
            }
        };
        let w = size(p.goalw, shape.map(|s| s[2].saturating_sub(s[0])), p.picw, p.scalex);
        let h = size(p.goalh, shape.map(|s| s[3].saturating_sub(s[1])), p.pich, p.scaley);
        match p.kind {
            Some("emf" | "wmf" | "pict") => self.warn.add(W::Metafile),
            Some("raw") => self.warn.add(W::BadImage),
            kind => {
                let name = format!("imagen.{}", kind.unwrap_or(""));
                if let Some(i) = self.images.add(&mut self.warn, None, p.data, &name, w, h) {
                    self.push_image(i);
                }
            }
        }
    }

    // ---- Styles and lists ----

    fn style_words(&self, id: i32, chars: bool, depth: usize) -> Vec<(String, Option<i32>)> {
        let Some(s) = self.styles.iter().find(|s| s.id == id && s.chars == chars && !s.table) else {
            return Vec::new();
        };
        let mut out = match s.based {
            Some(b) if b != id && depth < 12 => self.style_words(b, chars, depth + 1),
            _ => Vec::new(),
        };
        out.extend(s.words.iter().cloned());
        out
    }

    fn compute_styles(&mut self) {
        for s in &self.styles {
            if s.chars && s.name.trim().eq_ignore_ascii_case("Default Paragraph Font") {
                self.skipped_cs.insert(s.id);
            }
        }
        let ids: Vec<(i32, bool)> = self.styles.iter().map(|s| (s.id, s.chars)).collect();
        for (id, chars) in ids {
            let words = self.style_words(id, chars, 0);
            if chars {
                self.char_words.insert(id, words);
            } else {
                let (mut pa, ch) = rtf_replay(&words, RPara::default(), RChar::default());
                pa.style = Some(id);
                self.para_styles.insert(id, (pa, ch));
            }
        }
    }

    /// What a character style sets, and only that.
    fn touched_chars(&self, words: &[(String, Option<i32>)]) -> ImpChar {
        let (_, a) = rtf_replay(words, RPara::default(), RChar::default());
        let (_, b) = rtf_replay(words, RPara::default(), RChar::odd());
        let full = self.char_imp(&a);
        let mut out = ImpChar::default();
        macro_rules! t {
            ($cond:expr, $($f:ident),*) => { if $cond { $( out.$f = full.$f.clone(); )* } };
        }
        t!(a.font == b.font, font);
        t!(a.size == b.size, size);
        t!(a.bold == b.bold, bold);
        t!(a.italic == b.italic, italic);
        t!(a.ul == b.ul && a.uldb == b.uldb, underline, double_underline);
        t!(a.strike == b.strike, strike);
        t!(a.caps == b.caps, caps);
        t!(a.scaps == b.scaps, small_caps);
        t!(a.pos == b.pos, position);
        t!(a.color == b.color, color);
        t!(a.hl == b.hl, highlight);
        t!(a.spacing == b.spacing, spacing);
        t!(a.raise == b.raise, raise);
        t!(a.hscale == b.hscale, hscale);
        t!(a.lang == b.lang, lang);
        t!(a.hidden == b.hidden, hidden);
        out
    }

    fn build_styles(&self) -> Vec<ImpStyle> {
        let mut out = Vec::new();
        let skipped = |id: i32, chars: bool| chars && self.skipped_cs.contains(&id);
        let exists =
            |id: i32, chars: bool| !skipped(id, chars) && self.styles.iter().any(|o| o.id == id && o.chars == chars && !o.table);
        for s in self.styles.iter().filter(|s| !s.table && !skipped(s.id, s.chars)) {
            let name = match s.name.trim() {
                "" => format!("Estilo {}", s.id),
                n => n.to_string(),
            };
            let based = s.based.filter(|b| *b != s.id && exists(*b, s.chars));
            let prefix = if s.chars { "cs" } else { "s" };
            let (para, chars, list) = if s.chars {
                let words = self.char_words.get(&s.id).cloned().unwrap_or_default();
                (ImpPara::default(), self.touched_chars(&words), None)
            } else {
                let Some((pa, ch)) = self.para_styles.get(&s.id) else { continue };
                let (bpa, bch) = based.and_then(|b| self.para_styles.get(&b)).cloned().unwrap_or_default();
                let mut para = diff_para(&self.para_imp(pa), &self.para_imp(&bpa));
                para.outline_level = para.outline_level.or(pa.outline).or_else(|| heading_level(&name));
                let chars = diff_char(&self.char_imp(ch), &self.char_imp(&bch));
                let own = pa.ls.filter(|l| *l > 0).map(|l| (l, pa.ilvl));
                let inherited = bpa.ls.filter(|l| *l > 0).map(|l| (l, bpa.ilvl));
                let list = if own != inherited { own.and_then(|(l, lv)| self.rtf_list(l, lv)) } else { None };
                (para, chars, list)
            };
            out.push(ImpStyle {
                id: format!("{prefix}{}", s.id),
                name,
                kind: if s.chars { ImpStyleKind::Character } else { ImpStyleKind::Paragraph },
                based_on: based.map(|b| format!("{prefix}{b}")),
                next: if s.chars {
                    None
                } else {
                    s.next.filter(|n| *n != s.id && exists(*n, false)).map(|n| format!("s{n}"))
                },
                para,
                chars,
                list,
                is_default: !s.chars && s.id == 0,
            });
        }
        out
    }

    fn rtf_list(&self, ls: i32, ilvl: i32) -> Option<ImpList> {
        let lid = self.overrides.get(&ls)?;
        let levels = self.lists.get(lid)?;
        let level = ilvl.clamp(0, 8) as usize;
        let lv = levels.get(level).or(levels.last())?;
        let len = lv.text.first().map(|c| *c as usize).unwrap_or(0);
        let units: Vec<(char, Option<u32>)> = lv
            .text
            .iter()
            .skip(1)
            .take(len)
            .map(|&c| if (c as u32) < 9 { (c, Some(c as u32)) } else { (c, None) })
            .collect();
        let (mut prefix, mut suffix, mut chain, has_num) = split_number_template(&units, level as u32);
        let literal: String = units.iter().filter(|u| u.1.is_none()).map(|u| u.0).collect();
        let font = lv.font.and_then(|f| self.fonts.get(&f)).map(|f| f.0.as_str());
        let kind = match lv.nfc.or(lv.nfcn).unwrap_or(0) {
            23 => ImpListKind::Bullet(bullet_text(&literal, font)),
            255 => ImpListKind::Bullet(literal),
            _ if !has_num => ImpListKind::Bullet(bullet_text(&literal, font)),
            1 => ImpListKind::Number(ImpNumFmt::UpperRoman),
            2 => ImpListKind::Number(ImpNumFmt::LowerRoman),
            3 => ImpListKind::Number(ImpNumFmt::UpperAlpha),
            4 => ImpListKind::Number(ImpNumFmt::LowerAlpha),
            _ => ImpListKind::Number(ImpNumFmt::Decimal),
        };
        if matches!(kind, ImpListKind::Bullet(_)) {
            prefix.clear();
            suffix.clear();
            chain = false;
        }
        Some(ImpList {
            id: ls.to_string(),
            level: level as u32,
            kind,
            start: lv.start.unwrap_or(1).max(0) as u32,
            chain,
            suffix,
            prefix,
            left: lv.li.map(|v| v as f64 / 20.0),
            hanging: lv.fi.map(|v| 0.0 - v as f64 / 20.0),
        })
    }

    fn finish(mut self) -> ImpDoc {
        // The last paragraph, when the text doesn't end with \par.
        let pa = self.final_pa.take().unwrap_or_else(|| self.top().pa.clone());
        self.streams.truncate(1);
        if self.streams.last().is_some_and(|s| !s.runs.is_empty()) {
            let runs = std::mem::take(&mut self.stream().runs);
            let para = self.build_para(&pa, runs);
            self.place_para(para, pa.intbl);
        }
        self.flush_table();
        let mut doc = ImpDoc { blocks: std::mem::take(&mut self.stream().blocks), ..Default::default() };
        doc.styles = self.build_styles();
        doc.default_chars = ImpChar {
            font: self.font_name(None),
            size: Some(12.0),
            lang: self.deflang.and_then(lcid_tag).map(String::from),
            ..Default::default()
        };
        doc.notes = std::mem::take(&mut self.notes);
        doc.images = std::mem::take(&mut self.images.list);
        if self.page.any {
            let get = |i: usize, def: i32| {
                let v = self.page.sect[i].or(self.page.doc[i]).filter(|v| *v != 0).unwrap_or(def);
                (v as f64).abs() / 20.0
            };
            doc.page = Some(ImpPage {
                w: get(0, 12240),
                h: get(1, 15840),
                margins: [get(4, 1440), get(3, 1800), get(5, 1440), get(2, 1800)],
                columns: self.page.cols.unwrap_or(1).clamp(1, 20) as u32,
                gutter: self.page.colsx.unwrap_or(720).max(0) as f64 / 20.0,
            });
        }
        let [h0, h1] = std::mem::take(&mut self.header);
        doc.header = h0.or(h1).unwrap_or_default();
        let [f0, f1] = std::mem::take(&mut self.footer);
        doc.footer = f0.or(f1).unwrap_or_default();
        doc.title = self.title.take();
        translate_styles(&mut doc.styles);
        doc.warnings = self.warn.messages();
        doc
    }
}

// =================================================================================================
// Tests
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const RICO_DOCX: &[u8] = include_bytes!("testdata/import/rico.docx");
    const RICO_ODT: &[u8] = include_bytes!("testdata/import/rico.odt");
    const RICO_FODT: &[u8] = include_bytes!("testdata/import/rico.fodt");
    const RICO_RTF: &[u8] = include_bytes!("testdata/import/rico.rtf");
    const RICO_TXT: &[u8] = include_bytes!("testdata/import/rico.txt");
    const COCOA_DOCX: &[u8] = include_bytes!("testdata/import/cocoa.docx");
    const UTF16_TXT: &[u8] = include_bytes!("testdata/import/utf16.txt");
    const LATIN1_TXT: &[u8] = include_bytes!("testdata/import/latin1.txt");

    const ACCENTS: &str = "Acentos: á é í ó ú ñ Á É Í Ó Ú Ñ ü ¿ ¡ «comillas» — fin.";

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Src {
        Docx,
        Odt,
        Fodt,
        Rtf,
    }

    fn text(p: &ImpParagraph) -> String {
        p.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// Body paragraphs, the ones in table cells too.
    fn paras(d: &ImpDoc) -> Vec<&ImpParagraph> {
        let mut out = Vec::new();
        for b in &d.blocks {
            match b {
                ImpBlock::Para(p) => out.push(p),
                ImpBlock::Table(t) => t.rows.iter().flatten().for_each(|c| out.extend(c.paras.iter())),
            }
        }
        out
    }

    fn para_with<'a>(d: &'a ImpDoc, start: &str) -> &'a ImpParagraph {
        paras(d).into_iter().find(|p| text(p).starts_with(start)).unwrap_or_else(|| panic!("no paragraph {start:?}"))
    }

    fn runs(d: &ImpDoc) -> Vec<&ImpRun> {
        paras(d).into_iter().flat_map(|p| p.runs.iter()).collect()
    }

    fn tables(d: &ImpDoc) -> Vec<&ImpTable> {
        d.blocks.iter().filter_map(|b| if let ImpBlock::Table(t) = b { Some(t) } else { None }).collect()
    }

    fn merge_para(base: &mut ImpPara, over: &ImpPara) {
        macro_rules! m {
            ($($f:ident),*) => { $( if over.$f.is_some() { base.$f = over.$f.clone(); } )* };
        }
        m!(align, left, right, first, before, after, line, keep_next, keep_together, page_break_before,
           column_break_before, widow_control, tabs, shading, outline_level);
    }

    /// A style's formatting with everything it is based on.
    fn resolved(d: &ImpDoc, id: &str) -> (ImpPara, ImpChar) {
        let mut chain = Vec::new();
        let mut cur = Some(id.to_string());
        while let Some(i) = cur {
            let Some(s) = d.styles.iter().find(|s| s.id == i) else { break };
            if chain.len() > 20 {
                break;
            }
            chain.push(s);
            cur = s.based_on.clone();
        }
        let (mut para, mut chars) = (d.default_para.clone(), d.default_chars.clone());
        for s in chain.iter().rev() {
            merge_para(&mut para, &s.para);
            merge_char(&mut chars, &s.chars);
        }
        (para, chars)
    }

    /// What every reader must bring in from the rich test document.
    fn check_rico(d: &ImpDoc, src: Src) {
        assert_eq!(d.title.as_deref(), Some("Documento rico de prueba"), "{src:?}");
        assert!(d.warnings.is_empty(), "{src:?}: {:?}", d.warnings);
        assert_eq!(d.styles.iter().filter(|s| s.is_default).count(), 1, "{src:?} default style");

        // Heading style and the paragraph that uses it.
        let h1: Vec<&ImpStyle> =
            d.styles.iter().filter(|s| s.name == "Título 1" && s.kind == ImpStyleKind::Paragraph).collect();
        assert_eq!(h1.len(), 1, "{src:?} Título 1");
        let (h1p, h1c) = resolved(d, &h1[0].id);
        assert_eq!((h1c.bold, h1c.size), (Some(true), Some(18.0)), "{src:?}");
        assert_eq!(h1p.outline_level, Some(0), "{src:?}");
        assert_eq!(para_with(d, "Capítulo primero: ¿qué contiene?").style.as_deref(), Some(h1[0].id.as_str()));

        // Character style.
        let strong = d
            .styles
            .iter()
            .find(|s| {
                s.name == "Énfasis fuerte"
                    && s.kind == ImpStyleKind::Character
                    && resolved(d, &s.id).1.color == Some([0xC0, 0, 0])
            })
            .unwrap_or_else(|| panic!("{src:?}: Énfasis fuerte"));
        assert_eq!(resolved(d, &strong.id).1.bold, Some(true));
        let rs = runs(d);
        assert!(rs.iter().any(|r| r.style.as_deref() == Some(strong.id.as_str()) && r.text == "énfasis fuerte"));

        // Direct formatting.
        let run = |t: &str| *rs.iter().find(|r| r.text == t).unwrap_or_else(|| panic!("{src:?}: run {t:?}"));
        assert_eq!(run("negrita").fmt.bold, Some(true));
        assert_eq!(run("cursiva").fmt.italic, Some(true));
        assert_eq!(run("subrayado").fmt.underline, Some(true));
        assert_ne!(run("subrayado").fmt.double_underline, Some(true));
        assert_eq!(run("doble subrayado").fmt.double_underline, Some(true));
        assert_eq!(run("tachado").fmt.strike, Some(true));
        assert_eq!(run("color azul").fmt.color, Some([0x2A, 0x60, 0x99]));
        match run("resaltado amarillo").fmt.highlight {
            Some(Some([r, g, b])) => assert!(r > 200 && g > 200 && b < 100, "{src:?} highlight {r} {g} {b}"),
            other => panic!("{src:?} highlight {other:?}"),
        }
        let spacing = run("espaciado").fmt.spacing.unwrap_or(0.0);
        assert!((spacing - 2.83).abs() < 0.1, "{src:?} spacing {spacing}");
        assert!(rs.iter().any(|r| r.text == "2" && r.fmt.position == Some(1)), "{src:?} superscript");
        assert!(rs.iter().any(|r| r.text == "2" && r.fmt.position == Some(-1)), "{src:?} subscript");

        // Notes, and the marks that point at them.
        assert_eq!(d.notes.len(), 2, "{src:?}");
        let foot = d.notes.iter().position(|n| !n.end).expect("footnote");
        let end = d.notes.iter().position(|n| n.end).expect("endnote");
        let note_text = |i: usize| d.notes[i].paras.iter().map(text).collect::<String>();
        assert_eq!(note_text(foot), "Primera frase de la nota al pie. Segunda frase de la nota al pie.");
        assert_eq!(note_text(end), "Texto de la nota al final.");
        assert!(rs.iter().any(|r| r.note == Some(foot) && r.text.is_empty()));
        assert!(rs.iter().any(|r| r.note == Some(end) && r.text.is_empty()));

        // Bulleted list on two levels, numbered list.
        let list = |t: &str| para_with(d, t).list.clone().unwrap_or_else(|| panic!("{src:?}: {t:?} in no list"));
        let (b1, b2, b3) = (list("Primer punto"), list("Subpunto anidado"), list("Segundo punto"));
        assert_eq!((b1.level, b2.level, b3.level), (0, 1, 0));
        assert_eq!(b1.kind, ImpListKind::Bullet("•".into()));
        assert_eq!(b2.kind, ImpListKind::Bullet("◦".into()));
        assert!(b1.id == b2.id && b1.id == b3.id);
        let nums: Vec<ImpList> = ["Uno", "Dos", "Tres"].iter().map(|t| list(t)).collect();
        for n in &nums {
            assert_eq!(n.kind, ImpListKind::Number(ImpNumFmt::Decimal), "{src:?}");
            assert_eq!((n.prefix.as_str(), n.suffix.as_str(), n.start, n.level), ("", ".", 1, 0));
            assert_eq!(n.id, nums[0].id);
        }
        assert_ne!(nums[0].id, b1.id);
        assert!((b1.left.unwrap_or(0.0) - 36.0).abs() < 0.5 && (b1.hanging.unwrap_or(0.0) - 18.0).abs() < 0.5);

        // Table: header row (RTF from LibreOffice drops it), merged cell, shading, widths.
        let ts = tables(d);
        assert_eq!(ts.len(), 1, "{src:?}");
        let t = ts[0];
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.header_rows, if src == Src::Rtf { 0 } else { 1 }, "{src:?}");
        assert_eq!(t.rows[1].len(), 2);
        assert_eq!((t.rows[1][0].colspan, t.rows[1][0].rowspan), (2, 1));
        assert_eq!(text(&t.rows[1][1].paras[0]), "3,50 €");
        assert_eq!(t.rows[0][0].shading, Some([0xDD; 3]));
        assert_eq!(t.col_widths.len(), 3, "{src:?}");
        assert!((t.col_widths.iter().sum::<f64>() - 481.9).abs() < 2.0, "{src:?} {:?}", t.col_widths);

        // Page break before the second heading (LibreOffice's DOCX ends the paragraph before with it).
        let h2 = para_with(d, "Sección segunda");
        assert!(
            h2.fmt.page_break_before == Some(true) || text(para_with(d, "«Una cita")).ends_with('\u{000C}'),
            "{src:?} page break"
        );

        // Right tab with dot leader at 15 cm.
        let tabs = para_with(d, "Capítulo 1\t7").fmt.tabs.clone().unwrap_or_default();
        assert!(tabs.iter().any(|t| t.kind == ImpTabKind::Right && t.leader == Some('.') && (t.pos - 425.2).abs() < 0.5));

        // Link.
        assert!(run("example.com").link.as_deref().unwrap_or("").starts_with("https://example.com"), "{src:?}");

        // Picture: PNG bytes, 2 cm square.
        assert_eq!(d.images.len(), 1, "{src:?}");
        let im = &d.images[0];
        assert_eq!(im.ext, "png");
        assert!(im.data.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!((im.w - 56.7).abs() < 1.0 && (im.h - 56.7).abs() < 1.0, "{src:?} {} {}", im.w, im.h);
        assert!(rs.iter().any(|r| r.image == Some(0) && r.text.is_empty()));

        // A4 with 2 cm margins (Word-style files count the footer in the bottom margin).
        let pg = d.page.clone().expect("page");
        assert!((pg.w - 595.3).abs() < 1.0 && (pg.h - 841.9).abs() < 1.0, "{src:?} {pg:?}");
        for m in [pg.margins[0], pg.margins[1], pg.margins[3]] {
            assert!((m - 56.7).abs() < 0.5, "{src:?} {pg:?}");
        }
        assert!(pg.margins[2] > 56.0 && pg.margins[2] < 80.0, "{src:?} {pg:?}");

        // Footer with the page number.
        assert!(d.footer.iter().any(|p| text(p) == "Página \u{E010}"), "{src:?} footer");

        // Spanish text, a centred paragraph and a quotation indented by its style.
        assert_eq!(text(para_with(d, "Acentos")), ACCENTS);
        assert_eq!(text(para_with(d, "Documento de prueba")), "Documento de prueba «rico»");
        let centred = para_with(d, "Párrafo centrado");
        assert_eq!(text(centred), "Párrafo centrado: ¡Hola, señor Muñoz! ¿Qué tal?");
        let (sp, _) = centred.style.as_deref().map(|s| resolved(d, s)).unwrap_or_default();
        assert_eq!(centred.fmt.align.or(sp.align), Some(ImpAlign::Center), "{src:?}");
        let q = para_with(d, "«Una cita");
        let (mut qp, qc) = resolved(d, q.style.as_deref().unwrap_or(""));
        merge_para(&mut qp, &q.fmt);
        assert!((qp.left.unwrap_or(0.0) - 28.35).abs() < 0.5 && (qp.right.unwrap_or(0.0) - 28.35).abs() < 0.5);
        assert_eq!(qc.italic, Some(true));
    }

    #[test]
    fn docx_rich() {
        let d = read_docx(RICO_DOCX).expect("docx");
        check_rico(&d, Src::Docx);
        // Word's numbered headings: LibreOffice exports its (empty) outline numbering on the styles.
        assert!(d.styles.iter().any(|s| s.id == "Heading1" && s.list.is_some()));
        assert_eq!(d.default_chars.size, Some(11.0));
        assert_eq!(d.default_chars.lang.as_deref(), Some("es-ES"));
    }

    #[test]
    fn odt_rich() {
        check_rico(&read_odt(RICO_ODT).expect("odt"), Src::Odt);
    }

    #[test]
    fn fodt_rich() {
        let d = read_fodt(std::str::from_utf8(RICO_FODT).expect("utf-8")).expect("fodt");
        check_rico(&d, Src::Fodt);
        // A translated name already taken by a document's own style keeps the original one.
        assert!(d.styles.iter().any(|s| s.id == "Strong_20_Emphasis" && s.name == "Strong Emphasis"));
        assert!(d.styles.iter().any(|s| s.id == "Standard" && s.name == "Predeterminado" && s.is_default));
    }

    #[test]
    fn rtf_rich() {
        let d = read_rtf(RICO_RTF).expect("rtf");
        check_rico(&d, Src::Rtf);
        assert_eq!(d.default_chars.size, Some(12.0));
        assert!(d.styles.iter().any(|s| s.id == "s0" && s.is_default && s.chars.size == Some(11.0)));
    }

    #[test]
    fn read_bytes_by_extension_and_content() {
        assert!(read_bytes(RICO_DOCX, "docx").is_ok());
        assert!(read_bytes(RICO_DOCX, "DOCM").is_ok());
        assert!(read_bytes(RICO_ODT, "ott").is_ok());
        assert!(read_bytes(RICO_FODT, "fodt").is_ok());
        assert!(read_bytes(RICO_TXT, "md").is_ok());
        // Misnamed files are read by what they are.
        assert_eq!(read_bytes(RICO_RTF, "docx").expect("rtf as docx").title, read_rtf(RICO_RTF).expect("rtf").title);
        assert!(read_bytes(RICO_ODT, "docx").is_ok());
        assert!(read_bytes(RICO_DOCX, "odt").is_ok());
        assert!(read_bytes(RICO_DOCX, "rtf").is_ok());
        assert!(read_bytes(b"hola", "doc").is_err());
        for e in EXTENSIONS {
            assert!(read_bytes(b"", e).is_err() || matches!(e, "txt" | "text" | "md"), "{e}");
        }
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/testdata/import/");
        let d = read_file(Path::new(&format!("{dir}rico.rtf"))).expect("read_file");
        assert_eq!(d.title.as_deref(), Some("Documento rico de prueba"));
        assert!(read_file(Path::new(&format!("{dir}no-existe.docx"))).is_err());
        assert!(read_file(Path::new(&format!("{dir}rico.pdf"))).is_err());
    }

    #[test]
    fn txt_files() {
        let lines = |d: &ImpDoc| d.blocks.iter().filter_map(|b| if let ImpBlock::Para(p) = b { Some(text(p)) } else { None }).collect::<Vec<_>>();
        let d = read_txt(RICO_TXT).expect("txt");
        let l = lines(&d);
        assert_eq!(l[0], "Documento de prueba «rico»");
        assert!(l.contains(&ACCENTS.to_string()));
        assert!(l.contains(&"Capítulo 1\t7".to_string()));
        assert!(d.styles.is_empty() && runs(&d).iter().all(|r| r.fmt == ImpChar::default() && r.style.is_none()));
        assert_eq!(lines(&read_txt(UTF16_TXT).expect("utf16")), ["Línea uno: canción", "Segunda línea — ñandú", "¿Qué? ¡Sí!"]);
        assert_eq!(
            lines(&read_txt(LATIN1_TXT).expect("latin1")),
            ["Año nuevo, café y piñata.", "Segunda línea: «comillas» – € 5"]
        );
        // UTF-16 without BOM, big-endian with BOM, form feed, empty text.
        let le: Vec<u8> = "Año\r\nDos".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(lines(&read_txt(&le).expect("utf16le")), ["Año", "Dos"]);
        let mut be = vec![0xFE, 0xFF];
        be.extend("Sí\u{000C}no".encode_utf16().flat_map(|u| u.to_be_bytes()));
        assert_eq!(lines(&read_txt(&be).expect("utf16be")), ["Sí\u{000C}no"]);
        assert_eq!(lines(&read_txt(b"").expect("empty")), [""]);
        assert_eq!(lines(&read_txt(b"a\rb\n\nc\n").expect("mixed")), ["a", "b", "", "c"]);
    }

    #[test]
    fn cocoa_docx() {
        let d = read_docx(COCOA_DOCX).expect("cocoa docx");
        assert_eq!(d.title.as_deref(), Some("Prueba de Cocoa"));
        assert!(d.styles.is_empty());
        let pg = d.page.clone().expect("page");
        assert!((pg.w - 595.0).abs() < 1.0 && (pg.h - 842.0).abs() < 1.0);
        assert_eq!(pg.margins, [72.0; 4]);
        let first = para_with(&d, "Título de Cocoa");
        assert_eq!(first.fmt.align, Some(ImpAlign::Center));
        let f = &first.runs[0].fmt;
        assert_eq!((f.bold, f.size, f.font.as_deref()), (Some(true), Some(18.0), Some("Helvetica")));
        let rs = runs(&d);
        assert!(rs.iter().any(|r| r.text == "cursiva" && r.fmt.italic == Some(true)));
        assert!(rs.iter().any(|r| r.text == "subrayado" && r.fmt.underline == Some(true)));
        assert!(rs.iter().any(|r| r.text == "rojo" && r.fmt.color.is_some_and(|c| c[0] > 150 && c[1] < 50)));
        // Cocoa writes the old w:first-line attribute.
        let item = para_with(&d, "Primer elemento");
        assert_eq!((item.fmt.left, item.fmt.first), (Some(36.0), Some(-36.0)));
        assert_eq!(text(para_with(&d, "Acentos")), "Acentos: áéíóú ñÑ ¿Qué tal? ¡Bien! «comillas» — fin.");
    }

    fn zip_of(files: &[(&str, String)]) -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).expect("zip entry");
            z.write_all(body.as_bytes()).expect("zip write");
        }
        z.finish().expect("zip finish").into_inner()
    }

    const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

    /// Word constructs LibreOffice doesn't write: complex fields, numbering overrides, merged
    /// rows, text boxes, sections, theme fonts.
    #[test]
    fn docx_word_constructs() {
        let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
        let doc_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
            <Relationship Id="rN" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>
            <Relationship Id="rT" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
            <Relationship Id="rIdH" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/></Relationships>"#;
        let styles = format!(
            r#"<w:styles {W_NS}>
            <w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>
            <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
            <w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style>
            <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>
            <w:style w:type="character" w:styleId="Hyper"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:u w:val="single"/></w:rPr></w:style>
            <w:style w:type="table" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style></w:styles>"#
        );
        let numbering = format!(
            r#"<w:numbering {W_NS}>
            <w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
            <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2)"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>
            <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
            <w:num w:numId="2"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num></w:numbering>"#
        );
        let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme name="f"><a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;
        let header = format!(r#"<w:hdr {W_NS}><w:p><w:r><w:t>Encabezado de prueba</w:t></w:r></w:p></w:hdr>"#);
        let body = format!(
            r#"<w:document {W_NS}><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Numerado</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="0"/></w:numPr></w:pPr><w:r><w:t>Sin número</w:t></w:r></w:p>
            <w:p><w:r><w:t xml:space="preserve">Página </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>3</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> de </w:t></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>9</w:t></w:r></w:fldSimple></w:p>
            <w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> HYPERLINK "https://ejemplo.es/" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:rStyle w:val="Hyper"/></w:rPr><w:t>enlace</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:hyperlink w:anchor="marca"><w:r><w:t>interno</w:t></w:r></w:hyperlink></w:p>
            <w:p><w:r><w:sym w:font="Symbol" w:char="F061"/><w:t>b</w:t><w:br w:type="column"/><w:cr/><w:noBreakHyphen/><w:softHyphen/><w:tab/></w:r><w:del><w:r><w:delText>borrado</w:delText></w:r></w:del><w:ins><w:r><w:t>insertado</w:t></w:r></w:ins></w:p>
            <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Nivel dos</w:t></w:r></w:p>
            <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>Empieza en cinco</w:t></w:r></w:p>
            <w:p><w:r><w:rPr><w:highlight w:val="yellow"/><w:u w:val="double"/><w:caps/><w:lang w:val="es-CO"/><w:rFonts w:asciiTheme="majorHAnsi"/></w:rPr><w:t>marcado</w:t></w:r></w:p>
            <w:p><w:r><w:t>Con caja</w:t></w:r><w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor><wp:extent cx="914400" cy="457200"/><a:graphic><a:graphicData><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>Texto en caja</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict/></mc:Fallback></mc:AlternateContent></w:r></w:p>
            <w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>
            <w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>Alta</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr>
            <w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p><w:r><w:t>B2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdH"/><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:pPr><w:r><w:t>Fin de sección</w:t></w:r></w:p>
            <w:p><w:r><w:t>Nueva sección</w:t></w:r></w:p>
            <w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/><w:cols w:num="2" w:space="720"/></w:sectPr>
            </w:body></w:document>"#
        );
        let bytes = zip_of(&[
            ("_rels/.rels", rels.to_string()),
            ("word/_rels/document.xml.rels", doc_rels.to_string()),
            ("word/document.xml", body),
            ("word/styles.xml", styles),
            ("word/numbering.xml", numbering),
            ("word/theme/theme1.xml", theme.to_string()),
            ("word/header1.xml", header),
        ]);
        let d = read_docx(&bytes).expect("synthetic docx");

        let h1 = d.styles.iter().find(|s| s.id == "Heading1").expect("Heading1");
        assert_eq!(h1.name, "Título 1");
        let l = h1.list.clone().expect("heading numbering");
        assert_eq!((l.id.as_str(), l.kind.clone(), l.suffix.as_str()), ("1", ImpListKind::Number(ImpNumFmt::Decimal), "."));
        assert!(!d.styles.iter().any(|s| s.id == "DefaultParagraphFont" || s.id == "TableNormal"));
        let hyper = d.styles.iter().find(|s| s.id == "Hyper").expect("Hyper");
        assert_eq!((hyper.name.as_str(), hyper.based_on.clone()), ("Hipervínculo", None));
        assert!(d.styles.iter().any(|s| s.id == "Normal" && s.is_default));
        assert_eq!((d.default_chars.font.as_deref(), d.default_chars.size), (Some("Calibri"), Some(11.0)));

        let numbered = para_with(&d, "Numerado");
        assert!(numbered.list.is_none() && !numbered.no_list);
        assert!(para_with(&d, "Sin número").no_list);
        assert_eq!(text(para_with(&d, "Página")), "Página \u{E010} de \u{E011}");
        let rs = runs(&d);
        let enlace = rs.iter().find(|r| r.text == "enlace").expect("enlace");
        assert_eq!((enlace.link.as_deref(), enlace.style.as_deref()), (Some("https://ejemplo.es/"), Some("Hyper")));
        assert_eq!(rs.iter().find(|r| r.text == "interno").and_then(|r| r.link.as_deref()), Some("#marca"));
        assert_eq!(text(para_with(&d, "αb")), "αb\u{E000}\u{2028}\u{2011}\u{00AD}\tinsertado");
        let two = para_with(&d, "Nivel dos").list.clone().expect("level 2");
        assert_eq!((two.level, two.kind, two.chain), (1, ImpListKind::Number(ImpNumFmt::LowerAlpha), true));
        assert_eq!((two.prefix.as_str(), two.suffix.as_str(), two.left, two.hanging), ("", ")", Some(72.0), Some(18.0)));
        let five = para_with(&d, "Empieza en cinco").list.clone().expect("list 2");
        assert_eq!((five.id.as_str(), five.start), ("2", 5));
        let m = &rs.iter().find(|r| r.text == "marcado").expect("marcado").fmt;
        assert_eq!(m.highlight, Some(Some([255, 255, 0])));
        assert_eq!((m.double_underline, m.caps, m.lang.as_deref(), m.font.as_deref()), (Some(true), Some(true), Some("es-CO"), Some("Calibri Light")));

        // The text box's paragraph follows the one that holds it.
        let all: Vec<String> = paras(&d).iter().map(|p| text(p)).collect();
        let i = all.iter().position(|t| t == "Con caja").expect("Con caja");
        assert_eq!(all[i + 1], "Texto en caja");
        assert!(d.warnings.iter().any(|w| w == "1 cuadro de texto se importó como párrafos normales"), "{:?}", d.warnings);

        let t = tables(&d)[0];
        assert_eq!((t.header_rows, t.rows[0][0].rowspan, t.rows[1].len()), (1, 2, 1));
        assert_eq!(t.col_widths, [100.0, 100.0]);
        assert_eq!(text(&t.rows[1][0].paras[0]), "B2");

        assert_ne!(para_with(&d, "Fin de sección").fmt.page_break_before, Some(true));
        assert_eq!(para_with(&d, "Nueva sección").fmt.page_break_before, Some(true));
        let pg = d.page.clone().expect("page");
        assert_eq!((pg.w, pg.h, pg.margins, pg.columns, pg.gutter), (612.0, 792.0, [72.0; 4], 2, 36.0));
        assert_eq!(d.header.iter().map(text).collect::<Vec<_>>(), ["Encabezado de prueba"]);
    }

    /// RTF details the converters don't produce: code pages, symbol fonts, surrogates, \bin,
    /// fields, vertical merges, metafiles.
    #[test]
    fn rtf_constructs() {
        let u = |n: i32| format!("\\u{n}?");
        let png = base64_decode("iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAGElEQVR42mP4z8DA0PD//wkGhgUMDMRxAAZUE5WMeecUAAAAAElFTkSuQmCC");
        let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
        let rtf = r#"{\rtf1\ansi\ansicpg1251\deff0\deflang3082{\fonttbl{\f0\fswiss Arial;}{\f1\fnil\fcharset2 Symbol;}{\f2\fswiss\fcharset238 Arial CE;}}
{\colortbl;\red255\green0\blue0;\red255\green255\blue0;}
{\stylesheet{\s0\fs24 Normal;}{\s1\sbasedon0\snext0\keepn\b\fs32 heading 1;}{\*\cs10\additive Default Paragraph Font;}{\*\cs11\additive\sbasedon10\ul\cf1 Hyperlink;}}
{\info{\author Nadie}{\title Viejo}{\*\ud{\title TUIACUTEtulo nuevo}}}
\paperw12240\paperh15840\margl1440\margr1440\margt1440\margb1440
\pard\plain\s1 Encabezado\par
\pard\plain Cir: \'cf\'f0\'e8\'e2\'e5\'f2 {\f2 \'e8} sym: {\f1 \'b7\'61} uni: UALPHA sur: USURR1USURR2\emdash\~\-\_x\tab y\line z{\*\junk\bin3 }}}}\par
\pard {\field{\*\fldinst {PAGE}}{\fldrslt 4}} / {\field{\*\fldinst NUMPAGES}{\fldrslt 9}} {\field{\*\fldinst HYPERLINK "https://ejemplo.es/" \\o "x"}{\fldrslt {\cs11 enlace}}}\par
\pard {\pict\pngblip\picwgoal1440\pichgoal720 PNGHEX}{\pict\wmetafile8 0100}\par
\trowd\trhdr\cellx1000\cellx2000\pard\intbl A\cell B\cell\row
\trowd\clvmgf\cellx1000\cellx2000\pard\intbl C\cell D\cell\row
\trowd\clvmrg\cellx1000\cellx2000\pard\intbl\cell E\cell\row
\pard Fin{\super\chftn{\footnote\ftnalt\pard\plain {\super\chftn} Nota final.}}\par
}"#
        .replace("UALPHA", &u(945))
        .replace("UIACUTE", &u(237))
        .replace("USURR1", &u(-10179))
        .replace("USURR2", &u(-8704))
        .replace("PNGHEX", &hex);
        let d = read_rtf(rtf.as_bytes()).expect("synthetic rtf");
        assert_eq!(d.title.as_deref(), Some("Título nuevo"));
        let h = para_with(&d, "Encabezado");
        assert_eq!(h.style.as_deref(), Some("s1"));
        let s1 = d.styles.iter().find(|s| s.id == "s1").expect("s1");
        assert_eq!((s1.name.as_str(), s1.chars.bold, s1.chars.size, s1.para.outline_level), ("Título 1", Some(true), Some(16.0), Some(0)));
        assert_eq!(s1.para.keep_next, Some(true));
        assert!(!d.styles.iter().any(|s| s.id == "cs10"));
        assert!(d.styles.iter().any(|s| s.id == "cs11" && s.name == "Hipervínculo" && s.based_on.is_none() && s.chars.underline == Some(true)));
        assert_eq!(
            text(para_with(&d, "Cir")),
            "Cir: Привет č sym: •α uni: α sur: 😀—\u{00A0}\u{00AD}\u{2011}x\ty\u{2028}z"
        );
        let f = para_with(&d, "\u{E010}");
        assert_eq!(text(f), "\u{E010} / \u{E011} enlace");
        let enlace = f.runs.iter().find(|r| r.text == "enlace").expect("enlace");
        assert_eq!((enlace.link.as_deref(), enlace.style.as_deref()), (Some("https://ejemplo.es/"), Some("cs11")));
        assert_eq!(d.images.len(), 1);
        assert_eq!((d.images[0].w, d.images[0].h, d.images[0].ext.as_str()), (72.0, 36.0, "png"));
        assert!(d.warnings.iter().any(|w| w == "1 imagen WMF/EMF no se importó"), "{:?}", d.warnings);
        let t = tables(&d)[0];
        assert_eq!((t.header_rows, t.rows.len(), t.rows[1][0].rowspan, t.rows[2].len()), (1, 3, 2, 1));
        assert_eq!(text(&t.rows[2][0].paras[0]), "E");
        assert_eq!(t.col_widths, [50.0, 50.0]);
        let fin = para_with(&d, "Fin");
        assert!(fin.runs.iter().any(|r| r.note == Some(0) && r.fmt.position == Some(1)));
        assert_eq!((d.notes[0].end, text(&d.notes[0].paras[0])), (true, "Nota final.".to_string()));
        let pg = d.page.clone().expect("page");
        assert_eq!((pg.w, pg.h, pg.margins), (612.0, 792.0, [72.0; 4]));
        assert_eq!((d.default_chars.font.as_deref(), d.default_chars.lang.as_deref()), (Some("Arial"), Some("es")));
        // \par after the hyperlink isn't lost, and nothing leaks out of skipped groups.
        assert!(!paras(&d).iter().any(|p| text(p).contains("Nadie") || text(p).contains("Viejo")));
    }

    /// OpenDocument details: whitespace rules, list continuation and restarts, breaks after,
    /// tracked changes and comments.
    #[test]
    fn fodt_constructs() {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="{O_OFFICE}" xmlns:style="{O_STYLE}" xmlns:text="{O_TEXT}" xmlns:fo="{O_FO}" xmlns:table="{O_TABLE}">
 <office:styles>
  <style:default-style style:family="paragraph"><style:text-properties fo:font-size="12pt"/></style:default-style>
  <style:style style:name="Standard" style:family="paragraph"/>
  <style:style style:name="Lista_20_numerada" style:display-name="Lista numerada" style:family="paragraph" style:parent-style-name="Standard" style:list-style-name="LN"/>
  <style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Standard" style:default-outline-level="1" style:list-style-name=""/>
  <text:outline-style style:name="Outline"><text:outline-level-style text:level="1" style:num-format="1" style:num-suffix="."/></text:outline-style>
  <text:list-style style:name="LN">
   <text:list-level-style-number text:level="1" style:num-format="i" style:num-prefix="(" style:num-suffix=")" text:start-value="3"/>
   <text:list-level-style-number text:level="2" style:num-format="a" style:num-suffix="." text:display-levels="2"/>
  </text:list-style>
 </office:styles>
 <office:automatic-styles>
  <style:style style:name="P1" style:family="paragraph" style:parent-style-name="Standard" style:master-page-name="Standard"><style:paragraph-properties fo:break-after="page"/></style:style>
  <style:style style:name="T1" style:family="text"><style:text-properties fo:font-size="150%" fo:font-weight="600"/></style:style>
 </office:automatic-styles>
 <office:body><office:text>
  <text:p text:style-name="P1">
     Hola   <text:s text:c="2"/>mundo
     <text:span text:style-name="T1">  y   más </text:span>
  </text:p>
  <text:p>Después del salto</text:p>
  <text:list text:style-name="LN"><text:list-item><text:p>Uno</text:p><text:p>Segundo párrafo del uno</text:p><text:list><text:list-item><text:p>Uno.a</text:p></text:list-item></text:list></text:list-item></text:list>
  <text:p text:style-name="Lista_20_numerada">Fuera de lista</text:p>
  <text:list text:style-name="LN" text:continue-numbering="true"><text:list-item><text:p>Sigue</text:p></text:list-item></text:list>
  <text:list text:style-name="LN"><text:list-item text:start-value="7"><text:p>Siete</text:p></text:list-item></text:list>
  <text:tracked-changes><text:changed-region><text:deletion><text:p>borrado</text:p></text:deletion></text:changed-region></text:tracked-changes>
  <text:section><text:p>En sección <office:annotation><text:p>comentario</text:p></office:annotation>fin</text:p></text:section>
  <text:h text:style-name="Heading_20_1" text:outline-level="1">Capítulo numerado</text:h>
  <text:h text:style-name="Heading_20_1" text:outline-level="1" text:is-list-header="true">Capítulo sin número</text:h>
 </office:text></office:body>
</office:document>"#
        );
        let d = read_fodt(&xml).expect("synthetic fodt");
        let first = para_with(&d, "Hola");
        assert_eq!(text(first), "Hola   mundo y más");
        assert_ne!(first.fmt.page_break_before, Some(true));
        assert!(first.runs.iter().any(|r| r.text.contains("más") && r.fmt.bold == Some(true) && r.fmt.size == Some(18.0)));
        assert_eq!(para_with(&d, "Después").fmt.page_break_before, Some(true));
        let uno = para_with(&d, "Uno").list.clone().expect("Uno");
        assert_eq!((uno.kind.clone(), uno.prefix.as_str(), uno.suffix.as_str(), uno.start), (ImpListKind::Number(ImpNumFmt::LowerRoman), "(", ")", 3));
        let cont = para_with(&d, "Segundo párrafo");
        assert!(cont.list.is_none() && cont.no_list);
        let ua = para_with(&d, "Uno.a").list.clone().expect("Uno.a");
        assert_eq!((ua.level, ua.kind, ua.chain, ua.id.clone()), (1, ImpListKind::Number(ImpNumFmt::LowerAlpha), true, uno.id.clone()));
        let out = para_with(&d, "Fuera de lista");
        assert!(out.list.is_none() && out.no_list);
        assert!(d.styles.iter().any(|s| s.id == "Lista_20_numerada" && s.list.as_ref().is_some_and(|l| l.id == "LN")));
        assert_eq!(para_with(&d, "Sigue").list.clone().expect("Sigue").id, uno.id);
        let siete = para_with(&d, "Siete").list.clone().expect("Siete");
        assert_ne!(siete.id, uno.id);
        assert_eq!(siete.start, 7);
        assert!(!paras(&d).iter().any(|p| text(p).contains("borrado") || text(p).contains("comentario")));
        assert_eq!(text(para_with(&d, "En sección")), "En sección fin");
        // Headings are numbered by the outline style; an unnumbered one says so.
        let h1 = d.styles.iter().find(|s| s.id == "Heading_20_1").expect("Heading 1");
        let ol = h1.list.clone().expect("outline numbering");
        assert_eq!((h1.name.as_str(), ol.id.as_str(), ol.kind, ol.suffix.as_str()), ("Título 1", "Outline", ImpListKind::Number(ImpNumFmt::Decimal), "."));
        let numbered = para_with(&d, "Capítulo numerado");
        assert!(numbered.list.is_none() && !numbered.no_list && numbered.fmt.outline_level == Some(0));
        assert!(para_with(&d, "Capítulo sin número").no_list);
        assert_eq!(d.warnings, ["1 comentario no se importó"]);
    }

    #[test]
    fn damaged_files_give_errors_not_panics() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let garbage: Vec<u8> = (0..4096).map(|_| rnd() as u8).collect();
        assert!(read_docx(&garbage).is_err());
        assert!(read_odt(&garbage).is_err());
        assert!(read_fodt(&String::from_utf8_lossy(&garbage)).is_err());
        assert!(read_rtf(&garbage).is_err());
        assert!(read_docx(&[]).is_err() && read_odt(&[]).is_err() && read_rtf(&[]).is_err() && read_fodt("").is_err());
        assert!(read_txt(&garbage).is_ok());
        assert!(read_docx(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]).unwrap_err().contains("contraseña"));
        // A zip that is neither: a spreadsheet.
        let xlsx = zip_of(&[("xl/workbook.xml", "<workbook/>".into())]);
        assert!(read_docx(&xlsx).unwrap_err().contains("hoja de cálculo"));

        // Cut files: zips lose their directory, XML its end; RTF keeps what came before the cut.
        for src in [RICO_DOCX, RICO_ODT, COCOA_DOCX] {
            for cut in [0, 4, 30, 200, src.len() / 3, src.len() / 2, src.len() - 22, src.len() - 1] {
                assert!(read_docx(&src[..cut]).is_err());
                assert!(read_odt(&src[..cut]).is_err());
            }
        }
        for cut in [10, 1000, RICO_FODT.len() / 2] {
            assert!(read_fodt(&String::from_utf8_lossy(&RICO_FODT[..cut])).is_err());
        }
        for cut in [6, 100, 3000, RICO_RTF.len() / 2, RICO_RTF.len() - 3] {
            let _ = read_rtf(&RICO_RTF[..cut]);
        }
        let half = read_rtf(&RICO_RTF[..RICO_RTF.len() * 2 / 3]).expect("cut rtf");
        assert!(paras(&half).iter().any(|p| text(p).starts_with("Capítulo primero")));

        // Bytes changed at random places.
        for src in [RICO_DOCX, RICO_ODT, COCOA_DOCX, RICO_RTF, RICO_FODT] {
            for _ in 0..40 {
                let mut b = src.to_vec();
                for _ in 0..3 {
                    let i = rnd() as usize % b.len();
                    b[i] = rnd() as u8;
                }
                let _ = read_docx(&b);
                let _ = read_odt(&b);
                let _ = read_rtf(&b);
                let _ = read_fodt(&String::from_utf8_lossy(&b));
            }
        }

        // Very deep nesting.
        let deep_rtf = format!("{{\\rtf1 {}x{}}}", "{".repeat(100_000), "}".repeat(100_000));
        assert!(read_rtf(deep_rtf.as_bytes()).is_ok());
        let deep_fodt = format!(
            r#"<office:document xmlns:office="{O_OFFICE}" xmlns:text="{O_TEXT}"><office:body><office:text><text:p>{}x{}</text:p></office:text></office:body></office:document>"#,
            "<text:span>".repeat(3000),
            "</text:span>".repeat(3000)
        );
        let _ = read_fodt(&deep_fodt);
        let deep_docx_body = format!(
            r#"<w:document {W_NS}><w:body>{}<w:p><w:r><w:t>x</w:t></w:r></w:p>{}</w:body></w:document>"#,
            "<w:sdt><w:sdtContent>".repeat(3000),
            "</w:sdtContent></w:sdt>".repeat(3000)
        );
        let _ = read_docx(&zip_of(&[("word/document.xml", deep_docx_body)]));
    }
}

