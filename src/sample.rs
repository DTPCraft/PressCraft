//! New documents (from the New Document presets) and the sample document PressCraft opens with,
//! which shows the three studios working on one file: a two-page layout with a master page,
//! threaded two-column text with a drop cap, picture frames holding pixel pictures, vector
//! shapes with gradients and effects.

use crate::model::*;
use kurbo::Affine;

pub const MM: f64 = 72.0 / 25.4;

pub struct NewDoc {
    pub title: String,
    pub kind: DocKind,
    pub w: f64,
    pub h: f64,
    pub pages: usize,
    pub facing: bool,
    pub margins: f64,
    pub columns: u32,
    pub gutter: f64,
    pub bleed: f64,
    pub dpi: f64,
    pub unit: Unit,
    pub color: ColorMode,
    /// A CMYK document's printing condition (a colour profile's name); the usual one when none.
    pub profile: Option<String>,
    pub transparent: bool,
}

pub fn base_styles() -> (Vec<ParaStyle>, Vec<CharStyle>) {
    let cf = |fam: &str, sty: &str, size: f64| CharFmt { family: fam.into(), style: sty.into(), size, ..Default::default() };
    let body = ParaStyle {
        name: "Cuerpo".into(),
        based_on: None,
        next: Some("Cuerpo".into()),
        char: cf("Georgia", "Regular", 10.5),
        para: ParaFmt { align: Align::Justify, first_indent: 12.0, leading: Leading::Fixed(15.0), space_after: 0.0, ..Default::default() },
    };
    let first = ParaStyle {
        name: "Primer párrafo".into(),
        based_on: Some("Cuerpo".into()),
        next: Some("Cuerpo".into()),
        char: cf("Georgia", "Regular", 10.5),
        para: ParaFmt { align: Align::Justify, leading: Leading::Fixed(15.0), drop_lines: 3, drop_chars: 1, ..Default::default() },
    };
    let h1 = ParaStyle {
        name: "Titular".into(),
        based_on: None,
        next: Some("Entradilla".into()),
        char: CharFmt { color: Rgba::hex(0x1D1D1F), ..cf("Avenir Next", "Bold", 34.0) },
        para: ParaFmt { leading: Leading::Auto(108.0), space_after: 6.0, ..Default::default() },
    };
    let lead = ParaStyle {
        name: "Entradilla".into(),
        based_on: None,
        next: Some("Primer párrafo".into()),
        char: CharFmt { color: Rgba::hex(0x5A22B8), ..cf("Avenir Next", "Medium", 14.0) },
        para: ParaFmt { leading: Leading::Auto(128.0), space_after: 10.0, ..Default::default() },
    };
    let caption = ParaStyle {
        name: "Pie de foto".into(),
        based_on: None,
        next: None,
        char: CharFmt { color: Rgba::hex(0x6E6E73), ..cf("Avenir Next", "Italic", 8.5) },
        para: ParaFmt { leading: Leading::Auto(125.0), ..Default::default() },
    };
    let bullet = ParaStyle {
        name: "Lista".into(),
        based_on: Some("Cuerpo".into()),
        next: Some("Lista".into()),
        char: cf("Georgia", "Regular", 10.5),
        para: ParaFmt { align: Align::Left, leading: Leading::Fixed(15.0), list: ListKind::Bullet, left_indent: 2.0, ..Default::default() },
    };
    let quote = ParaStyle {
        name: "Cita".into(),
        based_on: None,
        next: None,
        char: CharFmt { color: Rgba::hex(0x5A22B8), ..cf("Georgia", "Italic", 16.0) },
        para: ParaFmt { leading: Leading::Auto(125.0), ..Default::default() },
    };
    let basic = ParaStyle { name: "[Párrafo básico]".into(), based_on: None, next: None, char: cf(crate::text::DEFAULT_FAMILY, "Regular", 12.0), para: ParaFmt::default() };
    let chars = vec![
        CharStyle { name: "Énfasis".into(), style: Some("Italic".into()), ..Default::default() },
        CharStyle { name: "Destacado".into(), style: Some("Bold".into()), color: Some(Rgba::hex(0x5A22B8)), ..Default::default() },
        CharStyle { name: "Versalitas".into(), caps: Some(Caps::All), tracking: Some(60.0), size: Some(9.0), ..Default::default() },
    ];
    (vec![basic, body, first, h1, lead, caption, bullet, quote], chars)
}

fn para_of(doc: &Document, style: &str, text: &str) -> Para {
    let st = doc.para_style(style).cloned().unwrap_or_else(|| doc.para_styles[0].clone());
    Para::new(text, &st.name, st.char.clone(), st.para.clone())
}

pub fn new_document(nd: &NewDoc) -> Document {
    let (para_styles, char_styles) = base_styles();
    let mut doc = Document {
        title: nd.title.clone(),
        units: Default::default(),
        auto_frame: None,
        font: None,
        deck: None,
        kind: nd.kind,
        pages: vec![],
        masters: vec![],
        facing: nd.facing && nd.kind == DocKind::Layout,
        bleed: nd.bleed,
        dpi: nd.dpi,
        color_mode: nd.color,
        unit: nd.unit,
        stories: vec![],
        para_styles,
        char_styles,
        swatches: default_swatches(),
        next_id: 1,
        start_number: 1,
        look: GuideLook::default(),
        library: StrokeLibrary::default(),
        profile: nd.profile.clone().filter(|p| crate::icc::suits(p, nd.color)).or_else(|| crate::icc::default_for(nd.color)),
        color_defs: vec![],
        color_mgmt: ColorSettings::default(),
        styles: vec![],
        symbols: vec![],
        schemes: vec![],
        table_styles: vec![],
        baseline_grid: BaselineGrid::default(),
        note_opts: NoteOpts::default(),
        tocs: vec![],
        pdf_kind: PdfKind::default(),
        line_numbers: LineNumbering::default(),
        index_marks: vec![],
    };
    if nd.kind == DocKind::Layout {
        let mid = doc.new_id();
        let mut m = Page::new(mid, "A-Maestro", nd.w, nd.h);
        m.margins = [nd.margins; 4];
        m.columns = nd.columns;
        m.gutter = nd.gutter;
        let lid = doc.new_id();
        m.layers.push(Node::new(lid, "Capa 1", Kind::Group));
        doc.masters.push(m);
    }
    for i in 0..nd.pages.max(1) {
        let id = doc.new_id();
        let name = if nd.kind == DocKind::Layout { format!("{}", i + 1) } else { format!("Lienzo {}", i + 1) };
        let mut p = Page::new(id, &name, nd.w, nd.h);
        p.margins = [nd.margins; 4];
        p.columns = nd.columns;
        p.gutter = nd.gutter;
        p.bg = if nd.transparent { None } else { Some(Rgba::WHITE) };
        p.master = if nd.kind == DocKind::Layout { Some(0) } else { None };
        let lid = doc.new_id();
        let mut layer = Node::new(lid, "Capa 1", Kind::Group);
        if nd.kind == DocKind::Pixel && !nd.transparent {
            // A photo document starts with a white background pixel layer, as photo editors do.
            let s = nd.dpi / 72.0;
            let mut r = Raster::new((nd.w * s).round() as u32, (nd.h * s).round() as u32);
            r.make_mut().fill(tiny_skia::Color::WHITE);
            let pid = doc.new_id();
            let mut bgn = Node::new(pid, "Fondo", Kind::Pixel(PixelData { raster: r, xf: Xf::from(Affine::scale(1.0 / s)), source: None }));
            bgn.locked = false;
            layer.children.push(bgn);
            p.bg = None;
        }
        p.layers.push(layer);
        doc.pages.push(p);
    }
    doc
}

pub fn text_node(doc: &mut Document, name: &str, x: f64, y: f64, w: f64, h: f64, paras: Vec<Para>, cols: u32) -> (Node, u64) {
    let sid = doc.new_id();
    let id = doc.new_id();
    doc.stories.push(Story::new(sid, paras, vec![id]));
    let t = TextData { kind: TextKind::Frame, w, h, xf: Xf::translate(x, y), story: sid, columns: cols, gutter: 14.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
    (Node::new(id, name, Kind::Text(t)), sid)
}

pub fn shape_node(doc: &mut Document, name: &str, geom: Geom, x: f64, y: f64, fill: Paint, stroke: StrokeStyle) -> Node {
    let id = doc.new_id();
    Node::new(id, name, Kind::Shape(ShapeData { geom, fill, stroke, xf: Xf::translate(x, y), frame: false }))
}

/// A picture frame at (x, y, w, h) holding a pixel picture scaled to fill it.
pub fn picture_frame(doc: &mut Document, name: &str, x: f64, y: f64, w: f64, h: f64, pm: tiny_skia::Pixmap, ellipse: bool) -> Node {
    let (pw, ph) = (pm.width() as f64, pm.height() as f64);
    let s = (w / pw).max(h / ph);
    let ox = x + (w - pw * s) / 2.0;
    let oy = y + (h - ph * s) / 2.0;
    let pid = doc.new_id();
    let pic = Node::new(pid, "Foto", Kind::Pixel(PixelData { raster: Raster(std::sync::Arc::new(pm)), xf: Xf::from(Affine::translate((ox, oy)) * Affine::scale(s)), source: None }));
    let geom = if ellipse { Geom::Ellipse { w, h } } else { Geom::Rect { w, h, r: 0.0, rc: None, ck: None } };
    let mut f = shape_node(doc, name, geom, x, y, Paint::None, StrokeStyle::default());
    if let Kind::Shape(sd) = &mut f.kind {
        sd.frame = true;
    }
    f.children.push(pic);
    f
}

/// The document PressCraft opens with.
pub fn sample_document() -> Document {
    let (w, h) = (210.0 * MM, 297.0 * MM);
    let mut doc = new_document(&NewDoc {
        title: "Bienvenida a PressCraft".into(),
        kind: DocKind::Layout,
        w,
        h,
        pages: 2,
        facing: false,
        margins: 15.0 * MM,
        columns: 2,
        gutter: 5.0 * MM,
        bleed: 3.0 * MM,
        dpi: 300.0,
        unit: Unit::Mm,
        color: ColorMode::Cmyk,
        profile: None,
        transparent: false,
    });
    let m = 15.0 * MM;
    let inner_w = w - 2.0 * m;

    // Master page: a running head and an automatic page number.
    {
        let rule = shape_node(&mut doc, "Filete superior", Geom::Rect { w: inner_w, h: 1.2, r: 0.0, rc: None, ck: None }, m, m - 14.0, Paint::Solid(Rgba::hex(0x5A22B8)), StrokeStyle::default());
        let head = para_of(&doc, "Pie de foto", "PressCraft · Revista de muestra");
        let (head_node, _) = text_node(&mut doc, "Cabecera", m, m - 30.0, inner_w * 0.6, 14.0, vec![head], 1);
        let mut num_p = para_of(&doc, "Pie de foto", "#");
        num_p.fmt.align = Align::Right;
        let (num_node, _) = text_node(&mut doc, "Número de Lienzo", m + inner_w - 60.0, h - m + 10.0, 60.0, 14.0, vec![num_p], 1);
        let layer = &mut doc.masters[0].layers[0];
        layer.children.push(rule);
        layer.children.push(head_node);
        layer.children.push(num_node);
    }

    // Page 1.
    let photo = crate::raster::landscape(1600, 1000, true);
    let frame = picture_frame(&mut doc, "Marco de imagen", m, m, inner_w, 300.0, photo, false);
    let mut star = shape_node(
        &mut doc,
        "Estrella",
        Geom::Polygon { w: 96.0, h: 96.0, sides: 12, star: true, inner: 0.78, round: 0.0, twist: 0.0 },
        m + inner_w - 120.0,
        m + 24.0,
        Paint::Radial(Gradient { mids: vec![], stops: vec![(0.0, Rgba::hex(0xFFE27A)), (1.0, Rgba::hex(0xF39200))], start: [0.5, 0.45], end: [1.0, 0.5] }),
        StrokeStyle::solid(Rgba::WHITE, 2.0),
    );
    star.effects.drop_shadow.on = true;
    let badge_p = {
        let mut p = para_of(&doc, "Entradilla", "NUEVO");
        p.fmt.align = Align::Center;
        p.runs[0].fmt.color = Rgba::hex(0x3A1A00);
        p.runs[0].fmt.style = "Heavy".into();
        p.runs[0].fmt.size = 15.0;
        p
    };
    let (badge, _) = text_node(&mut doc, "Distintivo", m + inner_w - 120.0, m + 63.0, 96.0, 24.0, vec![badge_p], 1);
    let caption = para_of(&doc, "Pie de foto", "Atardecer generado con los pinceles y filtros del modo Pixel.");
    let (cap_node, _) = text_node(&mut doc, "Pie de foto", m, m + 306.0, inner_w, 14.0, vec![caption], 1);
    let title = para_of(&doc, "Titular", "Draw, Form y Pixel en un solo lugar");
    let lead = para_of(&doc, "Entradilla", "PressCraft une la ilustración, la maquetación y el retoque fotográfico en una app modular que sigue las pautas de Apple.");
    let (title_node, _) = text_node(&mut doc, "Titular", m, m + 326.0, inner_w, 128.0, vec![title, lead], 1);
    let body_texts = [
        ("Primer párrafo", "PressCraft reúne en una sola aplicación la ilustración vectorial, la maquetación de Lienzos y el retoque fotográfico. Cambia de estudio con un clic y sigue trabajando en el mismo documento: las curvas, los marcos de texto y las capas de píxeles conviven sin exportar ni importar nada."),
        ("Cuerpo", "En el modo Form compones revistas, libros y folletos con Lienzos maestros, márgenes, columnas, estilos de párrafo y de carácter, y texto que fluye de un marco a otro, incluso entre Lienzos. El texto rodea las imágenes que tienen activado el ajuste de texto."),
        ("Cuerpo", "En Pixel pintas con pinceles de dureza, flujo y opacidad ajustables, seleccionas con marcos, lazos y varita mágica, corriges niveles, curvas y tono con capas de ajuste no destructivas y aplicas filtros como desenfoque gaussiano, máscara de enfoque o ruido."),
        ("Lista", "Pluma, lápiz y la herramienta Forma: rectángulos, elipses, polígonos, estrellas, flechas y espirales."),
        ("Lista", "Operaciones booleanas: añadir, sustraer, intersecar y excluir."),
        ("Lista", "Degradados lineales y radiales, trazos discontinuos y efectos de capa."),
        ("Cuerpo", "En Draw dibujas con la pluma y el lápiz, editas nodos y manejadores, combinas formas y das a cada objeto rellenos, trazos y efectos como sombra paralela o resplandor exterior. El documento se guarda en PDF, que conserva la edición, y se exporta a PDF, PNG, JPEG o SVG."),
        ("Cuerpo", "La interfaz sigue la misma familia visual que FontCraft: paneles flotantes con esquinas redondeadas, la tipografía del sistema, iconos de línea y controles claros, en modo claro u oscuro. Las fuentes que activas en FontCraft aparecen aquí al instante."),
        ("Cuerpo", "Este documento de muestra es tuyo: cambia los textos, arrastra los marcos, prueba los estilos de párrafo del panel Estilos, abre una foto en el modo Pixel o crea un logotipo en Vector. Cada cambio se puede deshacer desde el panel Historial."),
    ];
    let paras: Vec<Para> = body_texts.iter().map(|(s, t)| para_of(&doc, s, t)).collect();
    let body_y = m + 462.0;
    let (mut body, sid) = text_node(&mut doc, "Texto principal", m, body_y, inner_w, h - m - body_y - 4.0, paras, 2);
    if let Kind::Text(t) = &mut body.kind {
        t.gutter = 5.0 * MM;
    }
    let mut circle = shape_node(
        &mut doc,
        "Círculo",
        Geom::Ellipse { w: 120.0, h: 120.0 },
        m + inner_w - 120.0,
        h - m - 170.0,
        Paint::Linear(Gradient { mids: vec![], stops: vec![(0.0, Rgba::hex(0xB595FF)), (1.0, Rgba::hex(0x5A22B8))], start: [0.0, 0.0], end: [1.0, 1.0] }),
        StrokeStyle::default(),
    );
    circle.wrap = WrapMode::Box;
    circle.wrap_offset = 10.0;
    circle.effects.outer_glow.on = false;
    let quote_p = para_of(&doc, "Cita", "«Un documento, tres estudios.»");
    let (mut quote, _) = text_node(&mut doc, "Cita", m + inner_w - 112.0, h - m - 132.0, 104.0, 60.0, vec![quote_p], 1);
    if let Kind::Text(t) = &mut quote.kind {
        if let Some(p) = doc.stories.iter_mut().find(|s| s.id == t.story).and_then(|s| s.paras.first_mut()) {
            p.runs[0].fmt.color = Rgba::WHITE;
            p.runs[0].fmt.size = 13.0;
            p.fmt.align = Align::Center;
        }
        t.valign = VAlign::Center;
    }
    {
        let layer = &mut doc.pages[0].layers[0];
        layer.children.push(frame);
        layer.children.push(cap_node);
        layer.children.push(title_node);
        layer.children.push(body);
        layer.children.push(circle);
        layer.children.push(quote);
        layer.children.push(star);
        layer.children.push(badge);
    }

    // Page 2: the story continues; a round picture and a vector logo.
    let photo2 = crate::raster::landscape(900, 900, false);
    let mut round = picture_frame(&mut doc, "Marco elíptico", m, m + 10.0, 220.0, 220.0, photo2, true);
    round.wrap = WrapMode::Box;
    round.wrap_offset = 12.0;
    if let Kind::Shape(s) = &mut round.kind {
        s.stroke = StrokeStyle::solid(Rgba::hex(0xB595FF), 4.0);
    }
    let cont_id = doc.new_id();
    let cont = Node::new(
        cont_id,
        "Texto principal (cont.)",
        Kind::Text(TextData { kind: TextKind::Frame, w: inner_w, h: 360.0, xf: Xf::translate(m, m + 10.0), story: sid, columns: 2, gutter: 5.0 * MM, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() }),
    );
    if let Some(s) = doc.story_mut(sid) {
        s.frames.push(cont_id);
    }
    let mut logo_bg = shape_node(
        &mut doc,
        "Logotipo",
        Geom::Rect { w: 180.0, h: 180.0, r: 40.0, rc: None, ck: None },
        m + (inner_w - 180.0) / 2.0,
        m + 430.0,
        Paint::Linear(Gradient { mids: vec![], stops: vec![(0.0, Rgba::hex(0xB595FF)), (1.0, Rgba::hex(0x5A22B8))], start: [1.0, 0.0], end: [0.0, 1.0] }),
        StrokeStyle::default(),
    );
    logo_bg.effects.drop_shadow = ShadowFx { on: true, color: Rgba::hex(0x2A0F5C), opacity: 0.35, blur: 14.0, dx: 0.0, dy: 8.0 };
    let pen_path = {
        let mut p = VPath::default();
        let cx = 90.0;
        p.subs.push(SubPath {
            nodes: vec![
                PNode::corner(cx, 150.0),
                PNode { p: [cx - 40.0, 70.0], cin: [cx - 44.0, 110.0], cout: [cx - 36.0, 44.0], smooth: true, sym: false, connector: false },
                PNode { p: [cx, 24.0], cin: [cx - 22.0, 30.0], cout: [cx + 22.0, 30.0], smooth: true, sym: false, connector: false },
                PNode { p: [cx + 40.0, 70.0], cin: [cx + 36.0, 44.0], cout: [cx + 44.0, 110.0], smooth: true, sym: false, connector: false },
            ],
            closed: true,
        });
        p
    };
    let nib = shape_node(&mut doc, "Plumín", Geom::Path(pen_path), m + (inner_w - 180.0) / 2.0, m + 430.0, Paint::Solid(Rgba::WHITE), StrokeStyle::default());
    let dot = shape_node(&mut doc, "Ojo del plumín", Geom::Ellipse { w: 22.0, h: 22.0 }, m + (inner_w - 180.0) / 2.0 + 79.0, m + 430.0 + 62.0, Paint::Solid(Rgba::hex(0x5A22B8)), StrokeStyle::default());
    let mut slit = shape_node(
        &mut doc,
        "Hendidura",
        Geom::Path(VPath { subs: vec![SubPath { nodes: vec![PNode::corner(0.0, 0.0), PNode::corner(0.0, 66.0)], closed: false }] }),
        m + (inner_w - 180.0) / 2.0 + 90.0,
        m + 430.0 + 82.0,
        Paint::None,
        StrokeStyle { cap: Cap::Round, ..StrokeStyle::solid(Rgba::hex(0x5A22B8), 6.0) },
    );
    slit.name = "Hendidura".into();
    let gid = doc.new_id();
    let mut logo = Node::new(gid, "Grupo del logotipo", Kind::Group);
    logo.children = vec![logo_bg, nib, dot, slit];
    let cap2 = para_of(&doc, "Pie de foto", "Logotipo dibujado con la pluma en el modo Draw: un rectángulo redondeado con degradado, una curva y una elipse.");
    let (cap2_node, _) = text_node(&mut doc, "Pie del logotipo", m, m + 626.0, inner_w, 28.0, vec![cap2], 1);
    {
        let layer = &mut doc.pages[1].layers[0];
        layer.children.push(cont);
        layer.children.push(round);
        layer.children.push(logo);
        layer.children.push(cap2_node);
    }
    doc
}
