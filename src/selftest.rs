//! `--selftest`: runs PressCraft's engines without a window (compose, render, save and open,
//! export, booleans, filters, adjustments, brushes, selections, text editing, SVG import) and
//! reports what it checked. Used while building to catch mistakes early.

use crate::app::DocTab;
use crate::model::*;
use kurbo::{Affine, Point};

fn check(name: &str, ok: bool, report: &mut Vec<String>) {
    report.push(format!("{} {name}", if ok { "✓" } else { "✗" }));
    if !ok {
        eprintln!("FALLO: {name}");
    }
}

/// Pointer and key events for a scripted session at each frame (window 1440 × 900).
pub fn scripted_input(frame: u64, ev: &mut Vec<eframe::egui::Event>) {
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2};
    let p = |x: f32, y: f32| Pos2::new(x, y);
    let key = |k: Key| Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let key_up = |k: Key| Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE };
    let down = |pos: Pos2| Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE };
    let up = |pos: Pos2| Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE };
    // A drag from a to b over frames f0..f0+10.
    let drag = |ev: &mut Vec<Event>, f0: u64, a: Pos2, b: Pos2| {
        if frame == f0 {
            ev.push(Event::PointerMoved(a));
        } else if frame == f0 + 1 {
            ev.push(down(a));
        } else if frame > f0 + 1 && frame < f0 + 10 {
            let t = (frame - f0 - 1) as f32 / 8.0;
            ev.push(Event::PointerMoved(a + (b - a) * t));
        } else if frame == f0 + 10 {
            ev.push(Event::PointerMoved(b));
            ev.push(up(b));
        }
    };
    // PRESSCRAFT_TEST=flyout holds the Shape button down until its flyout opens; =modes opens the
    // modes bar's popover. Any other value runs the drawing session below.
    match std::env::var("PRESSCRAFT_TEST").as_deref() {
        Ok("flyout") => {
            // A right click on the Shapes button of the tools bar (frames don't measure the time a
            // long press needs).
            let shape = p(31.0, 355.0);
            let right = |pos: Pos2, pressed: bool| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
            match frame {
                20 => ev.push(Event::PointerMoved(shape)),
                21 => ev.push(right(shape, true)),
                22 => ev.push(right(shape, false)),
                _ => {}
            }
            return;
        }
        Ok("pixelview") => {
            // The Pixels view button, then the Zoom tool on the badge three times.
            let (view, badge) = (p(1264.0, 16.0), p(840.0, 256.0));
            match frame {
                20 => ev.push(Event::PointerMoved(view)),
                21 => ev.push(down(view)),
                22 => ev.push(up(view)),
                30 => {
                    ev.push(Event::PointerMoved(badge));
                    ev.push(key(Key::Z));
                    ev.push(key_up(Key::Z));
                }
                41 | 61 | 81 => ev.push(down(badge)),
                42 | 62 | 82 => ev.push(up(badge)),
                _ => {}
            }
            return;
        }
        Ok("start") => {
            // The start window: switch it to the Pixel mode.
            let pixel = p(1174.0, 154.0);
            match frame {
                20 => ev.push(Event::PointerMoved(pixel)),
                21 => ev.push(down(pixel)),
                22 => ev.push(up(pixel)),
                _ => {}
            }
            return;
        }
        Ok("tip") => {
            // The pointer rests on the Rectangle button: its help appears beside the bar.
            if frame == 200 {
                ev.push(Event::PointerMoved(p(31.0, 253.0)));
            }
            return;
        }
        Ok("modes") => {
            let bar = p(396.0, 16.0);
            match frame {
                20 => ev.push(Event::PointerMoved(bar)),
                21 => ev.push(down(bar)),
                22 => ev.push(up(bar)),
                _ => {}
            }
            return;
        }
        _ => {}
    }
    match frame {
        20 => {
            ev.push(Event::PointerMoved(p(700.0, 500.0)));
            ev.push(key(Key::M));
            ev.push(key_up(Key::M));
        }
        30..=40 => drag(ev, 30, p(520.0, 600.0), p(650.0, 700.0)),
        50 => {
            ev.push(key(Key::T));
            ev.push(key_up(Key::T));
        }
        60..=70 => drag(ev, 60, p(330.0, 300.0), p(500.0, 420.0)),
        80 => ev.push(Event::Text("¡Hola ñandú! ".into())),
        82 => ev.push(Event::Text("Texto escrito en PressCraft.".into())),
        90 => {
            ev.push(key(Key::Escape));
            ev.push(key_up(Key::Escape));
        }
        // The Pixel mode button (third of the modes, right of the drawer).
        100 => {
            ev.push(Event::PointerMoved(p(345.0, 16.0)));
        }
        101 => ev.push(down(p(345.0, 16.0))),
        102 => ev.push(up(p(345.0, 16.0))),
        110 => {
            ev.push(Event::PointerMoved(p(700.0, 300.0)));
            ev.push(key(Key::B));
            ev.push(key_up(Key::B));
        }
        120..=130 => drag(ev, 120, p(600.0, 260.0), p(880.0, 380.0)),
        140..=150 => drag(ev, 140, p(600.0, 400.0), p(880.0, 300.0)),
        _ => {}
    }
}

pub fn run() -> bool {
    let mut r: Vec<String> = vec![];
    let fonts = crate::text::FontDb::quick();
    let mut tab = DocTab::new(crate::sample::sample_document(), None);
    tab.relayout(&fonts);
    check("composición del texto de muestra", tab.layouts.values().any(|l| l.frames.iter().any(|f| !f.glyphs.is_empty())), &mut r);
    let cita = tab.doc.stories.iter().find(|s| s.plain_text().contains("Un documento")).map(|s| s.id);
    check("la cita tiene líneas", cita.and_then(|id| tab.layouts.get(&id)).map(|l| l.frames.iter().any(|f| !f.lines.is_empty())).unwrap_or(false), &mut r);
    // Rendering.
    {
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)) };
        for p in &tab.doc.pages {
            let pm = crate::render::render_page_image(&ctx, p, 0.5, false);
            check("dibujar página", pm.map(|pm| pm.pixels().iter().any(|c| c.red() < 200)).unwrap_or(false), &mut r);
        }
    }
    // Save and open: PressCraft's own format is a PDF carrying the editable document.
    let dir = std::env::temp_dir().join("presscraft-selftest");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join("prueba-documento.pdf");
    let saved = crate::export::save_native(&tab, &fonts, &f).is_ok();
    let bytes = std::fs::read(&f).unwrap_or_default();
    check("guardar como PDF de PressCraft", saved && bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF\n"), &mut r);
    check("el PDF lleva páginas y el documento adjunto", bytes.windows(10).filter(|w| w == b"/Type /Pag").count() > tab.doc.pages.len() && bytes.windows(13).any(|w| w == b"/EmbeddedFile"), &mut r);
    let loaded = crate::fileio::open_any(&f);
    check("abrir el PDF para seguir editando", loaded.as_ref().map(|d| d.pages.len() == tab.doc.pages.len() && d.stories.len() == tab.doc.stories.len() && d.next_id == tab.doc.next_id).unwrap_or(false), &mut r);
    // A copy rewritten by another program still opens if the document's zip is in it.
    let mut rewritten = bytes.clone();
    if let Some(m) = rewritten.windows(crate::export::PDF_DATA_KEY.len()).position(|w| w == crate::export::PDF_DATA_KEY.as_bytes()) {
        rewritten[m + 1] = b'X';
    }
    check("encontrar el documento aunque cambie el PDF", crate::fileio::pdf_document_bytes(&rewritten).map(|d| crate::fileio::document_from_bytes(&d).is_ok()).unwrap_or(false), &mut r);
    let legacy = dir.join("prueba.presscraft");
    let wrote = crate::fileio::document_bytes(&tab.doc).map(|b| std::fs::write(&legacy, b).is_ok()).unwrap_or(false);
    check("abrir documentos .presscraft anteriores", wrote && crate::fileio::open_any(&legacy).is_ok(), &mut r);
    // Exports.
    for (kind, ext) in [(crate::menus::ExportKind::Pdf, "pdf"), (crate::menus::ExportKind::Png, "png"), (crate::menus::ExportKind::Jpeg, "jpg"), (crate::menus::ExportKind::Svg, "svg")] {
        let mut st = crate::dialogs::ExportState::new(&tab);
        st.kind = kind;
        st.dpi = 72.0;
        st.all_pages = false;
        let out = dir.join(format!("prueba.{ext}"));
        let ok = crate::fileio::export(&tab, &fonts, &st, &out).is_ok() && std::fs::metadata(&out).map(|m| m.len() > 1000).unwrap_or(false);
        check(&format!("exportar {ext}"), ok, &mut r);
    }
    check("un PDF exportado sin edición no se abre como documento", crate::fileio::open_any(&dir.join("prueba.pdf")).is_err(), &mut r);
    // SVG back in.
    let svg_in = crate::fileio::import_svg(&dir.join("prueba.svg"));
    check("importar SVG", svg_in.map(|(n, w, _)| !n.is_empty() && w > 100.0).unwrap_or(false), &mut r);
    // The Shape tool's shapes fill their box; the spiral stays open.
    for k in ShapeKind::ALL {
        let b = Geom::Preset { kind: k, w: 100.0, h: 80.0, a: k.default_param() }.to_bez();
        let bb = kurbo::Shape::bounding_box(&b);
        let closed = matches!(b.elements().last(), Some(kurbo::PathEl::ClosePath));
        let fits = bb.x0 > -0.6 && bb.y0 > -0.6 && bb.x1 < 100.6 && bb.y1 < 80.6 && bb.width() > 60.0 && bb.height() > 40.0;
        check(&format!("forma {}", k.name()), fits && closed == k.closed(), &mut r);
    }
    // Tools: every button's icons exist, one action keeps one icon in every studio, and no icon
    // stands for two different tools (the fill tools of the vector and pixel studios share one).
    let mut by_icon: std::collections::HashMap<&str, std::collections::BTreeSet<&str>> = Default::default();
    let mut icons_ok = true;
    for p in crate::app::Persona::ALL {
        icons_ok &= crate::icons::exists(p.icon());
        for t in crate::tools::tools_for(p) {
            let inf = crate::tools::info(t);
            icons_ok &= crate::icons::exists(inf.icon) && inf.icon != "scissors";
            by_icon.entry(inf.icon).or_default().insert(inf.name);
        }
    }
    check("todas las herramientas tienen icono (sin tijeras)", icons_ok, &mut r);
    let clash: Vec<&str> = by_icon.iter().filter(|(icon, names)| names.len() > 1 && **icon != "paint-bucket").map(|(icon, _)| *icon).collect();
    check(&format!("un icono por herramienta{}", if clash.is_empty() { String::new() } else { format!(" ({})", clash.join(", ")) }), clash.is_empty(), &mut r);
    let studio_icon_used = crate::app::Persona::ALL.iter().any(|p| by_icon.contains_key(p.icon()));
    check("los estudios tienen iconos propios", !studio_icon_used, &mut r);
    let cut: Vec<Vec<&str>> = crate::app::Persona::ALL.iter().map(|p| crate::tools::groups_for(*p).into_iter().flatten().find(|g| g.name == "Cortar").map(|g| g.tools.iter().map(|t| crate::tools::info(*t).icon).collect()).unwrap_or_default()).collect();
    check("Cortar es igual en Draw, Form y Pixel", !cut[0].is_empty() && cut.iter().all(|c| *c == cut[0]), &mut r);
    let shape_group = crate::tools::groups_for(crate::app::Persona::Vector).into_iter().flatten().find(|g| g.name == "Formas").map(|g| g.tools.len()).unwrap_or(0);
    check("Forma reúne rectángulo, elipse, polígono, estrella, espiral…", shape_group >= 12, &mut r);
    // The Outline view draws lines only.
    {
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &fonts, layouts: &tab.layouts, outline: true, draft: false, page_number: std::cell::Cell::new(Some(1)) };
        let pm = crate::render::render_page_image(&ctx, &tab.doc.pages[0], 0.5, false);
        let (dark, colour) = pm.map(|pm| (pm.pixels().iter().filter(|c| c.red() < 120).count(), pm.pixels().iter().filter(|c| (c.red() as i32 - c.blue() as i32).abs() > 60).count())).unwrap_or((0, 1));
        check("vista de contorno", dark > 100 && colour == 0, &mut r);
    }
    // Node editing.
    {
        use crate::palettes::{node_op, NodeOp};
        let mut vp = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(0.0, 0.0), PNode::corner(100.0, 0.0), PNode::corner(100.0, 100.0)], closed: false }] };
        let k = node_op(&mut vp, 0, Some(0), NodeOp::Add);
        check("nodos: añadir nodo", vp.subs[0].nodes.len() == 4 && k == Some(1), &mut r);
        node_op(&mut vp, 0, None, NodeOp::Symmetric);
        let n1 = vp.subs[0].nodes[1];
        let sym = ((n1.p[0] - n1.cin[0]) - (n1.cout[0] - n1.p[0])).abs() < 1e-6 && ((n1.p[1] - n1.cin[1]) - (n1.cout[1] - n1.p[1])).abs() < 1e-6;
        check("nodos: simétrico", sym && n1.smooth, &mut r);
        node_op(&mut vp, 0, None, NodeOp::Close);
        check("nodos: cerrar con línea", vp.subs[0].closed, &mut r);
        node_op(&mut vp, 0, Some(2), NodeOp::Break);
        check("nodos: separar nodo", !vp.subs[0].closed && vp.subs[0].nodes.len() == 5, &mut r);
        node_op(&mut vp, 0, None, NodeOp::Join);
        check("nodos: unir nodos", vp.subs[0].closed && vp.subs[0].nodes.len() == 4, &mut r);
    }
    // Tables and connectors.
    {
        let mut t = TableData::new(200.0, 100.0, 3, 2);
        t.insert_row(1);
        t.delete_col(0);
        t.set_cell(0, 0, "Total");
        check("tabla: filas, columnas y celdas", t.rows == 4 && t.cols == 1 && t.cells.len() == 4 && t.cell(0, 0) == "Total", &mut r);
        let mut doc = crate::sample::sample_document();
        let a_id = doc.new_id();
        let b_id = doc.new_id();
        let c_id = doc.new_id();
        let rect = |id: u64, x: f64| Node::new(id, "R", Kind::Shape(ShapeData { geom: Geom::Rect { w: 40.0, h: 40.0, r: 0.0 }, fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(x, 10.0), frame: false }));
        let conn = Node::new(c_id, "C", Kind::Shape(ShapeData { geom: Geom::Connector(ConnectorData { style: ConnStyle::Elbow, a: [0.0, 0.0], b: [1.0, 1.0], from: Some(a_id), to: Some(b_id) }), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 1.0), xf: Xf::default(), frame: false }));
        if let Some(l) = doc.pages[0].layers.first_mut() {
            l.children.extend([rect(a_id, 10.0), rect(b_id, 200.0), conn]);
        }
        doc.update_connectors();
        let ends = |d: &Document| d.get(c_id).and_then(|n| if let Kind::Shape(ShapeData { geom: Geom::Connector(c), .. }) = &n.kind { Some((c.a, c.b)) } else { None });
        let e1 = ends(&doc);
        if let Some(Node { kind: Kind::Shape(s), .. }) = doc.get_mut(b_id) {
            s.xf = Xf::translate(200.0, 150.0);
        }
        doc.update_connectors();
        let e2 = ends(&doc);
        check("conector: se pega a los objetos y los sigue", e1.map(|(a, b)| (a[0] - 50.0).abs() < 0.5 && (b[0] - 200.0).abs() < 0.5).unwrap_or(false) && e2.map(|(_, b)| b[1] > 140.0).unwrap_or(false), &mut r);
    }
    // Printing: booklet imposition and CMYK separations.
    {
        let mut ps = crate::print::PrintState::new(&tab);
        ps.paper = 1;
        ps.imposition = 3;
        ps.crop_marks = true;
        let sheets = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imprimir: folleto en hojas de dos páginas", sheets.len() == 2 && sheets.iter().all(|s| s.0 > s.1), &mut r);
        ps.imposition = 0;
        ps.color = 2;
        let seps = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imprimir: separaciones CMYK", seps.len() == 4 * tab.doc.pages.len(), &mut r);
    }
    // Booleans.
    let a = crate::booleans::flatten(&kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, 100.0, 100.0), 0.1));
    let b = crate::booleans::flatten(&kurbo::Shape::to_path(&kurbo::Circle::new((100.0, 100.0), 60.0), 0.1));
    for op in [crate::booleans::BoolOp::Add, crate::booleans::BoolOp::Subtract, crate::booleans::BoolOp::Intersect, crate::booleans::BoolOp::Xor, crate::booleans::BoolOp::Divide] {
        let res = crate::booleans::run(op, &[a.clone(), b.clone()]);
        check(&format!("geometría {}", op.name()), !res.is_empty() && res.iter().all(|p| !p.elements().is_empty()), &mut r);
    }
    // Filters and adjustments.
    let base = crate::raster::landscape(160, 120, true);
    for k in [crate::menus::FilterKind::Gaussian, crate::menus::FilterKind::Motion, crate::menus::FilterKind::Unsharp, crate::menus::FilterKind::Noise, crate::menus::FilterKind::Median, crate::menus::FilterKind::Mosaic, crate::menus::FilterKind::Emboss, crate::menus::FilterKind::Twirl, crate::menus::FilterKind::Clouds, crate::menus::FilterKind::OilPaint, crate::menus::FilterKind::Halftone, crate::menus::FilterKind::Offset] {
        let mut pm = base.clone();
        let f = crate::dialogs::default_filter(k);
        crate::filters::apply_filter(&mut pm, f, Rgba::BLACK, Rgba::WHITE, None);
        check(&format!("filtro {}", f.name()), pm.data() != base.data(), &mut r);
    }
    for adj in Adj::all() {
        let mut pm = base.clone();
        let tweak = match adj.clone() {
            Adj::BrightnessContrast { .. } => Adj::BrightnessContrast { brightness: 40.0, contrast: 20.0 },
            Adj::Levels { .. } => Adj::Levels { in_black: 0.1, in_white: 0.9, gamma: 1.3, out_black: 0.0, out_white: 1.0 },
            Adj::Curves { .. } => Adj::Curves { points: vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]] },
            Adj::Exposure { .. } => Adj::Exposure { exposure: 0.8, offset: 0.0, gamma: 1.0 },
            Adj::Vibrance { .. } => Adj::Vibrance { vibrance: 40.0, saturation: 10.0 },
            Adj::HueSaturation { .. } => Adj::HueSaturation { hue: 40.0, saturation: 20.0, lightness: 0.0, colorize: false },
            Adj::ColorBalance { .. } => Adj::ColorBalance { shadows: [20.0, 0.0, 0.0], midtones: [0.0, 20.0, 0.0], highlights: [0.0, 0.0, 20.0] },
            Adj::ShadowsHighlights { .. } => Adj::ShadowsHighlights { shadows: 60.0, highlights: 30.0 },
            Adj::SelectiveColor { .. } => Adj::SelectiveColor { reds: [30.0, 0.0, 0.0, 0.0], greens: [0.0; 4], blues: [0.0, 20.0, 0.0, 0.0], neutrals: [0.0, 0.0, 10.0, 0.0] },
            Adj::ChannelMixer { .. } => Adj::ChannelMixer { r: [80.0, 20.0, 0.0], g: [0.0, 100.0, 0.0], b: [0.0, 30.0, 70.0] },
            other => other,
        };
        crate::filters::apply_adj(&mut pm, &tweak, 1.0, None);
        check(&format!("ajuste {}", tweak.name()), pm.data() != base.data(), &mut r);
    }
    // Brushes.
    for mode in [crate::raster::BrushMode::Paint, crate::raster::BrushMode::Erase, crate::raster::BrushMode::Clone, crate::raster::BrushMode::Blur, crate::raster::BrushMode::Smudge, crate::raster::BrushMode::Dodge, crate::raster::BrushMode::Burn, crate::raster::BrushMode::Sponge] {
        let mut pm = base.clone();
        let mut sb = crate::raster::StrokeBuf::new(pm.clone());
        sb.clone_offset = (20.0, 10.0);
        let bp = crate::raster::BrushParams { size: 20.0, hardness: 0.5, opacity: 1.0, flow: 1.0, spacing: 0.1, color: Rgba::hex(0x00FF00), mode, strength: 1.0 };
        for i in 0..20 {
            crate::raster::stroke_to(&mut pm, &mut sb, 20.0 + i as f32 * 5.0, 60.0, &bp, &|_, _| 1.0);
        }
        check(&format!("pincel {mode:?}"), pm.data() != base.data(), &mut r);
    }
    // Fill and selections.
    let mut pm = base.clone();
    let mask = crate::raster::flood_mask(&pm, 5, 5, 40.0, true);
    crate::raster::fill_mask(&mut pm, &mask, Rgba::hex(0xFF0000), 1.0);
    check("bote de pintura", mask.iter().any(|v| *v > 0) && pm.data() != base.data(), &mut r);
    let mut sel = crate::raster::Selection::empty(0, 200.0, 150.0, 1.0);
    let shape = sel.rasterize(&kurbo::Shape::to_path(&kurbo::Ellipse::from_rect(kurbo::Rect::new(20.0, 20.0, 120.0, 100.0)), 0.1));
    sel.combine(&shape, crate::raster::SelOp::New);
    let n0 = sel.data.iter().filter(|v| **v > 0).count();
    sel.grow(3);
    let n1 = sel.data.iter().filter(|v| **v > 0).count();
    sel.feather(4.0);
    check("selección elíptica, expandir, desvanecer", n0 > 0 && n1 > n0 && !sel.outline().is_empty(), &mut r);
    // Text editing.
    if let Some(s) = tab.doc.stories.iter_mut().find(|s| s.plain_text().contains("PressCraft reúne")) {
        let before = s.char_count();
        let fmt = s.paras[0].fmt_at(0).clone();
        let end = crate::textedit::insert_text(s, (0, 3), "¡hola!\nnuevo párrafo ", &fmt);
        let after_ins = s.paras.len();
        let back = crate::textedit::delete_range(s, (0, 3), end);
        s.paras[0].format_range(0, 5, &|f| f.underline = true);
        check("editar texto (insertar, partir, borrar, dar formato)", back == (0, 3) && s.char_count() == before && after_ins >= 2 && s.paras[0].fmt_at(1).underline, &mut r);
    }
    tab.touch();
    tab.relayout(&fonts);
    check("recomponer tras editar", tab.layouts.len() == tab.doc.stories.len(), &mut r);
    // Paths.
    let mut ell = Node::new(9999, "Elipse", Kind::Shape(ShapeData { geom: Geom::Ellipse { w: 100.0, h: 60.0 }, fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::translate(10.0, 10.0), frame: false }));
    let tail = crate::tools::cut_path(&mut ell, Point::new(110.0, 40.0), 5.0);
    let opened = matches!(&ell.kind, Kind::Shape(ShapeData { geom: Geom::Path(p), .. }) if !p.subs[0].closed);
    if !opened || tail.is_some() {
        let els: Vec<String> = Geom::Ellipse { w: 100.0, h: 60.0 }.to_bez().elements().iter().map(|e| format!("{e:?}").chars().take(12).collect()).collect();
        eprintln!("tijeras: tail={} opened={opened} elementos={els:?}", tail.is_some());
    }
    check("el cuchillo abre una curva cerrada", tail.is_none() && opened, &mut r);
    let free = crate::tools::fit_freehand(&(0..40).map(|i| Point::new(i as f64 * 3.0, (i as f64 * 0.3).sin() * 20.0)).collect::<Vec<_>>(), 0.5);
    check("lápiz suaviza el trazo", free.subs.first().map(|s| s.nodes.len() >= 2 && s.nodes.len() < 40).unwrap_or(false), &mut r);
    let mut rect = Node::new(9998, "R", Kind::Shape(ShapeData { geom: Geom::Rect { w: 50.0, h: 40.0, r: 0.0 }, fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 2.0), xf: Xf::translate(5.0, 5.0), frame: false }));
    crate::tools::resize_node(&mut rect, Affine::translate((5.0, 5.0)) * Affine::scale(2.0) * Affine::translate((-5.0, -5.0)), true);
    check("escalar un rectángulo cambia su tamaño, no su trazo", matches!(&rect.kind, Kind::Shape(ShapeData { geom: Geom::Rect { w, .. }, stroke, .. }) if (*w - 100.0).abs() < 1e-6 && (stroke.width - 2.0).abs() < 1e-9), &mut r);
    let ok = r.iter().all(|l| l.starts_with('✓'));
    for l in &r {
        println!("{l}");
    }
    println!("{} de {} comprobaciones correctas", r.iter().filter(|l| l.starts_with('✓')).count(), r.len());
    ok
}
