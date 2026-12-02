//! What an SVG holds that the drawing library leaves aside, read from its XML so it comes in
//! editable: its texts (each line as artistic text, its spans in their own font, size, weight,
//! slant, colour, underline and spacing, where the SVG had them, with the transforms round them)
//! and its layers (Inkscape's, and Illustrator's top-level groups).

use crate::model::*;
use kurbo::Affine;

/// One span of a line of text, in its own format.
pub struct SvgRun {
    pub text: String,
    /// The families asked for, in order (`font-family`).
    pub families: Vec<String>,
    pub weight: u16,
    pub italic: bool,
    pub size: f64,
    pub color: Rgba,
    pub underline: bool,
    pub strike: bool,
    /// Thousandths of an em added after each letter (`letter-spacing`).
    pub tracking: f64,
    /// The family and style it gets (an installed one when the fonts were looked at).
    pub family: String,
    pub style: String,
}

/// A line of text of an SVG.
pub struct SvgText {
    pub runs: Vec<SvgRun>,
    pub opacity: f32,
    /// Where its baseline starts, after every transform round it.
    pub xf: Affine,
    /// Its anchor: 0 start, 0.5 middle, 1 end.
    pub anchor: f64,
    /// Its width, once measured with the fonts.
    pub width: Option<f64>,
    /// The layer it is in (the layer group's id), if any.
    pub layer: Option<String>,
}

/// A style property, from the `style` attribute or the attribute itself, looked up the tree
/// (for the properties that inherit).
fn prop(n: roxmltree::Node, name: &str) -> Option<String> {
    let mut cur = Some(n);
    while let Some(x) = cur {
        if let Some(v) = own(x, name) {
            if v != "inherit" {
                return Some(v);
            }
        }
        cur = x.parent_element();
    }
    None
}

/// A property set on the element itself (style first, then the attribute).
fn own(x: roxmltree::Node, name: &str) -> Option<String> {
    if let Some(style) = x.attribute("style") {
        for decl in style.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                if k.trim() == name {
                    return Some(v.trim().trim_end_matches("!important").trim().to_string());
                }
            }
        }
    }
    x.attribute(name).map(|v| v.trim().to_string())
}

/// The numbers of a list ("1 2", "1,2", "3px").
fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).filter_map(|t| length(t, 16.0)).collect()
}

/// A length in SVG pixels (px, pt, pc, mm, cm, in, em of `em`); percentages give None.
fn length(s: &str, em: f64) -> Option<f64> {
    let s = s.trim();
    let units: [(&str, f64); 8] = [("px", 1.0), ("pt", 4.0 / 3.0), ("pc", 16.0), ("mm", 96.0 / 25.4), ("cm", 96.0 / 2.54), ("in", 96.0), ("em", em), ("ex", em * 0.5)];
    for (u, k) in units {
        if let Some(v) = s.strip_suffix(u) {
            return v.trim().parse::<f64>().ok().map(|v| v * k);
        }
    }
    if s.ends_with('%') {
        return None;
    }
    s.parse::<f64>().ok()
}

/// A `transform` attribute (translate, scale, rotate, skewX, skewY, matrix), in order.
fn transform(s: &str) -> Affine {
    let mut a = Affine::IDENTITY;
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let Some(close) = rest[open..].find(')') else { break };
        let v = numbers(&rest[open + 1..open + close]);
        let m = match (name, v.as_slice()) {
            ("translate", [x]) => Affine::translate((*x, 0.0)),
            ("translate", [x, y, ..]) => Affine::translate((*x, *y)),
            ("scale", [k]) => Affine::scale(*k),
            ("scale", [x, y, ..]) => Affine::scale_non_uniform(*x, *y),
            ("rotate", [d]) => Affine::rotate(d.to_radians()),
            ("rotate", [d, cx, cy, ..]) => Affine::translate((*cx, *cy)) * Affine::rotate(d.to_radians()) * Affine::translate((-cx, -cy)),
            ("skewX", [d]) => Affine::new([1.0, 0.0, d.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", [d]) => Affine::new([1.0, d.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            ("matrix", [a0, b0, c0, d0, e0, f0, ..]) => Affine::new([*a0, *b0, *c0, *d0, *e0, *f0]),
            _ => Affine::IDENTITY,
        };
        a *= m;
        rest = &rest[open + close + 1..];
    }
    a
}

/// A colour (#rgb, #rrggbb, rgb(...), a name, or a gradient's first stop).
fn color(s: &str, doc: &roxmltree::Document) -> Option<Rgba> {
    let s = s.trim();
    if let Some(id) = s.strip_prefix("url(").and_then(|r| r.split(')').next()) {
        let id = id.trim().trim_matches(|c| c == '\'' || c == '"').trim_start_matches('#');
        return gradient_colour(doc, id, 0);
    }
    if let Some(h) = s.strip_prefix('#') {
        let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.to_string() };
        return Rgba::parse_hex(&h);
    }
    if let Some(inner) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")).and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(|t| t.trim()).collect();
        let ch = |t: &str| if let Some(p) = t.strip_suffix('%') { p.parse::<f32>().ok().map(|v| v / 100.0) } else { t.parse::<f32>().ok().map(|v| v / 255.0) };
        if parts.len() >= 3 {
            let a = parts.get(3).and_then(|t| t.parse::<f32>().ok()).unwrap_or(1.0);
            return Some(Rgba { r: ch(parts[0])?, g: ch(parts[1])?, b: ch(parts[2])?, a });
        }
    }
    let named = match s.to_ascii_lowercase().as_str() {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "lime" => 0x00FF00,
        "blue" => 0x0000FF,
        "navy" => 0x000080,
        "yellow" => 0xFFFF00,
        "orange" => 0xFFA500,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        "olive" => 0x808000,
        "teal" => 0x008080,
        "aqua" | "cyan" => 0x00FFFF,
        "fuchsia" | "magenta" => 0xFF00FF,
        "silver" => 0xC0C0C0,
        "gray" | "grey" => 0x808080,
        "darkgray" | "darkgrey" => 0xA9A9A9,
        "lightgray" | "lightgrey" => 0xD3D3D3,
        "none" | "transparent" => return Some(Rgba::CLEAR),
        _ => return None,
    };
    Some(Rgba::hex(named))
}

/// A gradient's first colour (following `href` to the gradient holding the stops).
fn gradient_colour(doc: &roxmltree::Document, id: &str, depth: u32) -> Option<Rgba> {
    let g = doc.descendants().find(|n| n.attribute("id") == Some(id))?;
    if let Some(stop) = g.children().find(|c| c.has_tag_name("stop")) {
        let c = own(stop, "stop-color").and_then(|c| color(&c, doc)).unwrap_or(Rgba::BLACK);
        let a = own(stop, "stop-opacity").and_then(|o| o.parse::<f32>().ok()).unwrap_or(1.0);
        return Some(c.with_a(c.a * a));
    }
    let href = g.attributes().find(|a| a.name() == "href").map(|a| a.value().trim_start_matches('#').to_string())?;
    if depth < 8 {
        gradient_colour(doc, &href, depth + 1)
    } else {
        None
    }
}

/// The transform the root's viewBox adds (its drawing fitted to its width and height).
fn root_transform(root: roxmltree::Node) -> Affine {
    let Some(vb) = root.attribute("viewBox").map(numbers).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0) else { return Affine::IDENTITY };
    let w = root.attribute("width").and_then(|s| length(s, 16.0)).unwrap_or(vb[2]);
    let h = root.attribute("height").and_then(|s| length(s, 16.0)).unwrap_or(vb[3]);
    let (sx, sy) = (w / vb[2], h / vb[3]);
    let par = root.attribute("preserveAspectRatio").unwrap_or("xMidYMid");
    if par.trim().starts_with("none") {
        return Affine::scale_non_uniform(sx, sy) * Affine::translate((-vb[0], -vb[1]));
    }
    let slice = par.contains("slice");
    let k = if slice { sx.max(sy) } else { sx.min(sy) };
    let ax = if par.contains("xMin") { 0.0 } else if par.contains("xMax") { 1.0 } else { 0.5 };
    let ay = if par.contains("YMin") { 0.0 } else if par.contains("YMax") { 1.0 } else { 0.5 };
    Affine::translate(((w - vb[2] * k) * ax, (h - vb[3] * k) * ay)) * Affine::scale(k) * Affine::translate((-vb[0], -vb[1]))
}

/// Whether a group is a layer: Inkscape's, or a top-level group Illustrator names as one.
fn is_layer(g: roxmltree::Node) -> bool {
    if !g.has_tag_name("g") {
        return false;
    }
    if g.attributes().any(|a| a.name() == "groupmode" && a.value() == "layer") {
        return true;
    }
    let top = g.parent_element().is_some_and(|p| p.has_tag_name("svg") && p.parent_element().is_none());
    let id = g.attribute("id").unwrap_or("");
    let layer_like = ["Layer_", "Capa_", "Calque_", "Ebene_", "Livello_", "Camada_", "layer"].iter().any(|p| id.starts_with(p));
    top && (layer_like || g.attribute("data-name").is_some())
}

/// The layer's name: Inkscape's label, Illustrator's data-name, or its id made readable.
fn layer_name(g: roxmltree::Node) -> String {
    if let Some(l) = g.attributes().find(|a| a.name() == "label").map(|a| a.value().to_string()).or_else(|| g.attribute("data-name").map(str::to_string)) {
        return l;
    }
    g.attribute("id").unwrap_or("Capa").replace('_', " ")
}

/// The layers of an SVG, in order: each one's id and name.
pub fn svg_layers(data: &[u8]) -> Vec<(String, String)> {
    let Ok(src) = std::str::from_utf8(data) else { return vec![] };
    let Ok(doc) = roxmltree::Document::parse_with_options(src, roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 4_000_000, ..Default::default() }) else { return vec![] };
    doc.root_element().descendants().filter(|g| is_layer(*g)).filter_map(|g| g.attribute("id").map(|id| (id.to_string(), layer_name(g)))).collect()
}

/// The format an element's text gets.
fn run_format(el: roxmltree::Node, doc: &roxmltree::Document) -> SvgRun {
    let families: Vec<String> = prop(el, "font-family").map(|f| f.split(',').map(|s| s.trim().trim_matches(|c| c == '\'' || c == '"').to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    // Its size, relative sizes taken from the parent's.
    let mut sizes = vec![];
    let mut cur = Some(el);
    while let Some(x) = cur {
        if let Some(v) = own(x, "font-size") {
            sizes.push(v);
        }
        cur = x.parent_element();
    }
    let mut size = 16.0;
    for s in sizes.iter().rev() {
        size = match s.as_str() {
            "xx-small" => 9.0,
            "x-small" => 10.0,
            "small" => 13.0,
            "medium" => 16.0,
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            "smaller" => size / 1.2,
            "larger" => size * 1.2,
            p if p.ends_with('%') => p.trim_end_matches('%').trim().parse::<f64>().map(|v| size * v / 100.0).unwrap_or(size),
            other => length(other, size).unwrap_or(size),
        };
    }
    let weight = match prop(el, "font-weight").as_deref() {
        Some("bold") | Some("bolder") => 700,
        Some("lighter") => 300,
        Some(w) => w.parse::<u16>().unwrap_or(400),
        None => 400,
    };
    let italic = prop(el, "font-style").is_some_and(|s| s == "italic" || s == "oblique");
    let current = prop(el, "color").and_then(|c| color(&c, doc)).unwrap_or(Rgba::BLACK);
    let paint = |name: &str| prop(el, name).and_then(|c| if c == "currentColor" { Some(current) } else { color(&c, doc) });
    let fill = paint("fill").unwrap_or(Rgba::BLACK);
    // Outlined text (no fill) keeps its outline's colour.
    let mut color_ = if fill.a <= 0.0 { paint("stroke").unwrap_or(fill) } else { fill };
    let fill_opacity = prop(el, "fill-opacity").and_then(|o| o.trim_end_matches('%').parse::<f32>().ok()).unwrap_or(1.0);
    color_ = color_.with_a((color_.a * fill_opacity).clamp(0.0, 1.0));
    let deco = prop(el, "text-decoration").unwrap_or_default();
    let tracking = prop(el, "letter-spacing").and_then(|l| length(&l, size)).map(|l| l / size.max(0.01) * 1000.0).unwrap_or(0.0);
    let style = match (weight >= 600, italic) {
        (true, true) => "Bold Italic",
        (true, false) => "Bold",
        (false, true) => "Italic",
        _ => "Regular",
    };
    let family = families.iter().find(|f| !GENERIC.contains(&f.as_str())).cloned().unwrap_or_else(|| crate::text::DEFAULT_FAMILY.to_string());
    SvgRun { text: String::new(), families, weight, italic, size: size.clamp(0.5, 2000.0), color: color_, underline: deco.contains("underline"), strike: deco.contains("line-through"), tracking, family, style: style.into() }
}

const GENERIC: [&str; 6] = ["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui"];

/// A line being read.
struct Line {
    x: f64,
    y: f64,
    anchor: f64,
    runs: Vec<SvgRun>,
}

/// The text under `el`, line by line: a span with its own x or y starts a line.
fn read_lines(el: roxmltree::Node, doc: &roxmltree::Document, lines: &mut Vec<Line>, at: &mut (f64, f64)) {
    for c in el.children() {
        if c.is_text() {
            let raw = c.text().unwrap_or("");
            let mut t: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            if raw.starts_with(char::is_whitespace) && !t.is_empty() {
                t.insert(0, ' ');
            }
            if raw.ends_with(char::is_whitespace) && !raw.trim().is_empty() {
                t.push(' ');
            }
            if t.is_empty() && !raw.is_empty() {
                t.push(' ');
            }
            if t.is_empty() {
                continue;
            }
            if lines.is_empty() {
                lines.push(Line { x: at.0, y: at.1, anchor: anchor_of(el), runs: vec![] });
            }
            let line = lines.last_mut().expect("a line was started");
            let fmt = run_format(el, doc);
            match line.runs.last_mut() {
                Some(r) if r.families == fmt.families && r.weight == fmt.weight && r.italic == fmt.italic && (r.size - fmt.size).abs() < 1e-6 && r.color == fmt.color && r.underline == fmt.underline && r.strike == fmt.strike && (r.tracking - fmt.tracking).abs() < 1e-6 => r.text.push_str(&t),
                _ => line.runs.push(SvgRun { text: t, ..fmt }),
            }
        } else if c.is_element() && (c.has_tag_name("tspan") || c.has_tag_name("a")) {
            let size = run_format(c, doc).size;
            let x = c.attribute("x").map(numbers).and_then(|v| v.first().copied());
            let y = c.attribute("y").map(numbers).and_then(|v| v.first().copied());
            let dy = c.attribute("dy").and_then(|d| d.split(|ch: char| ch == ',' || ch.is_whitespace()).find(|t| !t.is_empty()).and_then(|t| length(t, size)));
            let line_role = c.attributes().any(|a| a.name() == "role" && a.value() == "line");
            if x.is_some() || y.is_some() || line_role {
                at.0 = x.unwrap_or(at.0);
                at.1 = y.unwrap_or(at.1 + dy.unwrap_or(0.0));
                lines.push(Line { x: at.0, y: at.1, anchor: anchor_of(c), runs: vec![] });
            }
            read_lines(c, doc, lines, at);
        }
    }
}

fn anchor_of(el: roxmltree::Node) -> f64 {
    match prop(el, "text-anchor").as_deref() {
        Some("middle") => 0.5,
        Some("end") => 1.0,
        _ => 0.0,
    }
}

/// Every line of text of an SVG, with the transforms of what holds it.
pub fn svg_texts(data: &[u8]) -> Vec<SvgText> {
    let Ok(src) = std::str::from_utf8(data) else { return vec![] };
    let Ok(doc) = roxmltree::Document::parse_with_options(src, roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 4_000_000, ..Default::default() }) else { return vec![] };
    let root_xf = root_transform(doc.root_element());
    let mut out = vec![];
    for n in doc.descendants().filter(|n| n.has_tag_name("text")) {
        // Not inside definitions, clipping paths or masks; not hidden; not on a path.
        if n.ancestors().any(|a| a.has_tag_name("defs") || a.has_tag_name("clipPath") || a.has_tag_name("mask") || a.has_tag_name("symbol") || a.has_tag_name("pattern") || own(a, "display").as_deref() == Some("none")) {
            continue;
        }
        if prop(n, "visibility").as_deref() == Some("hidden") || n.descendants().any(|d| d.has_tag_name("textPath")) {
            continue;
        }
        // The transforms from the root down to the text, and the opacity of what holds it.
        let mut chain: Vec<Affine> = n.ancestors().filter_map(|a| a.attribute("transform").map(transform)).collect();
        chain.reverse();
        let xf = chain.into_iter().fold(root_xf, |acc, m| acc * m);
        let opacity: f32 = n.ancestors().filter_map(|a| own(a, "opacity").and_then(|o| o.parse::<f32>().ok())).product();
        let layer = n.ancestors().find(|a| is_layer(*a)).and_then(|g| g.attribute("id")).map(str::to_string);
        let mut at = (n.attribute("x").map(numbers).and_then(|v| v.first().copied()).unwrap_or(0.0), n.attribute("y").map(numbers).and_then(|v| v.first().copied()).unwrap_or(0.0));
        let mut lines = vec![Line { x: at.0, y: at.1, anchor: anchor_of(n), runs: vec![] }];
        read_lines(n, &doc, &mut lines, &mut at);
        for mut l in lines {
            // Spaces at the ends of a line don't show.
            if let Some(r) = l.runs.first_mut() {
                r.text = r.text.trim_start().to_string();
            }
            if let Some(r) = l.runs.last_mut() {
                r.text = r.text.trim_end().to_string();
            }
            l.runs.retain(|r| !r.text.is_empty());
            if l.runs.is_empty() {
                continue;
            }
            out.push(SvgText { runs: l.runs, opacity: opacity.clamp(0.0, 1.0), xf: xf * Affine::translate((l.x, l.y)), anchor: l.anchor, width: None, layer: layer.clone() });
        }
    }
    out
}

/// "MyriadPro-BoldIt" → ("Myriad Pro", weight, italic): a PostScript name's family and style.
fn postscript(name: &str) -> Option<(String, Option<u16>, bool)> {
    let (fam, style) = name.split_once('-')?;
    let mut family = String::new();
    let mut prev_lower = false;
    for ch in fam.chars() {
        if ch.is_uppercase() && prev_lower {
            family.push(' ');
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        family.push(ch);
    }
    let s = style.to_lowercase();
    let weight = [("black", 900), ("heavy", 900), ("extrabold", 800), ("semibold", 600), ("demi", 600), ("bold", 700), ("medium", 500), ("light", 300), ("thin", 100), ("regular", 400), ("roman", 400), ("book", 400)].iter().find(|(k, _)| s.contains(k)).map(|(_, w)| *w);
    let italic = s.contains("it") || s.contains("oblique");
    Some((family, weight, italic))
}

/// How heavy and slanted a style name is.
fn style_traits(style: &str) -> (u16, bool) {
    let s = style.to_lowercase();
    let w = [("black", 900), ("heavy", 900), ("extrabold", 800), ("ultrabold", 800), ("semibold", 600), ("demibold", 600), ("bold", 700), ("medium", 500), ("light", 300), ("thin", 100), ("hairline", 100)].iter().find(|(k, _)| s.contains(k)).map(|(_, w)| *w).unwrap_or(400);
    (w, s.contains("italic") || s.contains("oblique") || s.contains("cursiva"))
}

/// Gives each run an installed family and its nearest style, and measures every line.
pub fn resolve(texts: &mut [SvgText], fonts: &crate::text::FontDb) {
    for t in texts.iter_mut() {
        let mut width = 0.0;
        for r in t.runs.iter_mut() {
            let mut weight = r.weight;
            let mut italic = r.italic;
            let mut found = None;
            for f in &r.families {
                let candidates: Vec<String> = match f.as_str() {
                    "sans-serif" | "system-ui" => vec![crate::text::DEFAULT_FAMILY.into(), "Helvetica".into(), "Arial".into()],
                    "serif" => vec!["Times New Roman".into(), "Times".into(), "Georgia".into()],
                    "monospace" => vec!["Menlo".into(), "Courier New".into(), "Courier".into()],
                    "cursive" => vec!["Snell Roundhand".into(), "Apple Chancery".into()],
                    other => vec![other.to_string()],
                };
                if let Some(c) = candidates.into_iter().find(|c| fonts.families.contains_key(c)) {
                    found = Some(c);
                    break;
                }
                if let Some((fam, w, it)) = postscript(f).filter(|(fam, _, _)| fonts.families.contains_key(fam)) {
                    weight = w.unwrap_or(weight);
                    italic = italic || it;
                    found = Some(fam);
                    break;
                }
            }
            r.family = found.unwrap_or_else(|| crate::text::DEFAULT_FAMILY.to_string());
            let styles = fonts.styles(&r.family);
            if let Some(best) = styles.iter().min_by_key(|s| {
                let (w, i) = style_traits(s);
                (if i == italic { 0 } else { 1000 }) + (w as i32 - weight as i32).unsigned_abs() as i32
            }) {
                r.style = best.clone();
            }
            let n = r.text.chars().count() as f64;
            width += match fonts.face(&r.family, &r.style) {
                Some(f) => f.shape(&r.text).iter().map(|g| g.adv).sum::<f64>() * r.size,
                None => n * r.size * 0.55,
            } + n * r.tracking / 1000.0 * r.size;
        }
        t.width = Some(width);
    }
}

/// A line of text of an SVG as editable artistic text in `doc` (its story added), its baseline
/// where the SVG had it (anchored at its start, middle or end).
pub fn text_node(doc: &mut Document, t: &SvgText) -> Node {
    let fmt_of = |r: &SvgRun| CharFmt { family: r.family.clone(), style: r.style.clone(), size: r.size, color: r.color, tracking: r.tracking, underline: r.underline, strike: r.strike, ..CharFmt::default() };
    let text: String = t.runs.iter().map(|r| r.text.as_str()).collect();
    let first = t.runs.first().map(fmt_of).unwrap_or_default();
    let mut para = Para::new(&text, "[Párrafo básico]", first.clone(), ParaFmt::default());
    para.runs = t.runs.iter().map(|r| Run { len: r.text.chars().count(), fmt: fmt_of(r) }).collect();
    let size = t.runs.iter().map(|r| r.size).fold(0.0, f64::max).max(0.5);
    let width = t.width.unwrap_or_else(|| t.runs.iter().map(|r| r.text.chars().count() as f64 * r.size * 0.55).sum());
    let sid = doc.new_id();
    let id = doc.new_id();
    doc.stories.push(Story { id: sid, paras: vec![para], frames: vec![id] });
    let xf = t.xf * Affine::translate((-width * t.anchor, -size * 0.9));
    let td = TextData { kind: TextKind::Artistic, w: width.max(size), h: size * 1.2, xf: Xf::from(xf), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
    let short: String = text.chars().take(32).collect();
    let mut n = Node::new(id, &format!("Texto: {short}"), Kind::Text(td));
    n.opacity = t.opacity;
    n
}
