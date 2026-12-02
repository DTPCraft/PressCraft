//! Chart's interface: the Chart tool (a click or a drag makes a chart; a click on a chart picks
//! its series and value), the options cards (the chart and its kind, its look, titles and
//! legend, each kind's own settings, the axes, numbers, data labels and the chosen series), the
//! floating «Datos del gráfico» table (Keynote's chart data editor, with pasting from a
//! spreadsheet), and «Convertir en objetos» for Draw, Form and Pixel.

use crate::app::App;
use crate::chart::{self, Chart, ChartKind, ErrKind, Grouping, LabelPos, LegendPos, LineKind, Marker, Missing, NumKind, SeriesAs, Ticks, TrendKind, Units};
use crate::model::*;
use crate::tools::Tool;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use kurbo::{Affine, Point};

#[derive(Default)]
pub struct ChartState {
    /// The chosen series of a chart (its colour, shape, axis, trend and error bars).
    pub series: Option<(u64, usize)>,
    /// The chosen category (a pie slice to pull out, a waterfall total, a tile's colour).
    pub point: Option<(u64, usize)>,
    /// The chosen text of a chart (its title, legend, axis labels...), changed on its own.
    pub part: Option<(u64, chart::Part)>,
    /// The chart whose data table is open.
    pub data: Option<u64>,
    /// The cell being typed in (row, column; row 0 the series' names, column 0 the
    /// categories) and its text.
    pub cell: Option<((usize, usize), String)>,
    /// Where the data table floats.
    pub data_pos: Option<Pos2>,
    pub now: f64,
}

/// A chart's object, mutable, inside a document tab.
pub(crate) fn chart_mut(t: &mut crate::app::DocTab, id: u64) -> Option<&mut Chart> {
    match t.doc.get_mut(id).map(|n| &mut n.kind) {
        Some(Kind::Shape(ShapeData { geom: Geom::Chart(c), .. })) => Some(c),
        _ => None,
    }
}

/// A change made in the data table.
enum Cell {
    Category(usize, String),
    Name(usize, String),
    Value(usize, usize, Option<f64>),
    Size(usize, usize, Option<f64>),
}

fn to_c32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.to_u8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn clipboard_text() -> Option<String> {
    None
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn set_clipboard_text(s: &str) {
    if let Ok(mut c) = arboard::Clipboard::new() {
        let _ = c.set_text(s.to_string());
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn set_clipboard_text(_s: &str) {}

fn cell_text(v: Option<f64>, point: bool) -> String {
    match v {
        Some(v) => chart::plain(v, chart::auto_decimals(v).max(if v.fract().abs() > 0.0 { 1 } else { 0 }).min(4), false, point),
        None => String::new(),
    }
}

impl App {
    /// A chart object, its map from chart units to the page, and its page.
    pub(crate) fn chart_of(&self, id: u64) -> Option<(&Chart, Affine, usize)> {
        let tab = self.tab()?;
        let n = tab.doc.get(id)?;
        let Kind::Shape(s) = &n.kind else { return None };
        let Geom::Chart(c) = &s.geom else { return None };
        Some((c, s.xf.a(), tab.page_of(id)?))
    }

    /// The chart the options speak of: the chosen one (or the one whose data table is open).
    pub(crate) fn chart_target(&self) -> Option<u64> {
        let tab = self.tab()?;
        tab.sel.iter().copied().find(|id| self.chart_of(*id).is_some()).or_else(|| self.chart.data.filter(|id| self.chart_of(*id).is_some()))
    }

    /// The topmost chart under a page point.
    fn chart_at(&self, page: usize, p: Point) -> Option<u64> {
        let tab = self.tab()?;
        let pg = tab.pages().get(page)?;
        let mut found = None;
        fn walk(n: &Node, p: Point, found: &mut Option<u64>) {
            if !n.visible || n.locked {
                return;
            }
            if let Kind::Shape(s @ ShapeData { geom: Geom::Chart(_), .. }) = &n.kind {
                // Anywhere inside its box (what it shows).
                let q = s.xf.a().inverse() * p;
                if s.local_bounds().contains(q) {
                    *found = Some(n.id);
                }
            }
            for c in &n.children {
                walk(c, p, found);
            }
        }
        for l in &pg.layers {
            walk(l, p, &mut found);
        }
        found
    }

    fn chart_edit(&mut self, id: u64, label: &str, f: impl FnOnce(&mut Chart)) {
        self.edit(label, |t| {
            if let Some(c) = chart_mut(t, id) {
                f(c);
            }
        });
    }

    fn chart_live(&mut self, id: u64, label: &str, f: impl FnOnce(&mut Chart)) {
        self.live_edit(label, |t| {
            if let Some(c) = chart_mut(t, id) {
                f(c);
            }
        });
    }

    /// The Chart tool's press: on a chart it is chosen with the series and value under the
    /// pointer (false: elsewhere, where a new chart is drawn).
    pub(crate) fn chart_press(&mut self, page: usize, p: Point) -> bool {
        let Some(id) = self.chart_at(page, p) else { return false };
        let picked = self.chart_of(id).and_then(|(c, xf, _)| c.pick(xf.inverse() * p));
        let part = self.chart_of(id).and_then(|(c, xf, _)| c.pick_part(xf.inverse() * p)).map(|(part, _)| (id, part));
        if let Some(t) = self.tab_mut() {
            t.sel = vec![id];
        }
        self.chart.part = part;
        self.chart.series = picked.map(|(s, _)| (id, s)).or(self.chart.series.filter(|(c, _)| *c == id));
        self.chart.point = picked.filter(|(_, i)| *i != usize::MAX).map(|(_, i)| (id, i));
        true
    }

    /// The selection pressed on a chart: a text of it (its title, legend, axis labels...) is
    /// chosen to change on its own, and a title or the legend goes where it's dragged; a value
    /// chooses its series (and category) and empty space the whole chart, both moved as any
    /// object (false).
    pub(crate) fn chart_press_inside(&mut self, page: usize, pt: Point, mods: egui::Modifiers) -> bool {
        if mods.shift || mods.command {
            return false;
        }
        let Some(tab) = self.tab() else { return false };
        let top = tab.pages().get(page).and_then(|pg| crate::tools::hit_test(pg, pt, 4.0 / tab.zoom, false));
        let Some(id) = top.filter(|id| self.chart_of(*id).is_some()) else { return false };
        let Some((c, xf, _)) = self.chart_of(id) else { return false };
        let q = xf.inverse() * pt;
        let piece = c.pick_part(q).map(|(part, index)| (part, if part == chart::Part::Legend { index.and_then(|i| c.legend_target(i)) } else { None }, c.look(part)));
        let value = c.pick(q);
        if let Some((part, target, lk)) = piece {
            if let Some(t) = self.tab_mut() {
                t.sel = vec![id];
            }
            self.chart.part = Some((id, part));
            if let Some((s, p)) = target {
                self.chart.series = s.map(|s| (id, s));
                self.chart.point = p.map(|p| (id, p));
            }
            if part.movable() {
                self.drag = crate::tools::Drag::ChartPart { chart: id, part, page, start: pt, base: [lk.dx, lk.dy], moved: false };
            }
            return true;
        }
        self.chart.part = None;
        match value {
            Some((s, i)) => {
                self.chart.series = Some((id, s));
                self.chart.point = (i != usize::MAX).then_some((id, i));
            }
            None => self.chart.point = None,
        }
        false
    }

    /// A chart's title, subtitle, legend or axis title dragged: it goes where it's put.
    pub(crate) fn chart_part_drag(&mut self, pos: Pos2) {
        let (id, part, page, start, base, moved) = match &self.drag {
            crate::tools::Drag::ChartPart { chart, part, page, start, base, moved } => (*chart, *part, *page, *start, *base, *moved),
            _ => return,
        };
        let cur = self.to_page(page, pos);
        let zoom = self.tab().map(|t| t.zoom).unwrap_or(1.0);
        if !moved {
            if cur.distance(start) * zoom <= 3.0 {
                return;
            }
            if let Some(t) = self.tab_mut() {
                t.snapshot("Mover una parte del gráfico");
            }
            if let crate::tools::Drag::ChartPart { moved, .. } = &mut self.drag {
                *moved = true;
            }
        }
        let Some((_, xf, _)) = self.chart_of(id) else { return };
        let inv = xf.inverse();
        let d = (inv * cur) - (inv * start);
        if let Some(t) = self.tab_mut() {
            if let Some(c) = chart_mut(t, id) {
                let mut l = c.look(part);
                l.dx = base[0] + d.x;
                l.dy = base[1] + d.y;
                c.set_look(part, l);
            }
            t.touch();
        }
        self.hint = format!("{}: suéltalo donde quieras", part.name());
    }

    /// The chosen text of a chart (its title, legend, axis labels...): its words, size, colour,
    /// weight, whether it shows, and its place.
    fn chart_part_card(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        use crate::theme::{pslider, section};
        use chart::Part;
        let Some(part) = self.chart.part.filter(|(cid, _)| *cid == id).map(|(_, p)| p) else { return };
        let pal = self.pal;
        let lk = c.look(part);
        section(ui, &pal, part.name(), None, |ui| {
            let words: Option<String> = match part {
                Part::Title => Some(c.title.clone()),
                Part::Subtitle => Some(c.subtitle.clone()),
                Part::XTitle => Some(c.x.title.clone()),
                Part::YTitle => Some(c.y.title.clone()),
                _ => None,
            };
            if let Some(mut s) = words {
                if ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY).hint_text("Texto")).changed() {
                    self.chart_live(id, "Texto del gráfico", |c| match part {
                        Part::Title => c.title = s.clone(),
                        Part::Subtitle => c.subtitle = s.clone(),
                        Part::XTitle => c.x.title = s.clone(),
                        Part::YTitle => c.y.title = s.clone(),
                        _ => {}
                    });
                }
            }
            let mut l = lk;
            let mut ch = false;
            let base_size = match part {
                Part::Title => c.size * 1.45,
                Part::Legend | Part::XTitle | Part::YTitle => c.size * 0.95,
                _ => c.size,
            };
            let mut size = l.size.unwrap_or(base_size);
            if pslider(ui, "Tamaño", &mut size, 4.0..=72.0, " pt", 1, false).changed() {
                l.size = Some(size);
                ch = true;
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Color").size(12.0));
                let mut col = l.color.unwrap_or(c.ink);
                if crate::colorui::edit_or_none(ui, &mut col) {
                    l.color = Some(col);
                    ch = true;
                }
                let bold = l.bold.unwrap_or(part == Part::Title);
                if crate::theme::icon_button(ui, &pal, "bold", 22.0, bold, "Negrita").clicked() {
                    l.bold = Some(!bold);
                    ch = true;
                }
                let mut shown = !l.hidden;
                if ui.checkbox(&mut shown, "Mostrar").changed() {
                    l.hidden = !shown;
                    ch = true;
                }
            });
            if part.movable() {
                ui.label(RichText::new("Arrástralo en el Lienzo para llevarlo a otro sitio.").size(11.0).color(pal.muted));
                if (l.dx != 0.0 || l.dy != 0.0) && ui.button("Volver a su sitio").clicked() {
                    l.dx = 0.0;
                    l.dy = 0.0;
                    ch = true;
                }
            }
            if !lk.is_plain() && ui.button("Como el resto del gráfico").on_hover_text("Quita su tamaño, color, peso y sitio propios").clicked() {
                l = chart::PartLook::default();
                ch = true;
            }
            if ch {
                self.chart_live(id, "Aspecto de una parte del gráfico", |c| c.set_look(part, l));
            }
        });
    }

    /// A double click on a chart opens its data table.
    pub(crate) fn chart_double_click(&mut self, page: usize, p: Point) -> bool {
        let Some(id) = self.chart_at(page, p) else { return false };
        if let Some(t) = self.tab_mut() {
            t.sel = vec![id];
        }
        self.chart.data = Some(id);
        self.chart.cell = None;
        true
    }

    /// A new chart of the kind chosen, in the middle of the page.
    pub(crate) fn chart_insert(&mut self, kind: ChartKind) {
        let Some(tab) = self.tab() else { return };
        let page = tab.page;
        let Some(pg) = tab.pages().get(page) else { return };
        let (pw, ph) = (pg.w, pg.h);
        let mut c = Chart::new(kind);
        let w = (pw * 0.6).clamp(240.0, 640.0);
        c.w = w;
        c.h = (w * 0.66).min(ph * 0.8);
        let xf = Affine::translate(((pw - c.w) / 2.0, (ph - c.h) / 2.0));
        let mut made = 0;
        self.edit("Nuevo gráfico", |t| {
            let id = t.doc.new_id();
            t.insert(page, Node::new(id, kind.name(), Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(c)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::from(xf), frame: false })));
            t.sel = vec![id];
            made = id;
        });
        // Made, it stays chosen with the selection tool.
        self.set_tool(Tool::Move);
        self.chart.series = Some((made, 0));
        self.chart.point = None;
    }

    /// The chart turned into ordinary objects (shapes, lines and text frames in a group), for
    /// Draw, Form and Pixel.
    pub(crate) fn chart_expand(&mut self, id: u64) {
        let Some((c, xf, _)) = self.chart_of(id) else { return };
        let built = match c.built_now() {
            Some(b) => (**b).clone(),
            None => c.build(&self.fonts),
        };
        let (font, name, w, h, corner) = (c.font.clone(), c.kind.name().to_string(), c.w, c.h, c.corner);
        let Some(Kind::Shape(bg)) = self.tab().and_then(|t| t.doc.get(id)).map(|n| n.kind.clone()) else { return };
        let k = xf.determinant().abs().sqrt();
        let faces = chart::Faces::new(&self.fonts, &font);
        let ascent = faces.regular.as_ref().map(|f| f.ascent).unwrap_or(0.8);
        let shape = |geom: kurbo::BezPath, fill: Paint, stroke: StrokeStyle| -> ShapeData {
            let mut p = geom;
            p.apply_affine(xf);
            ShapeData { geom: Geom::Path(VPath::from_bez(&p)), fill, stroke, xf: Xf::default(), frame: false }
        };
        self.edit("Convertir en objetos", |t| {
            let gid = t.doc.new_id();
            let mut group = Node::new(gid, &format!("{name} (objetos)"), Kind::Group);
            // Its background, as it was.
            if !bg.fill.is_none() || bg.stroke.visible() {
                let bid = t.doc.new_id();
                let geom = Geom::Rect { w, h, r: corner, rc: None, ck: None };
                group.children.push(Node::new(bid, "Fondo", Kind::Shape(ShapeData { geom, fill: bg.fill.clone(), stroke: bg.stroke.clone(), xf: bg.xf, frame: false })));
            }
            for p in &built.prims {
                match p {
                    chart::Prim::Fill { path, color } => {
                        let nid = t.doc.new_id();
                        group.children.push(Node::new(nid, "Forma", Kind::Shape(shape(path.clone(), Paint::Solid(*color), StrokeStyle::default()))));
                    }
                    chart::Prim::Line { path, color, width, dash } => {
                        let mut st = StrokeStyle::solid(*color, width * k);
                        if let Some((on, off)) = dash {
                            st.dash = vec![on * k, off * k];
                        }
                        let nid = t.doc.new_id();
                        group.children.push(Node::new(nid, "Línea", Kind::Shape(shape(path.clone(), Paint::None, st))));
                    }
                    chart::Prim::Text(tp) => {
                        let cf = CharFmt { family: font.clone(), style: if tp.bold { "Bold".into() } else { "Regular".into() }, size: tp.size, color: tp.color, ..CharFmt::default() };
                        let align = if tp.align < 0.25 {
                            Align::Left
                        } else if tp.align > 0.75 {
                            Align::Right
                        } else {
                            Align::Center
                        };
                        let pf = ParaFmt { align, ..ParaFmt::default() };
                        let fw = tp.width + 8.0;
                        let (frame, _) = crate::sample::text_node(&mut t.doc, "Texto", 0.0, 0.0, fw, tp.size * 1.45, vec![Para::new(&tp.text, "[Párrafo básico]", cf, pf)], 1);
                        let mut frame = frame;
                        if let Kind::Text(td) = &mut frame.kind {
                            // Its baseline where the chart had it, turned as it was.
                            let x0 = -tp.align * fw;
                            let local = Affine::translate(tp.at.to_vec2()) * Affine::rotate(tp.angle) * Affine::translate((x0, -tp.size * ascent - tp.size * 0.1));
                            td.xf = Xf::from(xf * local);
                        }
                        group.children.push(frame);
                    }
                }
            }
            crate::tools::replace_node(&mut t.doc, id, group);
            t.sel = vec![gid];
        });
        self.chart.series = None;
        self.chart.point = None;
        self.chart.data = None;
        let now = self.chart.now;
        self.notify("El gráfico es ahora un grupo de formas, líneas y textos: edítalos uno a uno en Draw, Form o Pixel.", now);
    }

    /// A Draw document (A4 across) with examples of charts, the first chosen (Chart's sample).
    pub(crate) fn chart_sample_tab(&self) -> crate::app::DocTab {
        let doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Gráficos".into(),
            kind: DocKind::Vector,
            w: 842.0,
            h: 595.0,
            pages: 1,
            facing: false,
            margins: 36.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 300.0,
            unit: Unit::Mm,
            color: ColorMode::Cmyk,
            profile: None,
            transparent: false,
        });
        let mut tab = crate::app::DocTab::new(doc, None);
        let place = [(ChartKind::Column, 36.0, 40.0, 470.0, 300.0), (ChartKind::Donut, 530.0, 40.0, 276.0, 300.0), (ChartKind::Line, 36.0, 360.0, 380.0, 200.0), (ChartKind::Bar, 430.0, 360.0, 376.0, 200.0)];
        let mut first = None;
        for (kind, x, y, w, h) in place {
            let mut c = Chart::new(kind);
            c.w = w;
            c.h = h;
            if kind == ChartKind::Bar {
                c.title = "Satisfacción por servicio".into();
                c.categories = ["Atención telefónica", "Entrega a domicilio", "Tienda en línea", "Devoluciones", "Garantía"].iter().map(|s| s.to_string()).collect();
                c.series = vec![chart::Series::new("Puntuación", &[8.4, 7.9, 9.1, 6.8, 7.5])];
                c.vary = true;
                c.show_values = true;
                c.legend = LegendPos::None;
                c.bar_radius = 3.0;
                c.number.decimals = Some(1);
            }
            let id = tab.doc.new_id();
            first.get_or_insert(id);
            tab.insert(0, Node::new(id, kind.name(), Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(c)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(x, y), frame: false })));
        }
        tab.sel = first.into_iter().collect();
        tab.need_fit = true;
        tab
    }

    /// Chart's cards in the options panel.
    pub(crate) fn chart_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{fold_section, section, segmented};
        let pal = self.pal;
        let target = self.chart_target();
        let current: Option<Chart> = target.and_then(|id| self.chart_of(id).map(|(c, _, _)| c.clone()));
        let w = ui.available_width();
        // The kind: sixteen tiles with their pictures (Numbers' chart types).
        section(ui, &pal, "Gráfico", None, |ui| {
            let kind_now = current.as_ref().map(|c| c.kind).unwrap_or(self.shape_opts.chart);
            // Four to a row, as wide as the card's inside (three 4-point gaps between them).
            let tile_w = ((ui.available_width() - 12.0) / 4.0).floor();
            let mut chosen = None;
            for row in ChartKind::ALL.chunks(4) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for k in row {
                        if crate::theme::option_tile(ui, &pal, tile_w, k.icon(), k.short(), *k == kind_now, k.hint()).clicked() {
                            chosen = Some(*k);
                        }
                    }
                });
            }
            ui.label(RichText::new(kind_now.hint()).size(11.0).color(pal.muted));
            if let Some(k) = chosen {
                self.shape_opts.chart = k;
                if let Some(id) = target {
                    self.chart_edit(id, "Tipo de gráfico", |c| c.set_kind(k));
                    if let Some(t) = self.tab_mut() {
                        if let Some(n) = t.doc.get_mut(id) {
                            n.name = k.name().to_string();
                        }
                    }
                }
            }
            match (target, current.as_ref()) {
                (Some(id), Some(c)) => {
                    if c.kind.groups() {
                        let mut g = c.grouping;
                        let opts: Vec<(Grouping, &str)> = Grouping::ALL.iter().map(|x| (*x, x.name())).collect();
                        if segmented(ui, &pal, &mut g, &opts, w) {
                            self.chart_edit(id, "Agrupación de las series", |c| c.grouping = g);
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if crate::dialogs_ui::primary(ui, &pal, "Datos del gráfico…") {
                            self.chart.data = Some(id);
                            self.chart.cell = None;
                        }
                        if ui.button("Filas ⇄ columnas").on_hover_text("Las filas pasan a ser las series y las series las filas (Numbers: «Trazar filas como series»)").clicked() {
                            self.chart_edit(id, "Intercambiar filas y columnas", |c| c.transpose());
                        }
                        if ui.button("Datos de ejemplo").on_hover_text("Cambia sus datos por un ejemplo de este tipo de gráfico").clicked() {
                            let k = c.kind;
                            self.chart_edit(id, "Datos de ejemplo", |c| c.set_example(k));
                        }
                    });
                }
                _ => {
                    ui.label(RichText::new("Haz clic en el Lienzo para un gráfico nuevo de este tipo, o arrastra para darle el tamaño.").size(11.0).color(pal.muted));
                    if ui.button("Insertar un gráfico").clicked() {
                        let k = self.shape_opts.chart;
                        self.chart_insert(k);
                    }
                }
            }
        });
        let (Some(id), Some(c)) = (target, current) else { return };
        self.chart_part_card(ui, id, &c);
        self.chart_style_card(ui, id, &c);
        self.chart_kind_card(ui, id, &c);
        if c.kind.cartesian() || c.kind == ChartKind::Radar {
            fold_section(ui, &pal, "chart-axes", "Ejes", false, |ui| self.chart_axes(ui, id, &c));
        }
        fold_section(ui, &pal, "chart-numbers", "Números", false, |ui| self.chart_numbers(ui, id, &c));
        fold_section(ui, &pal, "chart-labels", "Etiquetas de datos", true, |ui| self.chart_labels(ui, id, &c));
        self.chart_series_card(ui, id, &c);
        section(ui, &pal, "Organizar", None, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copiar los datos").on_hover_text("Como una tabla con tabuladores, para pegarla en Numbers, Excel o LibreOffice").clicked() {
                    set_clipboard_text(&c.to_tsv());
                    let now = self.chart.now;
                    self.notify("Datos del gráfico copiados.", now);
                }
                if ui.button("Convertir en objetos").on_hover_text("Formas, líneas y marcos de texto agrupados, para editarlos uno a uno en Draw, Form y Pixel").clicked() {
                    self.chart_expand(id);
                }
            });
            ui.label(RichText::new("El fondo y el borde del gráfico son el relleno y el trazo del objeto: cámbialos en Color y Estilo como en cualquier forma.").size(11.0).color(pal.muted));
        });
    }

    /// Its look: palette, type, text, titles and legend.
    fn chart_style_card(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        use crate::theme::{pslider, section};
        let pal = self.pal;
        section(ui, &pal, "Estilo", None, |ui| {
            ui.label(RichText::new("Colores").size(11.0).color(pal.muted));
            let mut palette = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for (i, p) in chart::PALETTES.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(54.0, 22.0), egui::Sense::click());
                    let on = c.palette % chart::PALETTES.len() == i;
                    ui.painter().rect_filled(r, 6.0, pal.field);
                    let cw = (r.width() - 8.0) / 5.0;
                    for (k, col) in p.colors.iter().take(5).enumerate() {
                        let cr = egui::Rect::from_min_size(egui::pos2(r.left() + 4.0 + k as f32 * cw, r.top() + 4.0), Vec2::new(cw - 1.0, r.height() - 8.0));
                        ui.painter().rect_filled(cr, 2.0, Color32::from_rgb((col >> 16) as u8, (col >> 8) as u8, *col as u8));
                    }
                    ui.painter().rect_stroke(r, 6.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.accent } else { pal.line }), egui::StrokeKind::Inside);
                    if resp.on_hover_text(p.name).clicked() {
                        palette = Some(i);
                    }
                }
            });
            // The document's colour schemes (from the colour wheel).
            let schemes = self.tab().map(|t| t.doc.schemes.clone()).unwrap_or_default();
            let mut scheme = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for s in &schemes {
                    if crate::harmony::scheme_tile(ui, &pal, &s.colors, c.colors == s.colors, &s.name) {
                        scheme = Some(s.colors.clone());
                    }
                }
                if ui.small_button("Rueda de colores…").on_hover_text("Armonías de color: guárdalas como esquema y úsalas aquí").clicked() {
                    let ctx = ui.ctx().clone();
                    self.open_harmony(&ctx);
                }
            });
            if let Some(cols) = scheme {
                self.chart_edit(id, "Esquema del gráfico", |c| {
                    c.colors = cols;
                    for s in &mut c.series {
                        s.color = None;
                    }
                    c.point_colors.clear();
                });
            }
            if let Some(i) = palette {
                self.chart_edit(id, "Colores del gráfico", |c| {
                    c.colors.clear();
                    c.palette = i;
                    // The palette paints every series and slice again.
                    for s in &mut c.series {
                        s.color = None;
                    }
                    c.point_colors.clear();
                });
            }
            let mut v = c.clone();
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut v.show_title, "Título").changed();
                changed |= ui.add(egui::TextEdit::singleline(&mut v.title).desired_width(f32::INFINITY).hint_text("Título del gráfico")).changed();
            });
            changed |= ui.add(egui::TextEdit::singleline(&mut v.subtitle).desired_width(f32::INFINITY).hint_text("Subtítulo")).changed();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Leyenda").size(12.0));
                crate::theme::combo("chart-legend").width((ui.available_width() - 4.0).max(120.0)).selected_text(v.legend.name()).show_ui(ui, |ui| {
                    for p in LegendPos::ALL {
                        changed |= ui.selectable_value(&mut v.legend, *p, p.name()).changed();
                    }
                });
            });
            let mut font = v.font.clone();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tipo de letra").size(12.0));
                let fams: Vec<String> = self.fonts.families.keys().cloned().collect();
                crate::theme::combo("chart-font").width((ui.available_width() - 4.0).max(120.0)).selected_text(font.clone()).height(320.0).show_ui(ui, |ui| {
                    for f in fams {
                        let label = f.clone();
                        ui.selectable_value(&mut font, f, label);
                    }
                });
            });
            if font != v.font {
                v.font = font;
                changed = true;
            }
            changed |= pslider(ui, "Tamaño del texto", &mut v.size, 6.0..=28.0, " pt", 1, false).changed();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Texto").size(12.0));
                changed |= crate::colorui::edit(ui, &mut v.ink);
                ui.add_space(8.0);
                ui.label(RichText::new("Cuadrícula").size(12.0));
                changed |= crate::colorui::edit(ui, &mut v.grid_color);
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Fondo del área").size(12.0)).on_hover_text("El rectángulo donde se dibujan los datos (el fondo de todo el gráfico es el relleno del objeto)");
                let mut bgc = v.plot_bg.unwrap_or(Rgba::CLEAR);
                if crate::colorui::edit_or_none(ui, &mut bgc) {
                    v.plot_bg = (bgc.a > 0.0).then_some(bgc);
                    changed = true;
                }
            });
            changed |= pslider(ui, "Esquinas del fondo", &mut v.corner, 0.0..=40.0, " pt", 0, false).changed();
            if changed {
                self.chart_live(id, "Estilo del gráfico", move |c| {
                    c.title = v.title;
                    c.show_title = v.show_title;
                    c.subtitle = v.subtitle;
                    c.legend = v.legend;
                    c.font = v.font;
                    c.size = v.size;
                    c.ink = v.ink;
                    c.grid_color = v.grid_color;
                    c.plot_bg = v.plot_bg;
                    c.corner = v.corner;
                });
            }
        });
    }

    /// Each kind's own settings: bars, lines, slices, bins, boxes, candles, bubbles.
    fn chart_kind_card(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        use crate::theme::{pslider, section, segmented};
        let pal = self.pal;
        let k = c.kind;
        let title = match k {
            ChartKind::Column | ChartKind::Combo => "Columnas y líneas",
            ChartKind::Bar => "Barras",
            ChartKind::Line | ChartKind::Area => "Líneas",
            ChartKind::Pie | ChartKind::Donut => "Sectores",
            ChartKind::Scatter | ChartKind::Bubble => "Puntos",
            ChartKind::Radar => "Radial",
            ChartKind::Waterfall => "Cascada",
            ChartKind::Funnel => "Embudo",
            ChartKind::Histogram => "Intervalos",
            ChartKind::BoxPlot => "Cajas",
            ChartKind::Stock => "Velas",
            ChartKind::Treemap => "Rectángulos",
        };
        let w = ui.available_width();
        let point = self.chart.point.filter(|(c, _)| *c == id).map(|(_, i)| i);
        section(ui, &pal, title, None, |ui| {
            let mut v = c.clone();
            let mut changed = false;
            if k.bars() && !matches!(k, ChartKind::Stock) {
                if matches!(k, ChartKind::Column | ChartKind::Bar | ChartKind::Combo) {
                    changed |= pslider(ui, "Espacio entre barras", &mut v.bar_gap, 0.0..=100.0, " %", 0, false).on_hover_text("Entre las barras de una misma categoría").changed();
                }
                changed |= pslider(ui, if k == ChartKind::Funnel { "Espacio entre etapas" } else { "Espacio entre grupos" }, &mut v.group_gap, 0.0..=400.0, " %", 0, false).changed();
                changed |= pslider(ui, "Redondeo de las esquinas", &mut v.bar_radius, 0.0..=24.0, " pt", 1, false).changed();
                if matches!(k, ChartKind::Column | ChartKind::Bar | ChartKind::Funnel) {
                    changed |= ui.checkbox(&mut v.vary, "Un color por categoría").on_hover_text("Con una sola serie, cada columna toma un color de la paleta (Excel: «Variar colores por punto»)").changed();
                }
            }
            if k.lines() && k != ChartKind::Histogram {
                let opts: Vec<(LineKind, &str)> = LineKind::ALL.iter().map(|x| (*x, x.name())).collect();
                if k != ChartKind::Radar && !(k == ChartKind::Scatter && !v.join) {
                    changed |= segmented(ui, &pal, &mut v.line, &opts, w);
                }
                if k == ChartKind::Scatter {
                    changed |= ui.checkbox(&mut v.join, "Unir los puntos con líneas").changed();
                }
                changed |= pslider(ui, "Grosor de las líneas", &mut v.line_w, 0.5..=8.0, " pt", 1, false).changed();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Marcadores").size(12.0));
                    crate::theme::combo("chart-marker").width((ui.available_width() - 4.0).max(120.0)).selected_text(v.marker.name()).show_ui(ui, |ui| {
                        for m in Marker::ALL {
                            changed |= ui.selectable_value(&mut v.marker, *m, m.name()).changed();
                        }
                    });
                });
                if v.marker != Marker::None {
                    changed |= pslider(ui, "Tamaño de los marcadores", &mut v.marker_size, 2.0..=20.0, " pt", 1, false).changed();
                }
                if matches!(k, ChartKind::Area | ChartKind::Combo | ChartKind::Radar) {
                    changed |= pslider(ui, "Opacidad del relleno", &mut v.fill_opacity, 0.05..=1.0, "", 2, false).changed();
                }
                if k == ChartKind::Radar {
                    changed |= ui.checkbox(&mut v.radar_fill, "Rellenar las áreas").changed();
                    changed |= ui.checkbox(&mut v.radar_round, "Anillos redondos").changed();
                }
                if !matches!(k, ChartKind::Radar | ChartKind::Scatter) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Valores que faltan").size(12.0));
                        crate::theme::combo("chart-missing").width((ui.available_width() - 4.0).max(110.0)).selected_text(v.missing.name()).show_ui(ui, |ui| {
                            for m in Missing::ALL {
                                changed |= ui.selectable_value(&mut v.missing, *m, m.name()).changed();
                            }
                        });
                    });
                }
            }
            match k {
                ChartKind::Pie | ChartKind::Donut => {
                    changed |= pslider(ui, "Ángulo inicial", &mut v.start_angle, 0.0..=360.0, "°", 0, false).changed();
                    let mut cw = v.clockwise;
                    if segmented(ui, &pal, &mut cw, &[(true, "Horario"), (false, "Antihorario")], w) {
                        v.clockwise = cw;
                        changed = true;
                    }
                    changed |= pslider(ui, "Separar los sectores", &mut v.explode, 0.0..=0.4, "", 2, false).changed();
                    if k == ChartKind::Donut {
                        changed |= pslider(ui, "Tamaño del hueco", &mut v.hole, 0.1..=0.9, "", 2, false).changed();
                        changed |= ui.checkbox(&mut v.hole_total, "Total en el centro").changed();
                    }
                    changed |= ui.checkbox(&mut v.leader, "Líneas guía a las etiquetas de fuera").changed();
                    match point {
                        Some(i) => {
                            let mut on = v.pulled.get(i).copied().unwrap_or(false);
                            if ui.checkbox(&mut on, format!("Sacar «{}» del círculo", c.category(i))).changed() {
                                while v.pulled.len() <= i {
                                    v.pulled.push(false);
                                }
                                v.pulled[i] = on;
                                changed = true;
                            }
                        }
                        None => {
                            ui.label(RichText::new("Haz clic en un sector con la herramienta Gráfico para sacarlo del círculo o darle su color.").size(11.0).color(pal.muted));
                        }
                    }
                }
                ChartKind::Waterfall => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Sube").size(12.0));
                        changed |= crate::colorui::edit(ui, &mut v.up);
                        ui.label(RichText::new("Baja").size(12.0));
                        changed |= crate::colorui::edit(ui, &mut v.down);
                        ui.label(RichText::new("Total").size(12.0));
                        changed |= crate::colorui::edit(ui, &mut v.total);
                    });
                    changed |= ui.checkbox(&mut v.connectors, "Líneas de unión").changed();
                    ui.label(RichText::new("Totales (se dibujan desde cero):").size(11.0).color(pal.muted));
                    ui.horizontal_wrapped(|ui| {
                        for i in 0..c.rows() {
                            let mut on = v.totals.get(i).copied().unwrap_or(false);
                            if ui.checkbox(&mut on, c.category(i)).changed() {
                                while v.totals.len() <= i {
                                    v.totals.push(false);
                                }
                                v.totals[i] = on;
                                changed = true;
                            }
                        }
                    });
                }
                ChartKind::Histogram => {
                    let mut auto = v.bins == 0 && v.bin_width.is_none();
                    if ui.checkbox(&mut auto, "Intervalos automáticos").changed() {
                        if auto {
                            v.bins = 0;
                            v.bin_width = None;
                        } else {
                            v.bins = 8;
                        }
                        changed = true;
                    }
                    if !auto {
                        let mut bins = v.bins.max(1) as f64;
                        if pslider(ui, "Número de intervalos", &mut bins, 1.0..=60.0, "", 0, false).changed() {
                            v.bins = bins.round() as u32;
                            v.bin_width = None;
                            changed = true;
                        }
                    }
                    changed |= ui.checkbox(&mut v.pareto, "Ordenar con la línea de Pareto").on_hover_text("Los intervalos de mayor a menor y la suma acumulada en porcentaje (eje derecho)").changed();
                }
                ChartKind::BoxPlot => {
                    changed |= ui.checkbox(&mut v.mean, "Marcar la media (×)").changed();
                    changed |= ui.checkbox(&mut v.outliers, "Valores atípicos como puntos").on_hover_text("Los que quedan a más de 1,5 veces el rango intercuartílico de la caja").changed();
                    changed |= pslider(ui, "Redondeo de las cajas", &mut v.bar_radius, 0.0..=12.0, " pt", 1, false).changed();
                }
                ChartKind::Stock => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Sube").size(12.0));
                        changed |= crate::colorui::edit(ui, &mut v.up);
                        ui.label(RichText::new("Baja").size(12.0));
                        changed |= crate::colorui::edit(ui, &mut v.down);
                    });
                    changed |= pslider(ui, "Espacio entre velas", &mut v.group_gap, 0.0..=400.0, " %", 0, false).changed();
                    ui.label(RichText::new("Series: apertura, máximo, mínimo y cierre (o máximo, mínimo y cierre).").size(11.0).color(pal.muted));
                }
                ChartKind::Bubble => {
                    changed |= pslider(ui, "Tamaño de las burbujas", &mut v.bubble_scale, 0.2..=3.0, "×", 2, false).changed();
                    changed |= pslider(ui, "Opacidad", &mut v.fill_opacity, 0.05..=1.0, "", 2, false).changed();
                    ui.label(RichText::new("El tamaño de cada burbuja está en la columna «Tamaño» de su serie, en Datos del gráfico.").size(11.0).color(pal.muted));
                }
                ChartKind::Treemap => {
                    changed |= pslider(ui, "Redondeo de las esquinas", &mut v.bar_radius, 0.0..=16.0, " pt", 1, false).changed();
                }
                _ => {}
            }
            // A category's own colour (slices, tiles, funnel stages, columns with one colour each).
            let per_point = matches!(k, ChartKind::Pie | ChartKind::Donut | ChartKind::Treemap) || (v.vary && matches!(k, ChartKind::Column | ChartKind::Bar | ChartKind::Funnel));
            if let (true, Some(i)) = (per_point, point) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Color de «{}»", c.category(i))).size(12.0));
                    let mut col = v.point_color(i);
                    if crate::colorui::edit(ui, &mut col) {
                        while v.point_colors.len() <= i {
                            v.point_colors.push(None);
                        }
                        v.point_colors[i] = Some(col);
                        changed = true;
                    }
                    if v.point_colors.get(i).copied().flatten().is_some() && ui.small_button("De la paleta").clicked() {
                        v.point_colors[i] = None;
                        changed = true;
                    }
                });
            }
            if changed {
                self.chart_live(id, "Ajustes del gráfico", move |c| {
                    let (kind, data) = (c.kind, (std::mem::take(&mut c.categories), std::mem::take(&mut c.series), c.w, c.h));
                    let keep_title = (c.title.clone(), c.subtitle.clone(), c.show_title);
                    *c = v;
                    // Only the settings come from the card: the data and size stay as they are now.
                    c.kind = kind;
                    c.categories = data.0;
                    c.series = data.1;
                    c.w = data.2;
                    c.h = data.3;
                    c.title = keep_title.0;
                    c.subtitle = keep_title.1;
                    c.show_title = keep_title.2;
                });
            }
        });
    }

    /// One axis's settings.
    fn chart_axis_ui(ui: &mut egui::Ui, pal: &crate::theme::Pal, key: &str, ax: &mut chart::Axis, values: bool, categories: bool) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui.checkbox(&mut ax.show, "Etiquetas").changed();
            changed |= ui.checkbox(&mut ax.line, "Línea").changed();
            changed |= ui.checkbox(&mut ax.grid, "Cuadrícula").changed();
            if values {
                changed |= ui.checkbox(&mut ax.minor_grid, "Cuadrícula fina").changed();
            }
            changed |= ui.checkbox(&mut ax.reverse, "Orden inverso").changed();
            if values {
                changed |= ui.checkbox(&mut ax.log, "Logarítmica").on_hover_text("Cada división multiplica por diez; solo valores positivos").changed();
            }
        });
        changed |= ui.add(egui::TextEdit::singleline(&mut ax.title).desired_width(f32::INFINITY).hint_text("Título del eje")).changed();
        if values {
            let mut limit = |ui: &mut egui::Ui, label: &str, v: &mut Option<f64>, guess: f64| {
                ui.horizontal(|ui| {
                    let mut auto = v.is_none();
                    if ui.checkbox(&mut auto, "").on_hover_text("Automático").changed() {
                        *v = if auto { None } else { Some(guess) };
                        changed = true;
                    }
                    ui.label(RichText::new(label).size(12.0));
                    match v {
                        Some(x) => {
                            changed |= crate::theme::num_field!(ui, x, ui.add(egui::DragValue::new(x).speed(0.5))).changed();
                        }
                        None => {
                            ui.label(RichText::new("Automático").size(11.0).color(pal.muted));
                        }
                    }
                });
            };
            limit(ui, "Mínimo", &mut ax.min, 0.0);
            limit(ui, "Máximo", &mut ax.max, 100.0);
            limit(ui, "Intervalo", &mut ax.step, 10.0);
            let mut minor = ax.minor as f64;
            if crate::theme::pslider(ui, "Divisiones menores", &mut minor, 0.0..=9.0, "", 0, false).changed() {
                ax.minor = minor.round() as u32;
                changed = true;
            }
        }
        if categories {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Ángulo").size(12.0));
                let name = match ax.angle {
                    None => "Automático".to_string(),
                    Some(a) => format!("{a:.0}°"),
                };
                crate::theme::combo(format!("{key}-angle")).width((ui.available_width() - 4.0).max(100.0)).selected_text(name).show_ui(ui, |ui| {
                    for (label, a) in [("Automático", None), ("0°", Some(0.0)), ("30°", Some(30.0)), ("45°", Some(45.0)), ("60°", Some(60.0)), ("90°", Some(90.0))] {
                        changed |= ui.selectable_value(&mut ax.angle, a, label).changed();
                    }
                });
            });
            let mut every = ax.every as f64;
            if crate::theme::pslider(ui, "Una etiqueta cada", &mut every, 0.0..=24.0, "", 0, false).on_hover_text("0: las que quepan").changed() {
                ax.every = every.round() as u32;
                changed = true;
            }
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Marcas").size(12.0));
            crate::theme::combo(format!("{key}-ticks")).width((ui.available_width() - 4.0).max(100.0)).selected_text(ax.ticks.name()).show_ui(ui, |ui| {
                for t in Ticks::ALL {
                    changed |= ui.selectable_value(&mut ax.ticks, *t, t.name()).changed();
                }
            });
        });
        changed
    }

    fn chart_axes(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        let pal = self.pal;
        let mut v = c.clone();
        let mut changed = false;
        let xy = c.kind.xy();
        let horizontal = c.kind == ChartKind::Bar;
        ui.label(RichText::new(if horizontal { "Valores (eje X)" } else { "Valores (eje Y)" }).font(crate::theme::semibold(12.0)).color(pal.ink));
        changed |= Self::chart_axis_ui(ui, &pal, "chart-y", &mut v.y, true, false);
        ui.separator();
        ui.label(RichText::new(if xy { "Valores (eje X)" } else if horizontal { "Categorías (eje Y)" } else { "Categorías (eje X)" }).font(crate::theme::semibold(12.0)).color(pal.ink));
        changed |= Self::chart_axis_ui(ui, &pal, "chart-x", &mut v.x, xy, !xy && c.kind != ChartKind::Radar);
        if c.series.iter().any(|s| s.axis2) || (c.kind == ChartKind::Histogram && c.pareto) {
            ui.separator();
            ui.label(RichText::new("Segundo eje (derecha)").font(crate::theme::semibold(12.0)).color(pal.ink));
            changed |= Self::chart_axis_ui(ui, &pal, "chart-y2", &mut v.y2, true, false);
        }
        if changed {
            self.chart_live(id, "Ejes del gráfico", move |c| {
                c.x = v.x;
                c.y = v.y;
                c.y2 = v.y2;
            });
        }
    }

    fn chart_numbers(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        use crate::theme::segmented;
        let pal = self.pal;
        let mut f = c.number.clone();
        let mut changed = false;
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Formato").size(12.0));
            crate::theme::combo("chart-numkind").width((ui.available_width() - 4.0).max(110.0)).selected_text(f.kind.name()).show_ui(ui, |ui| {
                for k in NumKind::ALL {
                    changed |= ui.selectable_value(&mut f.kind, *k, k.name()).changed();
                }
            });
        });
        ui.horizontal(|ui| {
            let mut auto = f.decimals.is_none();
            if ui.checkbox(&mut auto, "Decimales automáticos").changed() {
                f.decimals = if auto { None } else { Some(1) };
                changed = true;
            }
            if let Some(d) = f.decimals.as_mut() {
                changed |= crate::theme::num_field!(ui, d, 0..=8, ui.add(egui::DragValue::new(d).range(0..=8))).changed();
            }
        });
        changed |= ui.checkbox(&mut f.thousands, "Separador de miles").changed();
        let mut point = f.point;
        if segmented(ui, &pal, &mut point, &[(false, "1.234,5"), (true, "1,234.5")], w) {
            f.point = point;
            changed = true;
        }
        if f.kind == NumKind::Currency {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Moneda").size(12.0));
                for sym in ["€", "$", "£", "¥"] {
                    if ui.selectable_label(f.symbol == sym, sym).clicked() {
                        f.symbol = sym.into();
                        changed = true;
                    }
                }
                changed |= ui.add(egui::TextEdit::singleline(&mut f.symbol).desired_width(40.0)).changed();
            });
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Unidades").size(12.0));
            crate::theme::combo("chart-units").width((ui.available_width() - 4.0).max(110.0)).selected_text(f.units.name()).show_ui(ui, |ui| {
                for u in Units::ALL {
                    changed |= ui.selectable_value(&mut f.units, *u, u.name()).changed();
                }
            });
        });
        ui.horizontal(|ui| {
            changed |= ui.add(egui::TextEdit::singleline(&mut f.prefix).desired_width(60.0).hint_text("Antes")).changed();
            ui.label(RichText::new("1.234").size(12.0).color(pal.muted));
            changed |= ui.add(egui::TextEdit::singleline(&mut f.suffix).desired_width(60.0).hint_text("Después")).changed();
        });
        ui.label(RichText::new(format!("Ejemplo: {}", f.format(1234.5, 1))).size(11.0).color(pal.muted));
        if changed {
            self.chart_live(id, "Formato de los números", move |c| c.number = f);
        }
    }

    fn chart_labels(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        let mut v = c.clone();
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui.checkbox(&mut v.show_values, "Valor").changed();
            changed |= ui.checkbox(&mut v.show_percent, "Porcentaje").changed();
            changed |= ui.checkbox(&mut v.show_category, "Categoría").changed();
            changed |= ui.checkbox(&mut v.show_series, "Serie").changed();
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Posición").size(12.0));
            crate::theme::combo("chart-labelpos").width((ui.available_width() - 4.0).max(110.0)).selected_text(v.label_pos.name()).show_ui(ui, |ui| {
                for p in LabelPos::ALL {
                    changed |= ui.selectable_value(&mut v.label_pos, *p, p.name()).changed();
                }
            });
        });
        if changed {
            self.chart_live(id, "Etiquetas de datos", move |c| {
                c.show_values = v.show_values;
                c.show_percent = v.show_percent;
                c.show_category = v.show_category;
                c.show_series = v.show_series;
                c.label_pos = v.label_pos;
            });
        }
    }

    /// The chosen series: its name, colour, shape and axis, trend line and error bars.
    fn chart_series_card(&mut self, ui: &mut egui::Ui, id: u64, c: &Chart) {
        use crate::theme::{pslider, section};
        let pal = self.pal;
        if c.series.is_empty() || matches!(c.kind, ChartKind::Waterfall | ChartKind::Stock) {
            return;
        }
        let mut si = self.chart.series.filter(|(cid, s)| *cid == id && *s < c.series.len()).map(|(_, s)| s).unwrap_or(0);
        section(ui, &pal, "Serie", None, |ui| {
            ui.horizontal(|ui| {
                crate::theme::combo("chart-series").width((ui.available_width() - 4.0).max(120.0)).selected_text(c.series[si].name.clone()).show_ui(ui, |ui| {
                    for (k, s) in c.series.iter().enumerate() {
                        ui.selectable_value(&mut si, k, s.name.clone());
                    }
                });
            });
            self.chart.series = Some((id, si));
            let mut s = c.series[si].clone();
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Nombre").size(12.0));
                changed |= ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(f32::INFINITY)).changed();
            });
            let per_point = matches!(c.kind, ChartKind::Pie | ChartKind::Donut | ChartKind::Treemap) || (c.vary && c.series.len() == 1);
            if !per_point {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Color").size(12.0));
                    let mut col = c.series_color(si);
                    if crate::colorui::edit(ui, &mut col) {
                        s.color = Some(col);
                        changed = true;
                    }
                    if s.color.is_some() && ui.small_button("De la paleta").clicked() {
                        s.color = None;
                        changed = true;
                    }
                });
            }
            if c.kind == ChartKind::Combo {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Forma").size(12.0));
                    crate::theme::combo("chart-series-shape").width((ui.available_width() - 4.0).max(110.0)).selected_text(s.shape.name()).show_ui(ui, |ui| {
                        for a in SeriesAs::ALL {
                            changed |= ui.selectable_value(&mut s.shape, *a, a.name()).changed();
                        }
                    });
                });
            }
            if matches!(c.kind, ChartKind::Column | ChartKind::Line | ChartKind::Area | ChartKind::Combo | ChartKind::Scatter | ChartKind::Bubble) {
                changed |= ui.checkbox(&mut s.axis2, "En el segundo eje (derecha)").on_hover_text("Para series de otra escala, como un porcentaje junto a importes").changed();
            }
            // Bars and slices filled with a symbol of the document (a pictograph).
            if matches!(c.kind, ChartKind::Column | ChartKind::Bar | ChartKind::Combo | ChartKind::Pie | ChartKind::Donut | ChartKind::Histogram | ChartKind::Waterfall) {
                let syms: Vec<(u64, String)> = self.tab().map(|t| t.doc.symbols.iter().map(|x| (x.id, x.name.clone())).collect()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Símbolo").size(12.0)).on_hover_text("Rellena las barras o sectores con copias de un símbolo del documento (Ventana › Símbolos)");
                    let cur = s.symbol.and_then(|id| syms.iter().find(|x| x.0 == id)).map(|x| x.1.clone()).unwrap_or_else(|| "Ninguno".into());
                    crate::theme::combo("chart-series-symbol").width((ui.available_width() - 4.0).max(110.0)).selected_text(cur).show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut s.symbol, None, "Ninguno").changed();
                        for (id, name) in &syms {
                            changed |= ui.selectable_value(&mut s.symbol, Some(*id), name).changed();
                        }
                    });
                });
                if syms.is_empty() {
                    ui.label(RichText::new("Crea un símbolo con objetos elegidos para usarlo aquí.").size(11.0).color(pal.muted));
                }
            }
            // A line's look as in Draw: its dash style and arrowheads at its ends.
            if matches!(c.kind, ChartKind::Line | ChartKind::Combo | ChartKind::Scatter) {
                let dashes = builtin_dashes();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_sized(Vec2::new(44.0, 20.0), egui::Label::new(RichText::new("Estilo").size(12.0)));
                    let (pr, _) = ui.allocate_exact_size(Vec2::new(32.0, 18.0), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pr));
                    crate::widths::dash_preview(&mut child, &pal, &s.dash, pr.size());
                    let name = dashes.iter().find(|d| d.dash == s.dash).map(|d| d.name.clone()).unwrap_or_else(|| "Personalizado".into());
                    crate::theme::combo("chart-series-dash").width((ui.available_width() - 4.0).max(70.0)).selected_text(name).show_ui(ui, |ui| {
                        for d in &dashes {
                            ui.horizontal(|ui| {
                                let pic = crate::widths::dash_preview(ui, &pal, &d.dash, Vec2::new(48.0, 14.0));
                                if ui.selectable_label(s.dash == d.dash, &d.name).clicked() || pic.clicked() {
                                    s.dash = d.dash.clone();
                                    changed = true;
                                }
                            });
                        }
                    });
                });
                for (label, key, end) in [("Inicio", "chart-line-start", false), ("Final", "chart-line-end", true)] {
                    let cur = if end { s.arrow_end } else { s.arrow_start };
                    if let Some(pick) = crate::graphui::head_combo(ui, &pal, key, label, Some(cur), true) {
                        let v = pick.unwrap_or(crate::model::ArrowHead::None);
                        if end {
                            s.arrow_end = v;
                        } else {
                            s.arrow_start = v;
                        }
                        changed = true;
                    }
                }
            }
            if matches!(c.kind, ChartKind::Column | ChartKind::Line | ChartKind::Area | ChartKind::Combo | ChartKind::Scatter | ChartKind::Bubble) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Tendencia").size(12.0));
                    crate::theme::combo("chart-trend").width((ui.available_width() - 4.0).max(110.0)).selected_text(s.trend.name()).show_ui(ui, |ui| {
                        for t in TrendKind::ALL {
                            changed |= ui.selectable_value(&mut s.trend, *t, t.name()).changed();
                        }
                    });
                });
                if matches!(s.trend, TrendKind::Poly | TrendKind::Moving) {
                    let mut n = s.trend_n.max(2) as f64;
                    if pslider(ui, if s.trend == TrendKind::Poly { "Grado" } else { "Periodo" }, &mut n, 2.0..=if s.trend == TrendKind::Poly { 6.0 } else { 24.0 }, "", 0, false).changed() {
                        s.trend_n = n.round() as u32;
                        changed = true;
                    }
                }
                if !matches!(s.trend, TrendKind::None | TrendKind::Moving) {
                    ui.horizontal(|ui| {
                        changed |= ui.checkbox(&mut s.trend_eq, "Ecuación").changed();
                        changed |= ui.checkbox(&mut s.trend_r2, "R²").changed();
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Barras de error").size(12.0));
                    crate::theme::combo("chart-errors").width((ui.available_width() - 4.0).max(110.0)).selected_text(s.errors.name()).show_ui(ui, |ui| {
                        for e in ErrKind::ALL {
                            changed |= ui.selectable_value(&mut s.errors, *e, e.name()).changed();
                        }
                    });
                });
                match s.errors {
                    ErrKind::Fixed => changed |= pslider(ui, "Valor", &mut s.err_value, 0.0..=1000.0, "", 2, true).changed(),
                    ErrKind::Percent => changed |= pslider(ui, "Porcentaje", &mut s.err_value, 0.0..=100.0, " %", 1, false).changed(),
                    ErrKind::StdDev => changed |= pslider(ui, "Desviaciones", &mut s.err_value, 0.5..=3.0, "×", 1, false).changed(),
                    _ => {}
                }
            }
            if changed {
                self.chart_live(id, "Serie del gráfico", move |c| {
                    if let Some(x) = c.series.get_mut(si) {
                        let values = std::mem::take(&mut x.values);
                        let sizes = std::mem::take(&mut x.sizes);
                        *x = s;
                        x.values = values;
                        x.sizes = sizes;
                    }
                });
            }
        });
    }

    /// The floating «Datos del gráfico» table: the categories down, the series across (each
    /// bubble series with its sizes), typed or pasted from a spreadsheet.
    pub(crate) fn chart_data_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.chart.data else { return };
        let Some((c, _, _)) = self.chart_of(id) else {
            self.chart.data = None;
            return;
        };
        let c = c.clone();
        let pal = self.pal;
        let point = c.number.point;
        let bubbles = c.kind == ChartKind::Bubble;
        let rows = c.rows();
        let pos = self.chart.data_pos.unwrap_or_else(|| egui::pos2(self.canvas_rect.right() - 600.0, self.canvas_rect.top() + 60.0).max(self.canvas_rect.left_top() + Vec2::splat(20.0)));
        let mut close = false;
        let mut cells: Vec<Cell> = vec![];
        let mut op: Option<&'static str> = None;
        let mut sel_row: Option<usize> = None;
        let mut sel_col: Option<usize> = None;
        let mut editing = self.chart.cell.clone();
        let area = egui::Area::new(egui::Id::new("chart-data")).order(egui::Order::Foreground).default_pos(pos).movable(true).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).corner_radius(12).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_max_width(640.0);
                ui.horizontal(|ui| {
                    crate::icons::paint(ui, "chart-data", egui::Rect::from_min_size(ui.cursor().min + Vec2::new(0.0, 1.0), Vec2::splat(16.0)), pal.accent);
                    ui.add_space(22.0);
                    ui.label(RichText::new("Datos del gráfico").font(crate::theme::semibold(14.0)).color(pal.ink));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Listo").clicked() {
                            close = true;
                        }
                    });
                });
                ui.label(RichText::new("Las filas son las categorías y las columnas las series. Pega aquí una tabla de Numbers, Excel o LibreOffice.").size(11.0).color(pal.muted));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, what, tip) in [
                        ("+ Fila", "row+", "Una categoría más al final"),
                        ("+ Serie", "col+", "Una serie más a la derecha"),
                        ("− Fila", "row-", "Quita la última fila (o la elegida)"),
                        ("− Serie", "col-", "Quita la última serie (o la elegida)"),
                        ("Filas ⇄ columnas", "swap", "Las filas pasan a ser las series"),
                        ("Pegar tabla", "paste", "Cambia los datos por la tabla del portapapeles"),
                        ("Copiar", "copy", "Copia los datos como una tabla"),
                    ] {
                        if ui.button(label).on_hover_text(tip).clicked() {
                            op = Some(what);
                        }
                    }
                });
                ui.add_space(4.0);
                egui::ScrollArea::both().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("chart-data-grid").spacing(Vec2::new(4.0, 3.0)).show(ui, |ui| {
                        // The header: the series' names (with «Tamaño» columns for bubbles).
                        ui.label(RichText::new("").size(11.0));
                        for (k, s) in c.series.iter().enumerate() {
                            let key = (0usize, k + 1);
                            let mut text = match &editing {
                                Some((kk, t)) if *kk == key => t.clone(),
                                _ => s.name.clone(),
                            };
                            let r = ui.add_sized([if bubbles { 72.0 } else { 84.0 }, 22.0], egui::TextEdit::singleline(&mut text).font(egui::FontId::proportional(12.0)).text_color(to_c32(c.series_color(k))));
                            if r.has_focus() {
                                sel_col = Some(k);
                            }
                            if r.changed() {
                                editing = Some((key, text.clone()));
                                cells.push(Cell::Name(k, text));
                            } else if r.lost_focus() && matches!(&editing, Some((kk, _)) if *kk == key) {
                                editing = None;
                            }
                            if bubbles {
                                ui.label(RichText::new("Tamaño").size(11.0).color(pal.muted));
                            }
                        }
                        ui.end_row();
                        for i in 0..rows {
                            let key = (i + 1, 0usize);
                            let mut text = match &editing {
                                Some((kk, t)) if *kk == key => t.clone(),
                                _ => c.categories.get(i).cloned().unwrap_or_default(),
                            };
                            let r = ui.add_sized([120.0, 22.0], egui::TextEdit::singleline(&mut text).hint_text((i + 1).to_string()));
                            if r.has_focus() {
                                sel_row = Some(i);
                            }
                            if r.changed() {
                                editing = Some((key, text.clone()));
                                cells.push(Cell::Category(i, text));
                            } else if r.lost_focus() && matches!(&editing, Some((kk, _)) if *kk == key) {
                                editing = None;
                            }
                            for (k, s) in c.series.iter().enumerate() {
                                for size_col in [false, true] {
                                    if size_col && !bubbles {
                                        continue;
                                    }
                                    let key = (i + 1, (k + 1) * 2 + size_col as usize);
                                    let v = if size_col { s.sizes.get(i).copied().flatten() } else { s.values.get(i).copied().flatten() };
                                    let mut text = match &editing {
                                        Some((kk, t)) if *kk == key => t.clone(),
                                        _ => cell_text(v, point),
                                    };
                                    let r = ui.add_sized([if bubbles { 72.0 } else { 84.0 }, 22.0], egui::TextEdit::singleline(&mut text).align(egui::Align2::RIGHT_CENTER));
                                    if r.has_focus() {
                                        sel_row = Some(i);
                                        sel_col = Some(k);
                                    }
                                    if r.changed() {
                                        editing = Some((key, text.clone()));
                                        let parsed = chart::parse_number(&text);
                                        cells.push(if size_col { Cell::Size(k, i, parsed) } else { Cell::Value(k, i, parsed) });
                                    } else if r.lost_focus() && matches!(&editing, Some((kk, _)) if *kk == key) {
                                        editing = None;
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        });
        self.chart.data_pos = Some(area.response.rect.min);
        self.chart.cell = editing;
        if !cells.is_empty() {
            self.chart_live(id, "Datos del gráfico", |c| {
                for cell in cells {
                    match cell {
                        Cell::Category(i, t) => {
                            while c.categories.len() <= i {
                                c.categories.push(String::new());
                            }
                            c.categories[i] = t;
                        }
                        Cell::Name(k, t) => {
                            if let Some(s) = c.series.get_mut(k) {
                                s.name = t;
                            }
                        }
                        Cell::Value(k, i, v) => {
                            if let Some(s) = c.series.get_mut(k) {
                                while s.values.len() <= i {
                                    s.values.push(None);
                                }
                                s.values[i] = v;
                            }
                        }
                        Cell::Size(k, i, v) => {
                            if let Some(s) = c.series.get_mut(k) {
                                while s.sizes.len() <= i {
                                    s.sizes.push(None);
                                }
                                s.sizes[i] = v;
                            }
                        }
                    }
                }
            });
        }
        if let Some(what) = op {
            self.chart.cell = None;
            match what {
                "row+" => self.chart_edit(id, "Añadir fila", |c| c.add_row(usize::MAX)),
                "col+" => self.chart_edit(id, "Añadir serie", |c| c.add_series(usize::MAX)),
                "row-" => self.chart_edit(id, "Quitar fila", |c| {
                    let n = c.rows();
                    if n > 0 {
                        c.remove_row(sel_row.unwrap_or(n - 1).min(n - 1));
                    }
                }),
                "col-" => self.chart_edit(id, "Quitar serie", |c| {
                    let n = c.series.len();
                    if n > 1 {
                        c.remove_series(sel_col.unwrap_or(n - 1).min(n - 1));
                    }
                }),
                "swap" => self.chart_edit(id, "Intercambiar filas y columnas", |c| c.transpose()),
                "paste" => {
                    let now = self.chart.now;
                    match clipboard_text() {
                        Some(t) if !t.trim().is_empty() => {
                            let mut ok = false;
                            self.chart_edit(id, "Pegar datos", |c| ok = c.from_table(&t));
                            self.notify(if ok { "Datos pegados en el gráfico." } else { "El portapapeles no tiene una tabla de números." }, now);
                        }
                        _ => self.notify("El portapapeles está vacío: copia una tabla en tu hoja de cálculo.", now),
                    }
                }
                "copy" => {
                    set_clipboard_text(&c.to_tsv());
                    let now = self.chart.now;
                    self.notify("Datos del gráfico copiados.", now);
                }
                _ => {}
            }
        }
        // Esc closes it (when no cell is being typed in).
        if close || (self.chart.cell.is_none() && !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
            self.chart.data = None;
            self.chart.cell = None;
        }
    }

    /// The chosen series' values drawn over the chart on the Lienzo (with the Chart tool).
    pub(crate) fn paint_chart(&self, painter: &egui::Painter) {
        let Some(id) = self.chart_target() else { return };
        let Some((c, xf, page)) = self.chart_of(id) else { return };
        let Some(b) = c.built.as_ref() else { return };
        let Some(tab) = self.tab() else { return };
        // The chosen text: its pieces outlined (a legend entry of the chosen series alone).
        if let Some(part) = self.chart.part.filter(|(cid, _)| *cid == id).map(|(_, p)| p) {
            for r in b.regions.iter().filter(|r| r.part == part) {
                let q = [Point::new(r.rect.x0, r.rect.y0), Point::new(r.rect.x1, r.rect.y1)].map(|p| crate::canvas::page_to_screen(tab, self.canvas_rect, page, xf * p));
                let rr = egui::Rect::from_two_pos(q[0], q[1]).expand(2.0);
                painter.rect_stroke(rr, 3.0, Stroke::new(1.5, self.pal.accent), egui::StrokeKind::Outside);
            }
        }
        if !matches!(self.tool(), Tool::Chart | Tool::Move) {
            return;
        }
        let sel = self.chart.series.filter(|(cid, _)| *cid == id).map(|(_, s)| s);
        let point = self.chart.point.filter(|(cid, _)| *cid == id).map(|(_, i)| i);
        let accent = self.pal.accent;
        for m in &b.marks {
            let picked = match point {
                Some(i) if matches!(c.kind, ChartKind::Pie | ChartKind::Donut | ChartKind::Treemap | ChartKind::Funnel) => m.point == i && Some(m.series) == sel.or(Some(m.series)),
                _ => Some(m.series) == sel,
            };
            if !picked {
                continue;
            }
            let r = kurbo::Shape::bounding_box(&m.path);
            let q = [Point::new(r.x0, r.y0), Point::new(r.x1, r.y1)].map(|p| crate::canvas::page_to_screen(tab, self.canvas_rect, page, xf * p));
            let rr = egui::Rect::from_two_pos(q[0], q[1]).expand(1.5);
            painter.rect_stroke(rr, 2.0, Stroke::new(1.5, accent), egui::StrokeKind::Outside);
        }
    }

    /// PRESSCRAFT_TEST=chartkinds: one example of every kind of chart on a large page.
    pub(crate) fn test_chart_kinds(&mut self) {
        self.set_persona(crate::app::Persona::Chart);
        let mut tab = self.chart_sample_tab();
        if let Some(pg) = tab.doc.pages.get_mut(0) {
            pg.w = 1720.0;
            pg.h = 1240.0;
            pg.keep_own_setup();
            for l in &mut pg.layers {
                l.children.clear();
            }
        }
        for (i, kind) in ChartKind::ALL.iter().enumerate() {
            let (cw, ch) = (410.0, 290.0);
            let (x, y) = (20.0 + (i % 4) as f64 * (cw + 15.0), 20.0 + (i / 4) as f64 * (ch + 15.0));
            let mut c = Chart::new(*kind);
            c.w = cw;
            c.h = ch;
            if *kind == ChartKind::Column {
                c.show_values = true;
                c.bar_radius = 3.0;
            }
            if *kind == ChartKind::Line {
                c.line = LineKind::Smooth;
            }
            if *kind == ChartKind::Area {
                c.grouping = Grouping::Stacked;
            }
            if *kind == ChartKind::Histogram {
                c.pareto = true;
            }
            let id = tab.doc.new_id();
            tab.insert(0, Node::new(id, kind.name(), Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(c)), fill: Paint::Solid(Rgba::WHITE), stroke: StrokeStyle::solid(Rgba::hex(0xD9D9DE), 1.0), xf: Xf::translate(x, y), frame: false })));
        }
        tab.sel.clear();
        tab.need_fit = true;
        tab.doc.title = "Tipos de gráfico".into();
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
    }

    /// PRESSCRAFT_TEST=chartdata: Chart's sample with its first chart chosen and its data table
    /// open (=chartsel: a series picked with the Chart tool).
    pub(crate) fn test_chart_data(&mut self, table: bool) {
        self.set_persona(crate::app::Persona::Chart);
        let tab = self.chart_sample_tab();
        self.docs.push(tab);
        self.active = self.docs.len() - 1;
        let Some(id) = self.tab().and_then(|t| t.sel.first().copied()) else { return };
        if table {
            self.set_tool(Tool::Move);
            self.chart.data = Some(id);
        } else {
            self.set_tool(Tool::Chart);
            self.chart.series = Some((id, 1));
        }
    }

    /// PRESSCRAFT_TEST=chartpart: Chart's sample with the selection on its first chart's title
    /// (larger, red, chosen) and its legend moved down and bold, as clicks and a drag would.
    pub(crate) fn test_chart_part(&mut self) {
        self.test_chart_data(true);
        self.chart.data = None;
        let Some(id) = self.tab().and_then(|t| t.sel.first().copied()) else { return };
        if let Some(t) = self.tab_mut() {
            if let Some(c) = chart_mut(t, id) {
                if c.title.trim().is_empty() {
                    c.title = "Ventas por trimestre".into();
                }
                c.set_look(chart::Part::Title, chart::PartLook { size: Some(22.0), color: Some(Rgba::hex(0xFF3B30)), ..Default::default() });
                c.set_look(chart::Part::Legend, chart::PartLook { bold: Some(true), dy: 24.0, ..Default::default() });
            }
            t.touch();
        }
        self.chart.part = Some((id, chart::Part::Title));
    }
}
