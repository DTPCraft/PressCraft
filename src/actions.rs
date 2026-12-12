//! What every menu command does (the operations themselves are in `ops.rs`).

use crate::app::{App, DocTab, Persona};
use crate::dialogs::Dialog;
use crate::menus::Action;
use crate::model::*;
use eframe::egui;
use kurbo::Affine;

/// A document's colour mode and its profile: the one given, else the one it had if it suits the
/// mode, else the mode's usual one. Turning it grey makes its pictures grey.
pub fn set_color_mode(doc: &mut Document, m: ColorMode, profile: Option<String>) {
    let was = doc.color_mode;
    doc.color_mode = m;
    let kept = doc.profile.clone().filter(|p| crate::icc::suits(p, m));
    doc.profile = profile.filter(|p| crate::icc::suits(p, m)).or(kept).or_else(|| crate::icc::default_for(m));
    if m == ColorMode::Gray && was != ColorMode::Gray {
        for p in doc.pages.iter_mut().chain(doc.masters.iter_mut()) {
            for l in &mut p.layers {
                l.walk_mut(&mut |n| {
                    if let Kind::Pixel(px) = &mut n.kind {
                        crate::raster::desaturate(px.raster.make_mut());
                    }
                });
            }
        }
    }
}

/// What a page's content does when the page becomes `w` × `h`: it scales with the page (each
/// object resizing as with its handles: strokes and text keep their size; pictures in frames
/// too), or it stays where the anchor says (column, row: 0 left/top, 1 centre, 2 right/bottom),
/// with the guides and the rulers' zero.
pub fn resize_page_content(p: &mut Page, w: f64, h: f64, scale: bool, anchor: (u8, u8)) {
    let (w0, h0) = (p.w.max(1e-6), p.h.max(1e-6));
    if (w - w0).abs() < 1e-9 && (h - h0).abs() < 1e-9 {
        return;
    }
    if scale {
        let (sx, sy) = (w / w0, h / h0);
        let m = Affine::scale_non_uniform(sx, sy);
        for l in &mut p.layers {
            scale_all(l, m);
        }
        for g in &mut p.guides {
            *g = g.transformed(m);
        }
        if let Some(o) = &mut p.origin {
            *o = (o.0 * sx, o.1 * sy);
        }
    } else {
        let d = kurbo::Vec2::new((w - w0) * anchor.0 as f64 / 2.0, (h - h0) * anchor.1 as f64 / 2.0);
        for l in &mut p.layers {
            l.transform_by(Affine::translate(d));
        }
        for g in &mut p.guides {
            *g = g.transformed(Affine::translate(d));
        }
        if let Some(o) = &mut p.origin {
            *o = (o.0 + d.x, o.1 + d.y);
        }
    }
}

/// Every Lienzo (and master) stood upright (`landscape` false) or laid on its side: its width and
/// height swapped where they don't match it, its content staying centred on it. True when one
/// changed (a square one has no orientation).
pub fn set_orientation(doc: &mut Document, landscape: bool) -> bool {
    let mut changed = false;
    for p in doc.pages.iter_mut().chain(doc.masters.iter_mut()) {
        if (p.w > p.h) != landscape && (p.w - p.h).abs() > 1e-9 {
            let (w, h) = (p.h, p.w);
            resize_page_content(p, w, h, false, (1, 1));
            p.w = w;
            p.h = h;
            changed = true;
        }
    }
    changed
}

/// The orientation of a Lienzo: apaisado (true), vertical (false), none when it's square.
pub fn orientation_of(p: &Page) -> Option<bool> {
    ((p.w - p.h).abs() > 1e-9).then_some(p.w > p.h)
}

/// Scales a layer's objects and everything in them, pictures in their frames included.
fn scale_all(n: &mut Node, m: Affine) {
    if n.is_group() {
        for c in &mut n.children {
            scale_all(c, m);
        }
        return;
    }
    let had_children = !n.children.is_empty();
    crate::tools::resize_node(n, m, true);
    // A picture frame keeps its picture where it is on `resize_node`: here it follows.
    if had_children && matches!(&n.kind, Kind::Shape(s) if s.frame) {
        for c in &mut n.children {
            scale_all(c, m);
        }
    }
}

impl App {
    pub fn action(&mut self, act: Action, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        use Action as A;
        match act {
            A::About => self.dialog = Some(Dialog::About),
            A::Settings => self.dialog = Some(Dialog::Settings),
            A::Help => self.dialog = Some(Dialog::Help),
            A::Shortcuts => self.dialog = Some(Dialog::Shortcuts),
            A::Quit => {
                if self.docs.iter().any(|d| d.dirty) {
                    self.dialog = Some(Dialog::ConfirmQuit);
                } else {
                    self.quit_requested = true;
                }
            }
            A::New => self.dialog = Some(Dialog::new_document(self.persona)),
            A::NewFromClipboard => match crate::fileio::clipboard_image() {
                Some(pm) => {
                    let doc = crate::fileio::doc_from_pixmap(pm, "Desde el portapapeles");
                    self.docs.push(DocTab::new(doc, None));
                    self.active = self.docs.len() - 1;
                    self.set_persona(Persona::Pixel);
                }
                None => self.notify("El portapapeles no tiene ninguna imagen.", now),
            },
            A::Open => self.ask_file(crate::app::FileWhat::Open { from_start: false }),
            A::OpenRecent(i) => {
                if let Some(p) = self.settings.recent.get(i).cloned() {
                    self.open_path(&p);
                }
            }
            A::Sample => {
                self.docs.push(DocTab::new(crate::sample::sample_document(), None));
                self.active = self.docs.len() - 1;
                self.set_persona(Persona::Layout);
            }
            A::Close => self.close_doc(self.active),
            A::CloseAll => {
                if self.docs.iter().any(|d| d.dirty) {
                    self.dialog = Some(Dialog::ConfirmCloseAll);
                } else {
                    self.docs.clear();
                    self.active = 0;
                }
            }
            A::Save => self.save(false, now),
            A::SaveAs => self.save(true, now),
            A::Revert => {
                if let Some(p) = self.tab().and_then(|t| t.path.clone()) {
                    if let Ok(doc) = crate::fileio::open_any(&p) {
                        let i = self.active;
                        self.docs[i] = DocTab::new(doc, Some(p));
                    }
                }
            }
            A::Place => self.place(now),
            A::Export => {
                if let Some(t) = self.tab() {
                    self.dialog = Some(Dialog::Export(crate::dialogs::ExportState::new(t)));
                }
            }
            A::QuickExport(k) => {
                if let Some(tab) = self.tab() {
                    let mut d = crate::dialogs::ExportState::new(tab);
                    d.kind = k;
                    self.run_export(d, now);
                }
            }
            A::Package => self.package(now),
            A::Print => {
                if let Some(t) = self.tab() {
                    self.dialog = Some(Dialog::Print(Box::new(crate::print::PrintState::new(t))));
                }
                let _ = now;
            }
            A::DocSetup => {
                if let Some(t) = self.tab() {
                    self.dialog = Some(Dialog::doc_setup(t));
                }
            }
            A::OpenFontCraft => {
                let ok = std::process::Command::new("open").args(["-a", "FontCraft"]).status().map(|s| s.success()).unwrap_or(false);
                if !ok {
                    self.notify("FontCraft no está en Aplicaciones.", now);
                }
            }
            A::Undo => {
                if let Some(t) = self.tab_mut() {
                    t.undo();
                }
            }
            A::Redo => {
                if let Some(t) = self.tab_mut() {
                    t.redo();
                }
            }
            A::Copy => self.copy(false),
            A::Cut => self.copy(true),
            A::CopyMerged => self.copy_merged(now),
            A::Paste => self.paste(false, now),
            A::PasteInPlace => self.paste(true, now),
            // In Graph, the chosen node (or line) of a diagram goes, not the whole diagram.
            A::Delete => {
                if !self.mesh_delete() && !self.graph_delete() {
                    self.delete_selection();
                }
            }
            A::Duplicate => self.power_duplicate(),
            A::StepRepeat => self.dialog = Some(Dialog::StepRepeat { count: 3, dx: 20.0, dy: 20.0 }),
            A::SelectAll => self.select_all(),
            A::Deselect => {
                if let Some(t) = self.tab_mut() {
                    t.sel.clear();
                    t.psel = None;
                    t.text = None;
                }
            }
            A::FindReplace => self.dialog = Some(Dialog::FindReplace { find: String::new(), replace: String::new(), case: false, grep: false, found: None }),
            A::FillSelection => self.fill_pixel_selection(false, now),
            A::StrokeSelection => self.fill_pixel_selection(true, now),
            A::FreeTransform => self.set_tool(crate::tools::Tool::Move),
            A::AddPage => self.add_pages(1),
            A::InsertPages => self.dialog = Some(Dialog::InsertPages { count: 2 }),
            A::DuplicatePage => self.duplicate_page(),
            A::DeletePage => {
                // A master can go even when it's the last one (the pages keep their setup).
                if self.tab().map(|t| t.pages().len() > 1 || t.masters_view).unwrap_or(false) {
                    self.edit("Eliminar Lienzo", |t| {
                        let i = t.page;
                        t.pages_mut().remove(i);
                        if t.masters_view {
                            for p in t.doc.pages.iter_mut() {
                                p.master = match p.master {
                                    Some(m) if m == i => None,
                                    Some(m) if m > i => Some(m - 1),
                                    m => m,
                                };
                            }
                            if t.doc.masters.is_empty() {
                                t.masters_view = false;
                                t.need_fit = true;
                            }
                        }
                        t.page = i.saturating_sub(1).min(t.pages().len().saturating_sub(1));
                        crate::ops::tidy_stories(&mut t.doc);
                        t.sel.clear();
                    });
                }
            }
            A::MasterView => {
                if let Some(t) = self.tab_mut() {
                    if !t.doc.masters.is_empty() {
                        t.masters_view = !t.masters_view;
                        t.page = 0;
                        t.sel.clear();
                        t.need_fit = true;
                        t.touch();
                    }
                }
            }
            // A master passes all its setup to the page (size, margins, columns, paper, zero
            // point), its items and its guides; [Ninguna] leaves the page with what it has.
            A::ApplyMaster(m) => self.edit("Aplicar Lienzo maestro", |t| {
                if !t.masters_view {
                    let i = t.page;
                    let origin = m.and_then(|m| t.doc.masters.get(m)).map(|m| m.origin);
                    if let Some(p) = t.doc.pages.get_mut(i) {
                        p.master = m;
                        p.own_setup = false;
                        if let Some(o) = origin {
                            p.origin = o;
                        }
                    }
                    t.doc.sync_masters();
                    t.need_fit = true;
                }
            }),
            A::ApplyMasterAll(m) => self.edit("Aplicar el Lienzo Maestro a todos los Lienzos", |t| {
                let origin = m.and_then(|m| t.doc.masters.get(m)).map(|m| m.origin);
                for p in t.doc.pages.iter_mut() {
                    p.master = m;
                    p.own_setup = false;
                    if let Some(o) = origin {
                        p.origin = o;
                    }
                }
                t.doc.sync_masters();
                t.need_fit = true;
            }),
            A::FollowMaster(follow) => self.edit(if follow { "Usar la configuración del Lienzo Maestro" } else { "Configuración propia del Lienzo" }, |t| {
                if !t.masters_view {
                    let i = t.page;
                    if let Some(p) = t.doc.pages.get_mut(i) {
                        p.own_setup = !follow;
                    }
                    t.doc.sync_masters();
                }
            }),
            A::EditMaster => {
                if let Some(t) = self.tab_mut() {
                    if let Some(m) = (!t.masters_view).then(|| t.doc.pages.get(t.page).and_then(|p| p.master)).flatten() {
                        t.masters_view = true;
                        t.page = m;
                        t.sel.clear();
                        t.need_fit = true;
                        t.touch();
                    }
                }
            }
            // A new master with the page's setup, guides and items (the page stays as it is).
            A::MasterFromPage => self.edit("Tomar como Lienzo Maestro", |t| {
                if t.masters_view {
                    return;
                }
                let Some(src) = t.doc.pages.get(t.page).cloned() else { return };
                let id = t.doc.new_id();
                let letter = (b'A' + t.doc.masters.len().min(25) as u8) as char;
                let mut m = Page::new(id, &format!("{letter}-Maestro"), src.w, src.h);
                m.margins = src.margins;
                m.columns = src.columns;
                m.gutter = src.gutter;
                m.bg = src.bg;
                m.origin = src.origin;
                m.guides = src.guides.clone();
                let mut next = t.doc.next_id + 1;
                let mut layers = src.layers.clone();
                for l in &mut layers {
                    l.reassign_ids(&mut next);
                }
                t.doc.next_id = next;
                let ids: Vec<u64> = layers.iter().map(|l| l.id).collect();
                m.layers = layers;
                if m.layers.is_empty() {
                    let lid = t.doc.new_id();
                    m.layers.push(Node::new(lid, "Capa 1", Kind::Group));
                }
                t.doc.masters.push(m);
                crate::tools::duplicate_stories(&mut t.doc, &ids);
            }),
            A::NewMaster => self.edit("Nuevo Lienzo maestro", |t| {
                let (w, h) = t.doc.pages.first().map(|p| (p.w, p.h)).unwrap_or((595.0, 842.0));
                let id = t.doc.new_id();
                let letter = (b'A' + t.doc.masters.len().min(25) as u8) as char;
                let mut m = Page::new(id, &format!("{letter}-Maestro"), w, h);
                let lid = t.doc.new_id();
                m.layers.push(Node::new(lid, "Capa 1", Kind::Group));
                t.doc.masters.push(m);
            }),
            A::FirstPage | A::PrevPage | A::NextPage | A::LastPage => {
                if let Some(t) = self.tab_mut() {
                    let n = t.pages().len();
                    t.page = match act {
                        A::FirstPage => 0,
                        A::PrevPage => t.page.saturating_sub(1),
                        A::NextPage => (t.page + 1).min(n - 1),
                        _ => n - 1,
                    };
                    t.need_fit = true;
                }
            }
            A::GoToPage => self.dialog = Some(Dialog::GoToPage { page: self.tab().map(|t| t.page + 1).unwrap_or(1) }),
            A::MarginsColumns => {
                if let Some(t) = self.tab() {
                    if let Some(p) = t.pages().get(t.page) {
                        self.dialog = Some(Dialog::Margins { m: p.margins, columns: p.columns, gutter: p.gutter, all: true });
                    }
                }
            }
            A::CreateGuides => self.dialog = Some(Dialog::CreateGuides { rows: 2, cols: 2, gutter: 12.0, margins: true }),
            A::ClearGuides => self.edit("Borrar guías", |t| {
                let i = t.page;
                if let Some(p) = t.pages_mut().get_mut(i) {
                    p.guides.clear();
                }
            }),
            A::Numbering => self.dialog = Some(Dialog::Numbering { start: self.tab().map(|t| t.doc.start_number).unwrap_or(1) }),
            A::ImageSize => {
                if let Some(t) = self.tab() {
                    self.dialog = Some(Dialog::image_size(t));
                }
            }
            A::CanvasSize => {
                if let Some(t) = self.tab() {
                    self.dialog = Some(Dialog::canvas_size(t));
                }
            }
            A::CropToObjects => {
                let r = self.tab().and_then(|t| {
                    let page = t.page;
                    let pg = t.pages().get(page)?;
                    let b = pg.layers.iter().filter(|l| l.visible).flat_map(|l| l.children.iter()).filter(|c| c.visible).filter_map(|c| c.page_bounds()).reduce(|a, b| a.union(b))?;
                    Some((page, b))
                });
                match r {
                    Some((page, r)) if r.width() > 0.5 && r.height() > 0.5 => self.crop_page(page, r),
                    _ => {
                        let now = self.graph.now;
                        self.notify("No hay objetos en el Lienzo.", now);
                    }
                }
            }
            A::CropToSelection => {
                let r = self.tab().and_then(|t| match &t.psel {
                    Some(s) => s.bounds_px().map(|(x0, y0, x1, y1)| (s.page, kurbo::Rect::new(x0 as f64 / s.scale, y0 as f64 / s.scale, x1 as f64 / s.scale, y1 as f64 / s.scale))),
                    None => t.sel_bounds().zip(t.sel_page()).map(|(b, p)| (p, b)),
                });
                if let Some((page, r)) = r {
                    self.crop_page(page, r);
                }
            }
            A::ApplyCrop => {
                if let Some((page, r)) = self.crop.take() {
                    if r.width() > 1.0 && r.height() > 1.0 {
                        if matches!(self.persona, crate::app::Persona::Vector | crate::app::Persona::Layout) {
                            self.crop_objects(page, r);
                        } else {
                            self.crop_page(page, r);
                        }
                    }
                }
            }
            A::RotateCanvas(deg) => self.rotate_canvas(deg),
            A::FlipCanvas(h) => self.edit("Voltear Lienzo", |t| {
                let i = t.page;
                let Some(p) = t.pages().get(i).cloned() else { return };
                let m = if h { Affine::new([-1.0, 0.0, 0.0, 1.0, p.w, 0.0]) } else { Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, p.h]) };
                for l in &mut t.pages_mut()[i].layers {
                    l.transform_by(m);
                }
            }),
            A::SetColorMode(m) => self.edit("Modo de color", |t| set_color_mode(&mut t.doc, m, None)),
            A::HdrExposure(step) => {
                if let Some(t) = self.tab_mut() {
                    t.exposure = if step == 0 { 0.0 } else { (t.exposure + step as f32 * 0.5).clamp(-8.0, 8.0) };
                }
            }
            A::TransparentBg => self.edit("Fondo transparente", |t| {
                let make_clear = t.pages().get(t.page).map(|p| p.bg.is_some()).unwrap_or(false);
                for p in t.doc.pages.iter_mut().chain(t.doc.masters.iter_mut()) {
                    p.bg = if make_clear { None } else { Some(Rgba::WHITE) };
                }
            }),
            A::Flatten | A::MergeVisible => self.flatten(),
            A::FontBigger => self.format_text("Tamaño", &|f| f.size = (f.size * 1.1).round().max(f.size + 1.0)),
            A::FontSmaller => self.format_text("Tamaño", &|f| f.size = (f.size / 1.1).round().min(f.size - 1.0).max(1.0)),
            A::Bold | A::Italic => {
                let key = if act == A::Bold { egui::Key::B } else { egui::Key::I };
                if self.tab().map(|t| t.text.is_some()).unwrap_or(false) {
                    self.pending_events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
                } else {
                    let word = if act == A::Bold { "Bold" } else { "Italic" };
                    self.format_text(word, &move |f| f.style = word.to_string());
                }
            }
            A::Underline => {
                let on = !self.current_char_fmt().underline;
                self.format_text("Subrayado", &move |f| f.underline = on);
            }
            A::Strike => {
                let on = !self.current_char_fmt().strike;
                self.format_text("Tachado", &move |f| f.strike = on);
            }
            A::SetCaps(c) => self.format_text("Mayúsculas", &move |f| f.caps = c),
            A::ChangeCase(k) => self.change_case(k),
            A::Superscript => self.format_text("Superíndice", &|f| f.position = 1),
            A::Subscript => self.format_text("Subíndice", &|f| f.position = -1),
            A::BaselineNormal => self.format_text("Línea de base", &|f| f.position = 0),
            A::TextAlign(al) => self.format_para("Alineación", &move |p| p.align = al),
            A::CreateOutlines => self.create_outlines(),
            A::InsertChar(s) => {
                if self.tab().map(|t| t.text.is_some()).unwrap_or(false) {
                    self.type_text(s);
                    if s == "«»" {
                        self.pending_events.push(egui::Event::Key { key: egui::Key::ArrowLeft, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
                    }
                } else {
                    self.notify("Haz clic en un texto con la herramienta Texto para insertar caracteres.", now);
                }
            }
            A::FillPlaceholder => self.fill_placeholder(),
            A::ToggleHiddenChars => {
                self.settings.hidden_chars = !self.settings.hidden_chars;
                self.settings.save();
            }
            A::TextStyle(k) => self.text_style_action(k, now),
            A::TextMore(k) => self.text_more(k, now),
            A::TextFrameOptions => {
                let t = self.tab().and_then(|t| t.selected().into_iter().find_map(|n| if let Kind::Text(t) = &n.kind { Some(t.clone()) } else { None }));
                match t {
                    Some(t) => self.dialog = Some(Dialog::TextFrame { columns: t.columns, gutter: t.gutter, inset: t.inset, valign: t.valign, opts: t.opts.clone() }),
                    None => self.notify("Selecciona un marco de texto.", now),
                }
            }
            A::Wrap(m) => {
                let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                self.edit("Ajuste de texto", |t| {
                    for id in ids {
                        if let Some(n) = t.doc.get_mut(id) {
                            n.wrap = m;
                        }
                    }
                });
            }
            A::Unthread => self.unthread(),
            A::ShowTab(_, panel) => self.show_panel(panel),
            A::ColorHarmony => self.open_harmony(ctx),
            A::DataMerge => self.merge.open = true,
            A::TableInText => self.dialog = Some(crate::dialogs::Dialog::CreateTable(crate::tablemode::TableDraft { in_text: true, ..Default::default() })),
            A::EditGuides => self.open_guide_editor(None),
            A::GuidesFromObjects => self.guides_from_objects(now),
            A::GuideCmd(page, index, cmd) => self.guide_cmd(page, index, cmd),
            A::UnlockNode(id) => {
                self.edit("Desbloquear objeto", |t| {
                    if let Some(n) = t.doc.get_mut(id) {
                        n.locked = false;
                    }
                    t.sel = vec![id];
                });
            }
            A::ShowSection(k) => {
                // The Selección's section, open and in view.
                self.set_tool(crate::tools::Tool::Move);
                self.settings.right_open = true;
                let title = if k == 0 { "Duplicación avanzada" } else { "Matriz de repetición" };
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("section-reveal"), title.to_string()));
                if self.tab().is_none_or(|t| t.sel.is_empty()) {
                    let now = ctx.input(|i| i.time);
                    self.notify("Elige un objeto: sus opciones aparecen en las opciones de la Selección.", now);
                }
            }
            A::Group => self.group(),
            A::Ungroup => self.ungroup(),
            A::Lock | A::Hide => {
                let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                let lock = act == A::Lock;
                self.edit(if lock { "Bloquear" } else { "Ocultar" }, |t| {
                    for id in &ids {
                        if let Some(n) = t.doc.get_mut(*id) {
                            if lock {
                                n.locked = true;
                            } else {
                                n.visible = false;
                            }
                        }
                    }
                    t.sel.clear();
                });
            }
            A::UnlockAll | A::ShowAll => {
                let unlock = act == A::UnlockAll;
                self.edit(if unlock { "Desbloquear todo" } else { "Mostrar todo" }, |t| {
                    let i = t.page;
                    if let Some(p) = t.pages_mut().get_mut(i) {
                        for l in &mut p.layers {
                            l.walk_mut(&mut |c| {
                                if unlock {
                                    c.locked = false;
                                } else {
                                    c.visible = true;
                                }
                            });
                        }
                    }
                });
            }
            A::Arrange(k) => self.arrange(k),
            A::AlignObjects(how) => self.align_objects(how),
            A::FlipH | A::FlipV => {
                let h = act == A::FlipH;
                self.transform_selection(if h { "Voltear horizontal" } else { "Voltear vertical" }, &move |c| Affine::translate(c.to_vec2()) * Affine::scale_non_uniform(if h { -1.0 } else { 1.0 }, if h { 1.0 } else { -1.0 }) * Affine::translate(-c.to_vec2()));
            }
            A::Rotate(deg) => self.transform_selection("Rotar", &move |c| Affine::translate(c.to_vec2()) * Affine::rotate((deg as f64).to_radians()) * Affine::translate(-c.to_vec2())),
            A::TransformDialog => self.dialog = Some(Dialog::Transform { dx: 0.0, dy: 0.0, scale: 100.0, angle: 0.0 }),
            A::Repeat(kind) => self.set_repeat(kind),
            A::ExpandRepeat => self.expand_repeat(),
            A::Boolean(op) => self.boolean(op, now),
            A::CompoundPath => self.compound(now),
            A::MakeSymbol => self.symbol_from_selection(now),
            A::MakePattern => self.pattern_from_selection(now),
            A::MakeMotif => self.motif_from_selection(now),
            A::MakeArrow => self.arrow_from_selection(now),
            A::TextOnPath => self.text_on_path(now),
            A::TextOffPath => self.text_off_path(now),
            A::ReleaseCompound => self.release_compound(),
            A::ClipMask => self.clip_mask(now),
            A::ReleaseClip => self.release_clip(),
            A::ExpandStroke => self.expand_stroke(),
            A::ReversePath | A::ClosePath => self.path_edit(act == A::ReversePath),
            A::FitContent(f) => self.fit_content(f),
            A::DropShadow | A::OuterGlow | A::ClearEffects => {
                let ids = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                self.edit("Efectos", |t| {
                    for id in ids {
                        if let Some(n) = t.doc.get_mut(id) {
                            match act {
                                A::DropShadow => n.effects.drop_shadow.on = !n.effects.drop_shadow.on,
                                A::OuterGlow => n.effects.outer_glow.on = !n.effects.outer_glow.on,
                                _ => n.effects = Effects::default(),
                            }
                        }
                    }
                });
            }
            A::NewLayer => self.edit("Nueva capa", |t| {
                let page = t.page;
                let id = t.doc.new_id();
                let n = t.pages().get(page).map(|p| p.layers.len() + 1).unwrap_or(1);
                let layer = Node::new(id, &format!("Capa {n}"), Kind::Group);
                if let Some(p) = t.pages_mut().get_mut(page) {
                    p.layers.push(layer);
                }
                t.layer = Some(id);
                t.sel = vec![id];
            }),
            A::NewPixelLayer => {
                if let Some(t) = self.tab_mut() {
                    t.snapshot("Nueva capa de píxeles");
                    t.sel.clear();
                }
                let page = self.tab().map(|t| t.page).unwrap_or(0);
                self.ensure_pixel_layer(page, true);
            }
            A::NewAdjustment(i) => {
                if let Some(adj) = Adj::all().get(i).cloned() {
                    self.edit("Capa de ajuste", |t| {
                        let page = t.page;
                        let id = t.doc.new_id();
                        let name = adj.name();
                        t.insert(page, Node::new(id, name, Kind::Adjust(adj)));
                    });
                    self.show_panel(crate::studio::P_ADJUST);
                }
            }
            A::DuplicateLayer => self.duplicate(0.0, 0.0, 1),
            A::DeleteLayer => self.delete_selection(),
            A::AddMask | A::MaskFromSelection => self.add_mask(act == A::MaskFromSelection, now),
            A::ApplyMask | A::DeleteMask => self.mask_done(act == A::ApplyMask),
            A::Rasterize => self.rasterize_selection(),
            A::MergeDown => self.merge_down(now),
            A::SelectInverse => {
                if let Some(t) = self.tab_mut() {
                    if let Some(s) = &mut t.psel {
                        s.invert();
                    }
                }
            }
            A::Feather => self.dialog = Some(Dialog::SelModify { kind: 0, amount: 4.0 }),
            A::Grow => self.dialog = Some(Dialog::SelModify { kind: 1, amount: 4.0 }),
            A::Shrink => self.dialog = Some(Dialog::SelModify { kind: 2, amount: 4.0 }),
            A::SelectAlpha => self.select_alpha(now),
            A::SelectSame(fill) => self.select_same(fill),
            A::Adjust(i) => self.open_adjust_dialog(i, now),
            A::AutoTone | A::AutoContrast | A::AutoColor | A::Desaturate | A::Equalize => {
                let label = match act {
                    A::AutoTone => "Tono automático",
                    A::AutoContrast => "Contraste automático",
                    A::AutoColor => "Color automático",
                    A::Desaturate => "Desaturar",
                    _ => "Ecualizar",
                };
                let kind = act.clone();
                self.pixel_op(label, now, &move |pm| match kind {
                    A::AutoTone => crate::raster::auto_levels(pm, false),
                    A::AutoContrast => crate::raster::auto_levels(pm, true),
                    A::AutoColor => {
                        crate::raster::auto_levels(pm, false);
                        crate::filters::apply_adj(pm, &Adj::Vibrance { vibrance: 15.0, saturation: 0.0 }, 1.0, None);
                    }
                    A::Desaturate => crate::raster::desaturate(pm),
                    _ => crate::raster::equalize(pm),
                });
            }
            A::Filter(k) => self.open_filter_dialog(k, now),
            A::LastFilter => {
                if let Some(f) = self.last_filter {
                    let (fg, bg) = (self.fg, self.bg);
                    self.pixel_op(f.name(), now, &move |pm| crate::filters::apply_filter(pm, f, fg, bg, None));
                }
            }
            A::ZoomIn | A::ZoomOut => {
                if let Some(t) = self.tab_mut() {
                    let z = if act == A::ZoomIn { t.zoom * 1.25 } else { t.zoom / 1.25 };
                    crate::canvas::set_zoom_center(t, z);
                }
            }
            A::FitPage => {
                if let Some(t) = self.tab_mut() {
                    let (r, p) = (t.view_rect, t.page);
                    crate::canvas::fit_page(t, r, p);
                }
            }
            A::FitSpread => {
                if let Some(t) = self.tab_mut() {
                    let (r, p) = (t.view_rect, t.page);
                    crate::canvas::fit_spread(t, r, p);
                }
            }
            A::ActualSize => {
                let ppp = ctx.pixels_per_point() as f64;
                if let Some(t) = self.tab_mut() {
                    let z = if t.doc.kind == DocKind::Pixel { t.doc.dpi / 72.0 / ppp } else { 1.0 };
                    crate::canvas::set_zoom_center(t, z);
                }
            }
            A::ToggleRulers => self.settings.rulers = !self.settings.rulers,
            A::ToggleGuides => self.settings.guides = !self.settings.guides,
            A::ToggleGrid => self.settings.grid = !self.settings.grid,
            A::ToggleSnap => {
                self.settings.snap = !self.settings.snap;
                self.settings.save();
            }
            A::AddToShapes(lib) => self.add_selection_to_library(lib, now),
            A::AddColorToSwatches(c) => self.add_color_to_swatches(c, now),
            A::SnapOpt(i) => {
                self.settings.snap_to.flip(i as usize);
                self.settings.snap = true;
                self.settings.save();
            }
            A::ToggleFrameEdges => self.settings.frame_edges = !self.settings.frame_edges,
            A::ToggleTools => {
                // The drawer: Layers shows or hides and the page is fitted, centred, to the room left.
                self.settings.left_open = !self.settings.left_open;
                if let Some(t) = self.tab_mut() {
                    t.need_fit = true;
                }
            }
            A::ToggleStudio => self.settings.right_open = !self.settings.right_open,
            A::TogglePanels => {
                // The drawer: both side panels go (or come back) together, and the page is fitted
                // to the room left.
                let show = !(self.settings.left_open || self.settings.right_open);
                self.settings.left_open = show;
                self.settings.right_open = show;
                if let Some(t) = self.tab_mut() {
                    t.need_fit = true;
                }
            }
            A::ToggleHideUi => {
                // Nothing keeps the keyboard: the one-key shortcuts go on working.
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
                self.hide_ui = !self.hide_ui;
                if let Some(t) = self.tab_mut() {
                    t.need_fit = true;
                }
                const HIDDEN: &str = "Interfaz oculta: pulsa Esc para mostrarla";
                if self.hide_ui {
                    self.flyout = None;
                    self.spring = None;
                    self.notify(HIDDEN, now);
                } else if self.notice.as_ref().is_some_and(|(text, _)| text == HIDDEN) {
                    // Back already: the hint has done its job.
                    self.notice = None;
                }
            }
            A::ToggleInfoBar => self.settings.info_bar = !self.settings.info_bar,
            A::ToggleToolsBar => self.settings.tools_bar = !self.settings.tools_bar,
            A::ToggleTooltips => {
                self.settings.tooltips = !self.settings.tooltips;
                self.settings.save();
            }
            A::ZoomTo(percent) => {
                let ppp = ctx.pixels_per_point() as f64;
                if let Some(t) = self.tab_mut() {
                    let actual = if t.doc.kind == DocKind::Pixel { t.doc.dpi / 72.0 / ppp } else { 1.0 };
                    crate::canvas::set_zoom_center(t, actual * percent as f64 / 100.0);
                }
            }
            A::Insert(k) => self.insert_object(k),
            A::SetPersona(p) => self.set_persona(p),
            A::CreateTable => self.arm_table(),
            A::InsertPack => {
                let k = self.pack.kind;
                self.pack_insert(k);
            }
            A::ToggleMode(p) => {
                let mut v = self.settings.visible_modes();
                if v.contains(&p) {
                    if v.len() > 1 {
                        v.retain(|x| *x != p);
                    }
                } else {
                    v.push(p);
                }
                self.settings.modes = v;
                let shown = self.settings.visible_modes();
                if !shown.contains(&self.persona) {
                    self.set_persona(shown[0]);
                }
                self.settings.save();
            }
            A::ManageModes => self.modes_open = true,
            A::SetViewMode(m) => {
                self.view_mode = m;
                for t in &mut self.docs {
                    t.canvas.key = None;
                }
            }
            A::ToggleViewMode(m) => {
                self.view_mode = if self.view_mode == m { crate::app::ViewMode::Vector } else { m };
                for t in &mut self.docs {
                    t.canvas.key = None;
                }
            }
            A::Appearance(d) => self.settings.dark = d,
            A::Fullscreen => {
                let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
            }
            A::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            A::ActivateDoc(i) => {
                if i < self.docs.len() {
                    self.active = i;
                }
            }
        }
        if self.screenshot.is_none() {
            self.settings.save();
        }
    }
}
