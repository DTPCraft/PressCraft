//! The Font mode, BirdFont's way in PressCraft's look: a font is a document whose Lienzos are its
//! glyphs (each as wide as the glyph's advance and as tall as the font's ascender to descender,
//! its baseline, x-height and cap height as guides), drawn with the drawing tools. Its options
//! hold the font's names and metrics, the glyph set, kerning pairs, a preview of any text in it,
//! importing a font to edit and exporting it as TTF, OTF or WOFF (fontfile.rs).

use crate::app::App;
use crate::model::*;
use crate::theme::Tip;
use eframe::egui::{self, RichText, Vec2};
use serde::{Deserialize, Serialize};

/// One glyph: its Lienzo (by id), its PostScript name and its characters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlyphMeta {
    pub page: u64,
    pub name: String,
    pub unicodes: Vec<u32>,
}

/// A font being made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontProject {
    pub family: String,
    pub style: String,
    pub version: String,
    pub designer: String,
    pub copyright: String,
    pub license: String,
    pub description: String,
    /// Units per em, and the vertical metrics (font units; a unit is a point on the Lienzo).
    pub upm: f64,
    pub ascender: f64,
    pub descender: f64,
    pub x_height: f64,
    pub cap_height: f64,
    pub line_gap: f64,
    pub glyphs: Vec<GlyphMeta>,
    /// Kerning pairs: the two glyphs' names and the space between them (font units).
    pub kerning: Vec<(String, String, f64)>,
    /// The text of the preview.
    pub preview: String,
}

impl Default for FontProject {
    fn default() -> Self {
        FontProject {
            family: "Mi fuente".into(),
            style: "Regular".into(),
            version: "1.000".into(),
            designer: String::new(),
            copyright: String::new(),
            license: String::new(),
            description: String::new(),
            upm: 1000.0,
            ascender: 800.0,
            descender: -200.0,
            x_height: 500.0,
            cap_height: 700.0,
            line_gap: 0.0,
            glyphs: vec![],
            kerning: vec![],
            preview: "Hamburgo quijote VAT".into(),
        }
    }
}

impl FontProject {
    /// The guides of a glyph's Lienzo: the baseline, x-height and cap height (its top and bottom
    /// are the ascender and the descender), each once (two metrics at one height share a guide).
    fn guides(&self) -> Vec<Guide> {
        let base = self.ascender;
        let mut v: Vec<Guide> = vec![];
        for y in [base, base - self.x_height, base - self.cap_height] {
            let g = Guide::new(false, y);
            if !v.iter().any(|h| h.same_line(&g)) {
                v.push(g);
            }
        }
        v
    }
    fn height(&self) -> f64 {
        (self.ascender - self.descender).max(10.0)
    }
}

/// The glyph sets the options add.
pub const SETS: [(&str, &str); 4] = [
    ("Latín básico", " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,;:!?¡¿-()'\"&@#%/"),
    ("Español", "ÁÉÍÓÚÜÑáéíóúüñ«»"),
    ("Números y monedas", "0123456789+−×÷=<>€$£¥%‰"),
    ("Puntuación", ".,;:!?¡¿-–—()[]{}'\"‘’“”«»…·/\\|*•"),
];

/// A new font document: a Lienzo per character of `chars`.
pub fn new_font_document(title: &str, chars: &str) -> Document {
    let fp = FontProject { family: title.to_string(), ..Default::default() };
    let nd = crate::sample::NewDoc {
        title: title.to_string(),
        kind: DocKind::Vector,
        w: 600.0,
        h: fp.height(),
        pages: 1,
        facing: false,
        margins: 0.0,
        columns: 1,
        gutter: 0.0,
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Pt,
        color: ColorMode::Rgb,
        profile: None,
        transparent: false,
    };
    let mut doc = crate::sample::new_document(&nd);
    doc.pages.clear();
    doc.font = Some(Box::new(fp));
    let mut seen = std::collections::HashSet::new();
    for c in chars.chars() {
        if seen.insert(c) {
            add_glyph(&mut doc, c);
        }
    }
    if doc.pages.is_empty() {
        add_glyph(&mut doc, 'A');
    }
    doc
}

/// The advance a new glyph starts with.
fn start_width(c: char, fp: &FontProject) -> f64 {
    let em = fp.upm;
    match c {
        ' ' => em * 0.25,
        '.' | ',' | ':' | ';' | '!' | '¡' | '\'' | '|' | 'i' | 'j' | 'l' => em * 0.28,
        c if c.is_uppercase() => em * 0.66,
        c if c.is_ascii_digit() => em * 0.56,
        _ => em * 0.52,
    }
}

/// Adds a glyph for `c` at the end (its Lienzo empty, with the font's guides).
pub fn add_glyph(doc: &mut Document, c: char) -> Option<usize> {
    let fp = doc.font.as_deref()?.clone();
    if fp.glyphs.iter().any(|g| g.unicodes.contains(&(c as u32))) {
        return None;
    }
    let id = doc.new_id();
    let name = crate::fontfile::glyph_name_for(c);
    let mut pg = Page::new(id, &glyph_label(c), start_width(c, &fp), fp.height());
    pg.margins = [0.0; 4];
    pg.guides = fp.guides();
    pg.bg = Some(Rgba::WHITE);
    let lid = doc.new_id();
    pg.layers.push(Node::new(lid, "Capa 1", Kind::Group));
    doc.pages.push(pg);
    if let Some(f) = doc.font.as_deref_mut() {
        f.glyphs.push(GlyphMeta { page: id, name, unicodes: vec![c as u32] });
    }
    Some(doc.pages.len() - 1)
}

/// Puts a glyph Lienzo's guides right: the metric guides of `fp` there once each (and those of the
/// `old` metrics gone), the person's own guides kept, and no guide twice.
pub fn sync_glyph_guides(p: &mut Page, old: Option<&FontProject>, fp: &FontProject) {
    let metric = fp.guides();
    let stale = old.map(|o| o.guides()).unwrap_or_default();
    let mut out: Vec<Guide> = vec![];
    for m in &metric {
        // A metric guide keeps its lock.
        out.push(p.guides.iter().find(|g| g.same_line(m)).copied().unwrap_or(*m));
    }
    for g in &p.guides {
        let gone = stale.iter().any(|s| s.same_line(g));
        if !gone && !out.iter().any(|h| h.same_line(g)) {
            out.push(*g);
        }
    }
    p.guides = out;
}

/// Every glyph Lienzo of a font document with its guides once (see `sync_glyph_guides`); `old`:
/// the metrics they had. True when something changed.
pub fn sync_guides(doc: &mut Document, old: Option<&FontProject>) -> bool {
    let Some(fp) = doc.font.as_deref().cloned() else { return false };
    let mut changed = false;
    for p in doc.pages.iter_mut().filter(|p| fp.glyphs.iter().any(|g| g.page == p.id)) {
        let before = p.guides.clone();
        sync_glyph_guides(p, old, &fp);
        changed |= p.guides != before;
    }
    changed
}

/// How a glyph's Lienzo is named: its character (or its code when it doesn't show).
fn glyph_label(c: char) -> String {
    if c == ' ' {
        "espacio".into()
    } else if c.is_control() {
        format!("U+{:04X}", c as u32)
    } else {
        c.to_string()
    }
}

/// A glyph's outline in font units (y up, the baseline at 0): the filled shapes of its Lienzo,
/// joined.
fn glyph_outline(doc: &Document, page: usize, fp: &FontProject) -> kurbo::BezPath {
    let Some(pg) = doc.pages.get(page) else { return kurbo::BezPath::new() };
    let mut items: Vec<Vec<Vec<[f64; 2]>>> = vec![];
    let mut single: Option<kurbo::BezPath> = None;
    for l in pg.layers.iter().filter(|l| l.visible) {
        l.walk(&mut |n| {
            if !n.visible {
                return;
            }
            if let Kind::Shape(s) = &n.kind {
                if s.fill.is_none() && !s.stroke.visible() {
                    return;
                }
                let mut b = s.geom.to_bez();
                b.apply_affine(s.xf.a());
                single = if items.is_empty() { Some(b.clone()) } else { None };
                items.push(crate::booleans::flatten(&b));
            }
        });
    }
    let page_path = match items.len() {
        0 => kurbo::BezPath::new(),
        1 => single.unwrap_or_default(),
        _ => {
            let mut out = kurbo::BezPath::new();
            for p in crate::booleans::run(crate::booleans::BoolOp::Add, &items) {
                out.extend(p);
            }
            out
        }
    };
    // From the Lienzo (y down, the ascender at the top) to font units (y up from the baseline).
    kurbo::Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, fp.ascender]) * page_path
}

/// The font as written by fontfile.rs: its glyphs, names, metrics and kerning.
pub fn font_data(doc: &Document) -> Option<crate::fontfile::FontData> {
    let fp = doc.font.as_deref()?;
    let mut info = crate::fontfile::FontInfo::new(&fp.family, &fp.style);
    info.version = fp.version.clone();
    info.designer = fp.designer.clone();
    info.copyright = fp.copyright.clone();
    info.license = fp.license.clone();
    info.description = fp.description.clone();
    info.upm = fp.upm.round().clamp(16.0, 16384.0) as u16;
    info.ascender = fp.ascender.round() as i16;
    info.descender = fp.descender.round() as i16;
    info.line_gap = fp.line_gap.round() as i16;
    info.x_height = fp.x_height.round() as i16;
    info.cap_height = fp.cap_height.round() as i16;
    let mut glyphs = vec![];
    for g in &fp.glyphs {
        let Some(page) = doc.pages.iter().position(|p| p.id == g.page) else { continue };
        let outline = glyph_outline(doc, page, fp);
        glyphs.push(crate::fontfile::Glyph { name: g.name.clone(), unicodes: g.unicodes.clone(), advance: doc.pages[page].w.round().clamp(0.0, 65535.0) as u16, outline });
    }
    let kerning = fp.kerning.iter().map(|(a, b, v)| (a.clone(), b.clone(), v.round().clamp(-32768.0, 32767.0) as i16)).collect();
    Some(crate::fontfile::FontData { info, glyphs, kerning, ligatures: vec![] })
}

/// The formats a font is exported in: name, extension and what it's for.
pub const FONT_FORMATS: [(&str, &str, &str); 8] = [
    ("TrueType (TTF)", "ttf", "La fuente para cualquier sistema"),
    ("OpenType CFF (OTF)", "otf", "OpenType con curvas cúbicas (PostScript)"),
    ("WOFF", "woff", "Para páginas web, comprimida"),
    ("WOFF 2.0", "woff2", "Para páginas web, la más pequeña"),
    ("Embedded OpenType (EOT)", "eot", "Para Internet Explorer"),
    ("Fuente SVG", "svg", "Glifos como trazados SVG"),
    ("PostScript Type 1 (PFA)", "pfa", "Para programas antiguos de PostScript"),
    ("UFO comprimido (UFOZ)", "ufoz", "Para seguir editándola en otros editores de fuentes"),
];

/// What «Exportar» writes: the format and its options.
#[derive(Clone, Debug, PartialEq)]
pub struct FontExport {
    pub format: usize,
    pub glyph_names: bool,
    pub quality: u8,
    pub transform: bool,
    pub meta: crate::fontfile::WoffMeta,
    pub sites: String,
    pub kerning: bool,
}

impl Default for FontExport {
    fn default() -> Self {
        FontExport { format: 0, glyph_names: true, quality: 11, transform: true, meta: Default::default(), sites: String::new(), kerning: true }
    }
}

/// A font file opened to edit: a Lienzo per glyph with its outline as a shape.
pub fn import_font(bytes: &[u8], title: &str) -> Result<Document, String> {
    import_font_as(bytes, "", title)
}

/// A font file of any format the Font mode reads (TTF, OTF, TTC, WOFF, WOFF2, EOT, SVG fonts,
/// PostScript Type 1, UFO zipped), told by its content and then by its extension `ext`.
pub fn import_font_as(bytes: &[u8], ext: &str, title: &str) -> Result<Document, String> {
    let fd = crate::fontfile::read_any(bytes, ext, 0)?;
    font_document(fd, title)
}

/// A font as a document to edit: a Lienzo per glyph with its outline as a shape.
pub fn font_document(fd: crate::fontfile::FontData, title: &str) -> Result<Document, String> {
    let mut doc = new_font_document(title, "");
    doc.pages.clear();
    let fp = FontProject {
        family: fd.info.family.clone(),
        style: fd.info.style.clone(),
        version: fd.info.version.clone(),
        designer: fd.info.designer.clone(),
        copyright: fd.info.copyright.clone(),
        license: fd.info.license.clone(),
        description: fd.info.description.clone(),
        upm: fd.info.upm as f64,
        ascender: fd.info.ascender as f64,
        descender: fd.info.descender as f64,
        x_height: fd.info.x_height as f64,
        cap_height: fd.info.cap_height as f64,
        line_gap: fd.info.line_gap as f64,
        glyphs: vec![],
        kerning: fd.kerning.iter().map(|(a, b, v)| (a.clone(), b.clone(), *v as f64)).collect(),
        preview: FontProject::default().preview,
    };
    doc.font = Some(Box::new(fp.clone()));
    for g in fd.glyphs.iter().filter(|g| g.name != ".notdef").take(1500) {
        let id = doc.new_id();
        let label = g.unicodes.first().and_then(|u| char::from_u32(*u)).map(glyph_label).unwrap_or_else(|| g.name.clone());
        let mut pg = Page::new(id, &label, (g.advance as f64).max(1.0), fp.height());
        pg.margins = [0.0; 4];
        pg.guides = fp.guides();
        let lid = doc.new_id();
        let mut layer = Node::new(lid, "Capa 1", Kind::Group);
        if !g.outline.elements().is_empty() {
            let outline = kurbo::Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, fp.ascender]) * g.outline.clone();
            let sid = doc.new_id();
            layer.children.push(Node::new(sid, &label, Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&outline)), fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
        }
        pg.layers.push(layer);
        doc.pages.push(pg);
        if let Some(f) = doc.font.as_deref_mut() {
            f.glyphs.push(GlyphMeta { page: id, name: g.name.clone(), unicodes: g.unicodes.clone() });
        }
    }
    if doc.pages.is_empty() {
        return Err("La fuente no tiene glifos que se puedan editar.".into());
    }
    Ok(doc)
}

impl App {
    /// The font of the document in view, if it is one.
    fn font_project(&self) -> Option<FontProject> {
        self.tab().and_then(|t| t.doc.font.as_deref().cloned())
    }

    /// The Font mode's cards, above the tool's options.
    pub(crate) fn font_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section};
        let pal = self.pal;
        let Some(mut fp) = self.font_project() else {
            section(ui, &pal, "Fuente", None, |ui| {
                crate::theme::note(ui, "Un documento de fuente tiene un Lienzo por glifo: dibuja cada letra con la pluma, las formas y las operaciones, y expórtala como fuente.");
                if crate::dialogs_ui::primary(ui, &pal, "Nueva fuente") {
                    let doc = new_font_document("Mi fuente", SETS[0].1);
                    self.docs.push(crate::app::DocTab::new(doc, None));
                    self.active = self.docs.len() - 1;
                }
                if ui.button("Abrir una fuente para editarla…").tip("TTF, OTF o TTC: sus glifos pasan a Lienzos editables").clicked() {
                    self.font_import();
                }
            });
            return;
        };
        let before = fp.clone();
        let page = self.tab().map(|t| t.page).unwrap_or(0);
        let glyph_at = |fp: &FontProject, id: Option<u64>| id.and_then(|id| fp.glyphs.iter().position(|g| g.page == id));
        let page_id = self.tab().and_then(|t| t.pages().get(page).map(|p| p.id));
        let mut go_to: Option<usize> = None;
        let mut add: Vec<char> = vec![];
        let mut remove_glyph = false;
        let mut new_width: Option<f64> = None;
        section(ui, &pal, "Fuente", None, |ui| {
            egui::Grid::new("font-names").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                for (label, v) in [("Familia", &mut fp.family), ("Estilo", &mut fp.style), ("Versión", &mut fp.version), ("Diseño", &mut fp.designer), ("Derechos", &mut fp.copyright), ("Licencia", &mut fp.license)] {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(v).desired_width(ui.available_width()));
                    ui.end_row();
                }
            });
        });
        fold_section(ui, &pal, "font-metrics", "Métricas", false, |ui| {
            egui::Grid::new("font-metrics").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                for (label, v, tip) in [
                    ("Unidades por eme", &mut fp.upm, "El tamaño del cuadratín en unidades de la fuente"),
                    ("Ascendente", &mut fp.ascender, "Lo más alto de las letras (el borde de arriba de cada Lienzo)"),
                    ("Descendente", &mut fp.descender, "Lo más bajo (negativo: bajo la línea base)"),
                    ("Altura de la x", &mut fp.x_height, "La altura de las minúsculas sin trazos ascendentes"),
                    ("Altura de las mayúsculas", &mut fp.cap_height, "La altura de las letras mayúsculas"),
                    ("Interlineado extra", &mut fp.line_gap, "Espacio añadido entre líneas"),
                ] {
                    ui.label(label).tip(tip);
                    crate::theme::num_field!(ui, v, ui.add(crate::units::Num::new(v).speed(1.0).max_decimals(0)));
                    ui.end_row();
                }
            });
        });
        section(ui, &pal, "Glifos", None, |ui| {
            crate::theme::note(ui, "Cada glifo es un Lienzo: elígelo aquí o en la lista de Lienzos. Su ancho es el avance de la letra; las guías marcan la línea base, la altura de la x y la de las mayúsculas.");
            let cur = glyph_at(&fp, page_id);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                for (i, g) in fp.glyphs.iter().enumerate().take(400) {
                    let label = g.unicodes.first().and_then(|u| char::from_u32(*u)).map(|c| if c == ' ' { "␣".to_string() } else { c.to_string() }).unwrap_or_else(|| g.name.chars().take(3).collect());
                    let on = cur == Some(i);
                    let b = egui::Button::new(RichText::new(label).size(14.0)).min_size(Vec2::new(28.0, 28.0)).selected(on);
                    if ui.add(b).tip(format!("{} · U+{:04X}", g.name, g.unicodes.first().copied().unwrap_or(0))).clicked() {
                        go_to = Some(i);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                crate::theme::combo("font-add-set").selected_text("Añadir…").show_ui(ui, |ui| {
                    for (name, chars) in SETS {
                        if ui.selectable_label(false, name).clicked() {
                            add.extend(chars.chars());
                        }
                    }
                });
                let key = egui::Id::new("font-add-chars");
                let mut typed: String = ui.data(|d| d.get_temp(key)).unwrap_or_default();
                let r = ui.add(egui::TextEdit::singleline(&mut typed).desired_width(70.0).hint_text("letras")).tip("Escribe letras y pulsa Intro para añadir sus glifos");
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    add.extend(typed.chars());
                    typed.clear();
                }
                ui.data_mut(|d| d.insert_temp(key, typed));
                if ui.add_enabled(cur.is_some() && fp.glyphs.len() > 1, egui::Button::new("Quitar este glifo")).clicked() {
                    remove_glyph = true;
                }
            });
            if let (Some(i), Some(t)) = (cur, self.tab()) {
                let g = &fp.glyphs[i];
                let w = t.pages().get(page).map(|p| p.w).unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("«{}» {}", g.unicodes.first().and_then(|u| char::from_u32(*u)).unwrap_or(' '), g.name)).font(crate::theme::semibold(12.0)));
                });
                let mut adv = w;
                ui.horizontal(|ui| {
                    ui.label("Avance").tip("El ancho del glifo: lo que avanza la letra (el ancho de su Lienzo)");
                    if crate::theme::num_field!(ui, &mut adv, 0.0..=10000.0, ui.add(crate::units::Num::new(&mut adv).range(0.0..=10000.0).speed(1.0).max_decimals(0))).changed() {
                        new_width = Some(adv);
                    }
                });
            }
        });
        fold_section(ui, &pal, "font-kerning", "Interletrado", false, |ui| {
            crate::theme::note(ui, "Pares de letras que se acercan (negativo) o se separan: escribe las dos letras y el valor en unidades de la fuente.");
            let mut remove = None;
            for (i, (a, b, v)) in fp.kerning.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(a).desired_width(54.0));
                    ui.add(egui::TextEdit::singleline(b).desired_width(54.0));
                    crate::theme::num_field!(ui, v, -2000.0..=2000.0, ui.add(crate::units::Num::new(v).range(-2000.0..=2000.0).speed(1.0).max_decimals(0)));
                    if ui.small_button("−").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                fp.kerning.remove(i);
            }
            if ui.button("+ Par").tip("Un par nuevo (A y V, con −60)").clicked() {
                fp.kerning.push(("A".into(), "V".into(), -60.0));
            }
        });
        section(ui, &pal, "Vista previa", None, |ui| {
            ui.add(egui::TextEdit::singleline(&mut fp.preview).desired_width(f32::INFINITY));
            self.font_preview(ui, &fp);
        });
        section(ui, &pal, "Exportar", None, |ui| {
            // The format, then its own options (each format's, as font editors offer them).
            let key = egui::Id::new("font-export-options");
            let mut ex: FontExport = ui.data(|d| d.get_temp(key)).unwrap_or_default();
            let (label, _, tip) = FONT_FORMATS[ex.format.min(FONT_FORMATS.len() - 1)];
            ui.horizontal(|ui| {
                ui.label("Formato");
                crate::theme::combo("font-export-format").width((ui.available_width() - 4.0).max(120.0)).selected_text(label).show_ui(ui, |ui| {
                    for (i, (l, _, t)) in FONT_FORMATS.iter().enumerate() {
                        ui.selectable_value(&mut ex.format, i, *l).on_hover_text(*t);
                    }
                });
            }).response.on_hover_text(tip);
            match FONT_FORMATS[ex.format.min(FONT_FORMATS.len() - 1)].1 {
                "ttf" => {
                    crate::theme::checkbox(ui, &mut ex.glyph_names, "Nombres de glifos");
                }
                "woff" | "woff2" => {
                    if FONT_FORMATS[ex.format].1 == "woff2" {
                        let mut q = ex.quality as f32;
                        if crate::theme::pslider(ui, "Compresión", &mut q, 0.0..=11.0, "", 0, false).tip("11: el archivo más pequeño (tarda más)").changed() {
                            ex.quality = q.round() as u8;
                        }
                        crate::theme::checkbox(ui, &mut ex.transform, "Transformar los contornos").on_hover_text("La transformación de WOFF 2.0: alrededor de una décima parte más pequeño");
                    }
                    crate::theme::fold_section(ui, &pal, "font-woff-meta", "Metadatos", false, |ui| {
                        for (l, v) in [("Fabricante", &mut ex.meta.vendor), ("Web del fabricante", &mut ex.meta.vendor_url), ("Licencia", &mut ex.meta.license), ("Web de la licencia", &mut ex.meta.license_url), ("Descripción", &mut ex.meta.description)] {
                            ui.label(RichText::new(l).size(11.0).color(pal.muted));
                            ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY));
                        }
                    });
                }
                "eot" => {
                    ui.label(RichText::new("Sitios permitidos").size(11.0).color(pal.muted));
                    ui.add(egui::TextEdit::singleline(&mut ex.sites).desired_width(f32::INFINITY).hint_text("https://ejemplo.com, https://otro.es")).tip("Las direcciones donde Internet Explorer usa la fuente (vacío: cualquiera)");
                }
                "svg" => {
                    crate::theme::checkbox(ui, &mut ex.kerning, "Interletraje");
                }
                _ => {}
            }
            ui.horizontal_wrapped(|ui| {
                if crate::dialogs_ui::primary(ui, &pal, "Exportar…") {
                    self.font_export_with(&ex);
                }
                if ui.button("Abrir una fuente…").tip("TTF, OTF, TTC, WOFF, WOFF2, EOT, SVG, Type 1 o UFO: sus glifos pasan a Lienzos editables").clicked() {
                    self.font_import();
                }
            });
            ui.data_mut(|d| d.insert_temp(key, ex));
        });
        // Changes: the font's names and metrics; the glyphs added, removed, gone to or resized.
        if fp != before {
            let metrics_changed = (fp.ascender, fp.descender, fp.x_height, fp.cap_height) != (before.ascender, before.descender, before.x_height, before.cap_height);
            let fp2 = fp.clone();
            self.live_edit("Fuente", |t| {
                if metrics_changed {
                    // The metric guides move (each glyph keeps them once, and its own guides).
                    for p in t.doc.pages.iter_mut().filter(|p| fp2.glyphs.iter().any(|g| g.page == p.id)) {
                        p.h = fp2.height();
                        sync_glyph_guides(p, Some(&before), &fp2);
                    }
                    t.need_fit = true;
                }
                t.doc.font = Some(Box::new(fp2.clone()));
            });
        }
        if !add.is_empty() {
            self.edit("Añadir glifos", |t| {
                for c in add {
                    add_glyph(&mut t.doc, c);
                }
            });
        }
        if let Some(i) = go_to {
            let id = fp.glyphs[i].page;
            if let Some(t) = self.tab_mut() {
                if let Some(pi) = t.doc.pages.iter().position(|p| p.id == id) {
                    t.page = pi;
                    t.need_fit = true;
                }
            }
        }
        if let Some(w) = new_width {
            self.live_edit("Avance del glifo", |t| {
                if let Some(p) = t.doc.pages.get_mut(page) {
                    p.w = w.max(0.0);
                }
            });
        }
        if remove_glyph {
            let id = page_id;
            self.edit("Quitar el glifo", |t| {
                if let Some(id) = id {
                    if let Some(pi) = t.doc.pages.iter().position(|p| p.id == id) {
                        if t.doc.pages.len() > 1 {
                            t.doc.pages.remove(pi);
                            t.page = t.page.min(t.doc.pages.len() - 1);
                        }
                    }
                    if let Some(f) = t.doc.font.as_deref_mut() {
                        f.glyphs.retain(|g| g.page != id);
                    }
                }
            });
        }
    }

    /// The preview: the text set in the font as it is now.
    fn font_preview(&mut self, ui: &mut egui::Ui, fp: &FontProject) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 64.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 8.0, egui::Color32::WHITE);
        let Some(tab) = self.tab() else { return };
        let doc = &tab.doc;
        let key = (fp.preview.clone(), tab.rev, (w * 2.0) as u32);
        let tex_id = egui::Id::new("font-preview-tex");
        let cached: Option<((String, u64, u32), egui::TextureHandle)> = ui.data(|d| d.get_temp(tex_id));
        let tex = match cached {
            Some((k, t)) if k == key => t,
            _ => {
                // Each glyph's outline at the size that fits, side by side, kerned.
                let (pw, ph) = ((w * 2.0) as u32, 128u32);
                let Some(mut pm) = tiny_skia::Pixmap::new(pw.max(2), ph) else { return };
                let scale = ph as f64 * 0.62 / fp.upm.max(1.0);
                let base = ph as f64 * 0.74;
                let mut x = 8.0;
                let mut prev: Option<String> = None;
                for c in fp.preview.chars() {
                    let Some(g) = fp.glyphs.iter().find(|g| g.unicodes.contains(&(c as u32))) else {
                        x += fp.upm * 0.3 * scale;
                        continue;
                    };
                    if let Some(p) = &prev {
                        if let Some((_, _, v)) = fp.kerning.iter().find(|(a, b, _)| a == p && *b == g.name) {
                            x += v * scale;
                        }
                    }
                    let Some(pi) = doc.pages.iter().position(|p| p.id == g.page) else { continue };
                    let out = glyph_outline(doc, pi, fp);
                    let a = kurbo::Affine::new([scale, 0.0, 0.0, -scale, x, base]);
                    let path = a * out;
                    if let Some(sp) = crate::render::to_skia_path(&path) {
                        crate::paints::fill_path(&mut pm, &sp, &path, &Paint::Solid(Rgba::BLACK), kurbo::Shape::bounding_box(&path), kurbo::Affine::IDENTITY, None);
                    }
                    x += doc.pages[pi].w * scale;
                    prev = Some(g.name.clone());
                    if x > pw as f64 {
                        break;
                    }
                }
                let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                let t = ui.ctx().load_texture("font-preview", img, egui::TextureOptions::LINEAR);
                ui.data_mut(|d| d.insert_temp(tex_id, (key, t.clone())));
                t
            }
        };
        ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }

    /// Writes the font as `ext` (ttf, otf or woff) where the person chooses.
    #[allow(dead_code)]
    fn font_export(&mut self, ext: &str) {
        let ex = FontExport { format: FONT_FORMATS.iter().position(|f| f.1 == ext).unwrap_or(0), ..Default::default() };
        self.font_export_with(&ex);
    }

    /// Writes the font in the format and with the options chosen, where the person chooses.
    fn font_export_with(&mut self, ex: &FontExport) {
        let now = self.graph.now;
        let Some(fd) = self.tab().and_then(|t| font_data(&t.doc)) else { return };
        let (_, ext, _) = FONT_FORMATS[ex.format.min(FONT_FORMATS.len() - 1)];
        let meta = (ex.meta != crate::fontfile::WoffMeta::default()).then(|| ex.meta.clone());
        let ttf = || crate::fontfile::write_ttf_with(&fd, &crate::fontfile::TtfOptions { glyph_names: ex.glyph_names });
        let bytes = match ext {
            "otf" => crate::fontfile::write_otf(&fd),
            "woff" => ttf().and_then(|b| crate::fontfile::write_woff_with(&b, meta.as_ref())),
            "woff2" => ttf().and_then(|b| crate::fontfile::write_woff2(&b, &crate::fontfile::Woff2Options { quality: ex.quality.min(11), meta: meta.clone(), transform: ex.transform })),
            "eot" => {
                let sites: Vec<String> = ex.sites.split([',', ' ', ';']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                ttf().and_then(|b| crate::fontfile::write_eot(&b, &sites))
            }
            "svg" => Ok(crate::fontfile::write_svg_font(&fd, ex.kerning).into_bytes()),
            "pfa" => crate::fontfile::write_type1(&fd),
            "ufoz" => crate::fontfile::write_ufoz(&fd),
            _ => ttf(),
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => {
                self.notify(format!("No se pudo exportar la fuente: {e}"), now);
                return;
            }
        };
        let name = format!("{}-{}", fd.info.family.replace(' ', ""), fd.info.style.replace(' ', ""));
        let Some(path) = crate::fileio::pick_save(&name, ext) else { return };
        match std::fs::write(&path, bytes) {
            Ok(()) => self.notify(format!("Fuente guardada: {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), now),
            Err(e) => self.notify(format!("No se pudo guardar la fuente: {e}"), now),
        }
    }

    /// Opens a font file as a font document to edit.
    fn font_import(&mut self) {
        let now = self.graph.now;
        let Some(paths) = crate::fileio::pick_fonts() else { return };
        for path in paths {
            let title = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Fuente".into());
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| import_font_as(&b, &ext, &title)) {
                Ok(doc) => {
                    self.docs.push(crate::app::DocTab::new(doc, None));
                    self.active = self.docs.len() - 1;
                }
                Err(e) => self.notify(format!("No se pudo abrir la fuente: {e}"), now),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_made_and_written() {
        let mut doc = new_font_document("Prueba", "AB ");
        assert_eq!(doc.pages.len(), 3);
        // A triangle for A.
        let mut b = kurbo::BezPath::new();
        b.move_to((50.0, 800.0));
        b.line_to((300.0, 100.0));
        b.line_to((550.0, 800.0));
        b.close_path();
        let id = doc.new_id();
        doc.pages[0].layers[0].children.push(Node::new(id, "A", Kind::Shape(ShapeData { geom: Geom::Path(VPath::from_bez(&b)), fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::default(), frame: false })));
        let fd = font_data(&doc).unwrap();
        let ttf = crate::fontfile::write_ttf(&fd).unwrap();
        let back = import_font(&ttf, "Prueba").unwrap();
        assert!(back.pages.len() >= 3);
        assert!(crate::fontfile::write_otf(&fd).is_ok());
    }
}
