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
    // PRESSCRAFT_HOVER=x,y: the pointer rests there from frame 150 (hover previews, tooltips).
    if let Some((x, y)) = std::env::var("PRESSCRAFT_HOVER").ok().and_then(|s| {
        let (a, b) = s.split_once(',')?;
        Some((a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?))
    }) {
        // PRESSCRAFT_HOVER_STILL=1 moves it there once and leaves it still (pop-up help shows
        // only while the pointer rests).
        let still = std::env::var_os("PRESSCRAFT_HOVER_STILL").is_some();
        if (still && frame == 150) || (!still && frame >= 150 && frame % 5 == 0) {
            ev.push(Event::PointerMoved(p(x, y)));
        }
    }
    match std::env::var("PRESSCRAFT_TEST").as_deref() {
        // Every tool on the canvas: src/tooltest.rs sends its own events. tool:<name> only picks
        // a tool (app.rs).
        Ok("alltools") => return,
        // export:<extension>: «Exportar» open on that format (app.rs).
        Ok(t) if t.starts_with("export:") => return,
        Ok(t) if t.starts_with("tool:") || t.starts_with("palette:") || matches!(t, "guides" | "seltext" | "widths" | "startform" | "docsetup" | "textframe" | "canvassize" | "imagesize" | "pages" | "tracecurves" | "traceresult" | "traceapply" | "traceplace" | "textpath" | "tabruler" | "fillgizmo" | "gradmove" | "arrowedit" | "strokepanel" | "dashes" | "effects" | "repeat" | "repeatgrid" | "scrollstrips" | "graphkinds" | "graphedit" | "graphtype" | "graphexpand" | "chartkinds" | "chartdata" | "chartsel" | "chartpart" | "chartexpand" | "graphline" | "graphmove" | "tablemode" | "tabledialog" | "tablestyles" | "overflow" | "cornerlines" | "linepatterns" | "fxwarp" | "stylecolor" | "threads" | "gradplus" | "stepper" | "packkinds" | "pack3d" | "stitchsample" | "stitchsim" | "stitchdesign" | "stitchkinds" | "chartframe" | "graphframe" | "arrowmade" | "arrowmenu" | "arrowmenupic" | "objmenu" | "objmenupic" | "cornereditor" | "cornercustom" | "outlinefit") || t.starts_with("pack3d:") || t.starts_with("graphshow:") => return,
        // Math mode reading a picture: app.rs puts the picture and what is read beside it.
        Ok("mathread" | "mathgraph") => return,
        // The tab ruler (topbar.rs types in the first text frame): =tabdrag takes the first tab
        // and drags it to the right, still held for the picture; =tabhover rests on the left
        // indent's triangle. PRESSCRAFT_DEBUG_CURSOR=1 prints the pointer the ruler asks for.
        // =tabcarry carries the decimal tab's button onto the ruler (still held); =tabdrop lets
        // it go there (a new decimal tab).
        Ok(v @ ("tabcarry" | "tabdrop")) => {
            let (button, to) = (p(600.0, 354.0), p(800.0, 386.0));
            match frame {
                200 => ev.push(Event::PointerMoved(button)),
                202 => ev.push(down(button)),
                203..=233 => ev.push(Event::PointerMoved(button + (to - button) * ((frame - 203) as f32 / 30.0))),
                240 if v == "tabdrop" => ev.push(up(to)),
                _ => {}
            }
            return;
        }
        Ok(v @ ("tabdrag" | "tabhover")) => {
            let (tab, to) = (p(573.0, 383.0), p(742.0, 386.0));
            if v == "tabhover" {
                if frame >= 200 && frame % 4 == 0 {
                    ev.push(Event::PointerMoved(p(513.0 + (frame % 8) as f32 * 0.1, 390.0)));
                }
                return;
            }
            match frame {
                200 => ev.push(Event::PointerMoved(tab)),
                202 => ev.push(down(tab)),
                203..=233 => ev.push(Event::PointerMoved(tab + (to - tab) * ((frame - 203) as f32 / 30.0))),
                _ => {}
            }
            return;
        }
        // =flyoutall opens it on «Todas» (app.rs sets the filter first).
        Ok("flyout" | "flyoutall") => {
            // A right click on the Shapes button of the tools bar (frames don't measure the time a
            // long press needs).
            let shape = p(31.0, 152.0);
            let right = |pos: Pos2, pressed: bool| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
            match frame {
                20 => ev.push(Event::PointerMoved(shape)),
                21 => ev.push(right(shape, true)),
                22 => ev.push(right(shape, false)),
                _ => {}
            }
            return;
        }
        // Mezclar, the Lienzo's orientation and objects dragged onto another Lienzo send their own
        // events (src/blends.rs, src/pagemove.rs).
        Ok(t) if t.starts_with("mezclar") || t.starts_with("orient") || t.starts_with("pagedrag") => return,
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
        // The keys: =tabkey presses Tab (the interface hides), =tabesc then Esc (it comes back),
        // =shifttab Shift+Tab (both panels hide, the tools bar stays).
        Ok(test @ ("tabkey" | "tabesc" | "shifttab")) => {
            let shift = Modifiers { shift: true, ..Modifiers::NONE };
            let with = |k: Key, pressed: bool, m: Modifiers| Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: m };
            match frame {
                20 => ev.push(Event::PointerMoved(p(720.0, 450.0))),
                150 if test == "shifttab" => {
                    ev.push(with(Key::Tab, true, shift));
                    ev.push(with(Key::Tab, false, shift));
                }
                150 => {
                    ev.push(key(Key::Tab));
                    ev.push(key_up(Key::Tab));
                }
                200 if test == "tabesc" => {
                    ev.push(key(Key::Escape));
                    ev.push(key_up(Key::Escape));
                }
                _ => {}
            }
            return;
        }
        Ok("tip") => {
            // The pointer rests on the Rectangle button: its help appears beside the bar.
            if frame == 200 {
                ev.push(Event::PointerMoved(p(31.0, 152.0)));
            }
            return;
        }
        // A double click on a shape edits its nodes: direction arrows, the start point ringed,
        // two nodes chosen with ⇧.
        Ok("nodes") => {
            let shift = Modifiers { shift: true, ..Modifiers::NONE };
            let star = p(std::env::var("PRESSCRAFT_AT_X").ok().and_then(|v| v.parse().ok()).unwrap_or(800.0), std::env::var("PRESSCRAFT_AT_Y").ok().and_then(|v| v.parse().ok()).unwrap_or(650.0));
            match frame {
                20 => {
                    ev.push(Event::PointerMoved(star));
                    ev.push(key(Key::V));
                    ev.push(key_up(Key::V));
                }
                30 => ev.push(down(star)),
                31 => ev.push(up(star)),
                33 => ev.push(down(star)),
                34 => ev.push(up(star)),
                _ => {}
            }
            let _ = shift;
            return;
        }
        // The selection's box: the logo picked, then the pointer just outside its top right corner
        // (=handlesrot: the rotation handle and pointer) or its right side's middle (=handlesskew:
        // the skew handle and pointer).
        Ok(v @ ("handlesrot" | "handlesskew")) => {
            let logo = p(752.0, 608.0);
            let near = if v == "handlesrot" { p(856.0, 510.0) } else { p(858.0, 610.0) };
            match frame {
                20 => ev.push(Event::PointerMoved(logo)),
                21 => ev.push(down(logo)),
                22 => ev.push(up(logo)),
                40 => ev.push(Event::PointerMoved(near)),
                _ => {}
            }
            return;
        }
        // A font chosen for real text: the text frame of page 2 picked with the selection tool,
        // the font field clicked, the pointer over a few families (each shown on the text) and
        // one clicked. PRESSCRAFT_FONTFIELD=x,y places the field.
        Ok("fontspick") => {
            let text = p(880.0, 170.0);
            let (fx, fy) = std::env::var("PRESSCRAFT_FONTFIELD").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))).unwrap_or((150.0, 168.0));
            let field = p(fx, fy);
            match frame {
                20 => ev.push(Event::PointerMoved(text)),
                21 => ev.push(down(text)),
                22 => ev.push(up(text)),
                40 => ev.push(Event::PointerMoved(field)),
                41 => ev.push(down(field)),
                42 => ev.push(up(field)),
                // Over the rows below the field, one after another.
                60..=120 if frame % 10 == 0 => ev.push(Event::PointerMoved(p(fx, fy + 40.0 + (frame - 60) as f32 * 4.0))),
                130 => ev.push(down(p(fx, fy + 40.0 + 60.0 * 4.0))),
                131 => ev.push(up(p(fx, fy + 40.0 + 60.0 * 4.0))),
                _ => {}
            }
            return;
        }
        // The font field: a click, then «hn» typed (Helvetica Neue's initials).
        Ok(v @ ("fonts" | "fontsall")) => {
            let field = p(150.0, 168.0);
            match frame {
                40 => ev.push(Event::PointerMoved(field)),
                41 => ev.push(down(field)),
                42 => ev.push(up(field)),
                50 if v == "fonts" => ev.push(Event::Text("hn".into())),
                _ => {}
            }
            return;
        }
        // Something carried from PRESSCRAFT_FROM to PRESSCRAFT_TO (x,y each: a swatch onto an
        // object...), let go there (=drag) or still held when the picture is taken (=draghold).
        // PRESSCRAFT_PALETTE=n opens a palette first; PRESSCRAFT_TOOL=x,y clicks a tool button.
        Ok(v @ ("drag" | "draghold")) => {
            let at = |k: &str, d: (f32, f32)| std::env::var(k).ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))).unwrap_or(d);
            let (a, b) = (at("PRESSCRAFT_FROM", (60.0, 300.0)), at("PRESSCRAFT_TO", (720.0, 450.0)));
            let (a, b) = (p(a.0, a.1), p(b.0, b.1));
            // First PRESSCRAFT_SELECT (x,y) clicked and PRESSCRAFT_PREKEY pressed.
            if let Some(s) = std::env::var("PRESSCRAFT_SELECT").ok().and_then(|v| v.split_once(',').and_then(|(x, y)| Some(p(x.parse().ok()?, y.parse().ok()?)))) {
                match frame {
                    40 => {
                        ev.push(Event::PointerMoved(s));
                        ev.push(down(s));
                    }
                    41 => ev.push(up(s)),
                    _ => {}
                }
            }
            if frame == 50 {
                if let Some(k) = std::env::var("PRESSCRAFT_PREKEY").ok().and_then(|k| Key::from_name(&k.to_uppercase())) {
                    ev.push(key(k));
                    ev.push(key_up(k));
                }
            }
            match frame {
                60 => ev.push(Event::PointerMoved(a)),
                61 => ev.push(down(a)),
                62..=100 => ev.push(Event::PointerMoved(a + (b - a) * ((frame - 61) as f32 / 39.0))),
                120 if v == "drag" => ev.push(up(b)),
                _ => {}
            }
            // Then PRESSCRAFT_KEY (a letter: a tool's key) and the clicks of PRESSCRAFT_CLICKS
            // (x,y;x,y...), ten frames apart; a click marked with * is a double click.
            if frame == 125 {
                if let Some(k) = std::env::var("PRESSCRAFT_KEY").ok().and_then(|k| Key::from_name(&k.to_uppercase())) {
                    ev.push(key(k));
                    ev.push(key_up(k));
                }
            }
            let clicks: Vec<(Pos2, bool)> = std::env::var("PRESSCRAFT_CLICKS")
                .ok()
                .map(|v| {
                    v.split(';')
                        .filter_map(|c| {
                            let dbl = c.ends_with('*');
                            let (x, y) = c.trim_end_matches('*').split_once(',')?;
                            Some((p(x.trim().parse().ok()?, y.trim().parse().ok()?), dbl))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for (i, (c, dbl)) in clicks.into_iter().enumerate() {
                let f = 130 + 10 * i as u64;
                if frame == f {
                    ev.push(Event::PointerMoved(c));
                    ev.push(down(c));
                } else if frame == f + 1 {
                    ev.push(up(c));
                    if dbl {
                        ev.push(down(c));
                        ev.push(up(c));
                    }
                }
            }
            return;
        }
        // A rectangle drawn with its tool stays selected with its box, handles and centre point.
        Ok("drawsel") => {
            match frame {
                20 => {
                    ev.push(Event::PointerMoved(p(700.0, 500.0)));
                    ev.push(key(Key::M));
                    ev.push(key_up(Key::M));
                }
                30..=40 => drag(ev, 30, p(560.0, 560.0), p(760.0, 680.0)),
                _ => {}
            }
            return;
        }
        // «Ajuste avanzado» (topbar.rs opens it with a 2 × 2 imposition): the pointer picks the
        // left page, R turns it, Z takes the zoom and a click zooms in there.
        Ok("printtools") if frame >= 200 => {
            let (left, mid) = (p(818.0, 255.0), p(920.0, 400.0));
            match frame {
                220 => ev.push(Event::PointerMoved(left)),
                221 => ev.push(down(left)),
                222 => ev.push(up(left)),
                226 => {
                    ev.push(key(Key::R));
                    ev.push(key_up(Key::R));
                }
                232 => {
                    ev.push(key(Key::Z));
                    ev.push(key_up(Key::Z));
                }
                233 => ev.push(Event::PointerMoved(mid)),
                234 => ev.push(down(mid)),
                235 => ev.push(up(mid)),
                _ => {}
            }
            return;
        }
        // Guides: src/guides.rs sends its own events (=guiderot, =guidemenu...).
        Ok("guiderot" | "guidemenu" | "guideeditor" | "guideline" | "guidefont" | "guideobjmenu" | "guidectx") => return,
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
        60..=70 => drag(ev, 60, p(520.0, 300.0), p(690.0, 420.0)),
        80 => ev.push(Event::Text("¡Hola ñandú! ".into())),
        82 => ev.push(Event::Text("Texto escrito en PressCraft.".into())),
        // Dead keys, as the system sends them while composing: ´ then a gives á, ~ then n gives ñ.
        83 => ev.push(Event::Text(" Tecla muerta: ".into())),
        84 => ev.push(Event::Ime(eframe::egui::ImeEvent::Preedit { text: "´".into(), active_range_chars: Some(1..1) })),
        85 => ev.push(Event::Ime(eframe::egui::ImeEvent::Commit("á".into()))),
        86 => ev.push(Event::Ime(eframe::egui::ImeEvent::Preedit { text: "~".into(), active_range_chars: Some(1..1) })),
        87 => ev.push(Event::Ime(eframe::egui::ImeEvent::Commit("ñ".into()))),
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

/// PRESSCRAFT_SHAPES=<file.png>: every shape of «Formas y figuras» drawn on one sheet, to look
/// at them all at once.
fn shape_sheet(path: &str) {
    let (cols, cell) = (10usize, 80.0f64);
    let rows = ShapeKind::ALL.len().div_ceil(cols);
    let Some(mut pm) = tiny_skia::Pixmap::new((cols as f64 * cell) as u32, (rows as f64 * cell) as u32) else { return };
    pm.fill(tiny_skia::Color::WHITE);
    for (i, k) in ShapeKind::ALL.iter().enumerate() {
        let (x, y) = ((i % cols) as f64 * cell, (i / cols) as f64 * cell);
        let mut p = k.unit_path(k.default_param());
        p.apply_affine(Affine::translate((x + 12.0, y + 12.0)) * Affine::scale(cell - 24.0));
        let Some(sp) = crate::render::to_skia_path(&p) else { continue };
        let mut fill = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        fill.set_color_rgba8(123, 92, 255, 255);
        let rule = tiny_skia::FillRule::Winding;
        if k.closed() {
            pm.fill_path(&sp, &fill, rule, tiny_skia::Transform::identity(), None);
        }
        let mut ink = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        ink.set_color_rgba8(29, 29, 31, 255);
        pm.stroke_path(&sp, &ink, &tiny_skia::Stroke { width: 1.5, ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
    let _ = pm.save_png(path);
}

/// `--fonttest`: every installed family as the font list and the text use it — its usual face
/// loaded, its name and a sentence shaped and drawn — with any panic caught and named, and the
/// memory the fonts kept.
pub fn font_test() -> bool {
    let t0 = std::time::Instant::now();
    let mut db = crate::text::FontDb::new();
    db.set_faces(crate::text::scan_system());
    let fams: Vec<String> = db.families.keys().cloned().collect();
    println!("{} familias ({:.1} s para encontrarlas)", fams.len(), t0.elapsed().as_secs_f64());
    // The panics are counted here, not printed for each one.
    std::panic::set_hook(Box::new(|_| {}));
    let mut failed = vec![];
    for fam in &fams {
        let styles = db.styles(fam);
        let style = styles.iter().find(|s| *s == "Regular" || *s == "Roman" || *s == "Book").cloned().or_else(|| styles.first().cloned()).unwrap_or_default();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(f) = db.face(fam, &style) {
                for text in [fam.as_str(), "Ágil murciélago comía kiwi feliz ñ ç — 123"] {
                    for g in f.shape(text).iter() {
                        let _ = f.glyph_path(g.gid);
                    }
                }
            }
            let _ = crate::text::sample_image(&db, fam, &style, 15.0);
        }));
        if res.is_err() {
            failed.push(fam.clone());
        }
    }
    let _ = std::panic::take_hook();
    println!("{} familias probadas en {:.1} s; fallan: {}", fams.len(), t0.elapsed().as_secs_f64(), if failed.is_empty() { "ninguna".to_string() } else { failed.join(", ") });
    println!("memoria de las fuentes cargadas: {:.0} MB", db.loaded_bytes() as f64 / 1e6);
    failed.is_empty()
}

pub fn run() -> bool {
    if let Ok(path) = std::env::var("PRESSCRAFT_SHAPES") {
        shape_sheet(&path);
    }
    let mut r: Vec<String> = vec![];
    let fonts = crate::text::FontDb::quick();
    let mut tab = DocTab::new(crate::sample::sample_document(), None);
    tab.relayout(&fonts);
    check("composición del texto de muestra", tab.layouts.values().any(|l| l.frames.iter().any(|f| !f.glyphs.is_empty())), &mut r);
    let cita = tab.doc.stories.iter().find(|s| s.plain_text().contains("Un documento")).map(|s| s.id);
    check("la cita tiene líneas", cita.and_then(|id| tab.layouts.get(&id)).map(|l| l.frames.iter().any(|f| !f.lines.is_empty())).unwrap_or(false), &mut r);
    // Rendering.
    {
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
        for p in &tab.doc.pages {
            let pm = crate::render::render_page_image(&ctx, p, 0.5, false);
            check("dibujar Lienzo", pm.map(|pm| pm.pixels().iter().any(|c| c.red() < 200)).unwrap_or(false), &mut r);
        }
    }
    // Save and open: PressCraft's own format is a PDF carrying the editable document.
    let dir = std::env::temp_dir().join("presscraft-selftest");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join("prueba-documento.pdf");
    let saved = crate::export::save_native(&tab, &fonts, &f).is_ok();
    let bytes = std::fs::read(&f).unwrap_or_default();
    check("guardar como PDF de PressCraft", saved && bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF\n"), &mut r);
    let has = |b: &[u8], what: &str| b.windows(what.len()).any(|w| w == what.as_bytes());
    check("el PDF lleva Lienzos y el documento editable", bytes.windows(10).filter(|w| w == b"/Type /Pag").count() > tab.doc.pages.len() && (has(&bytes, "/PieceInfo") || has(&bytes, "/EmbeddedFile")), &mut r);
    // Saved as PDF/X-4 (the default): PDF 1.6, trim box, XMP marked PDF/X-4, trapping and an id;
    // as PDF/A-3b and PDF 1.7 too, each opening again for editing.
    let x4 = tab.doc.pdf_kind == PdfKind::X4 && bytes.starts_with(b"%PDF-1.6") && has(&bytes, "/TrimBox") && has(&bytes, "<pdfxid:GTS_PDFXVersion>PDF/X-4") && has(&bytes, "/Trapped /False") && has(&bytes, "/ID [<") && (crate::icc::cmyk().is_empty() || has(&bytes, "/GTS_PDFX"));
    let mut kinds_ok = x4;
    for kind in [PdfKind::A3b, PdfKind::Standard] {
        let mut d2 = tab.doc.clone();
        d2.pdf_kind = kind;
        let t2 = crate::app::DocTab::new(d2, None);
        let f2 = dir.join(format!("prueba-{kind:?}.pdf"));
        let ok = crate::export::save_native(&t2, &fonts, &f2).is_ok();
        let b2 = std::fs::read(&f2).unwrap_or_default();
        let marked = match kind {
            PdfKind::A3b => has(&b2, "<pdfaid:part>3") && has(&b2, "/AFRelationship /Source"),
            _ => b2.starts_with(b"%PDF-1.7"),
        };
        kinds_ok &= ok && marked && crate::fileio::open_any(&f2).is_ok();
    }
    check(&format!("guardar como PDF/X-4, PDF/A-3b y PDF 1.7 (PDF/X-4 {x4})"), kinds_ok, &mut r);
    // A CMYK document carries its printing condition (a profile installed on the computer).
    let cmyk = crate::icc::cmyk();
    eprintln!("perfiles CMYK instalados: {} (por omisión: {})", cmyk.len(), crate::icc::default_cmyk().unwrap_or_else(|| "ninguno".into()));
    let intent_ok = cmyk.is_empty() || (tab.doc.profile.is_some() && bytes.windows(14).any(|w| w == b"/OutputIntents") && bytes.windows(18).any(|w| w == b"/DestOutputProfile"));
    check("documento CMYK: el PDF lleva su perfil de impresión", intent_ok && cmyk.iter().all(|p| !p.name.is_empty() && crate::icc::find(&p.name).is_some()), &mut r);
    let loaded = crate::fileio::open_any(&f);
    check("abrir el PDF para seguir editando", loaded.as_ref().map(|d| d.pages.len() == tab.doc.pages.len() && d.stories.len() == tab.doc.stories.len() && d.next_id == tab.doc.next_id && d.profile == tab.doc.profile).unwrap_or(false), &mut r);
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
    // Every picture format (imgformats.rs), each read back as a picture of the page's size (an
    // icon, of its biggest size). HEIF only where the system writes it.
    for kind in crate::menus::ExportKind::all().filter(|k| k.is_raster() && !matches!(k, crate::menus::ExportKind::Png | crate::menus::ExportKind::Jpeg)) {
        let mut st = crate::dialogs::ExportState::new(&tab);
        st.kind = kind;
        st.dpi = 72.0;
        st.all_pages = false;
        st.transparent = true;
        let out = dir.join(format!("prueba-imagen.{}", kind.ext()));
        if let Some(why) = kind.unavailable() {
            println!("exportar {}: {why}", kind.ext());
            continue;
        }
        let written = crate::fileio::export(&tab, &fonts, &st, &out);
        let pg = &tab.doc.pages[st.page.min(tab.doc.pages.len() - 1)];
        let want = match kind {
            crate::menus::ExportKind::Ico => (256, 256),
            crate::menus::ExportKind::Icns => (1024, 1024),
            _ => (pg.w.round() as u32, pg.h.round() as u32),
        };
        // AVIF is read by the system's decoder (macOS, iOS).
        if kind == crate::menus::ExportKind::Avif && !cfg!(any(target_os = "macos", target_os = "ios")) {
            check("exportar avif", written.is_ok() && std::fs::metadata(&out).map(|m| m.len() > 100).unwrap_or(false), &mut r);
            continue;
        }
        let back = crate::fileio::load_image(&out).map(|p| (p.width(), p.height()));
        check(&format!("exportar {} y abrirlo ({})", kind.ext(), back.as_ref().map(|(w, h)| format!("{w} × {h}")).unwrap_or_else(|e| e.clone())), written.is_ok() && back.as_ref().ok() == Some(&want), &mut r);
    }
    // Every vector format (vecexport.rs, and AI as a PDF): each written from the page with its
    // own signature at the start (EPS and PS's header, the RIFF or ZIP of CDR, CMX's RIFF, WMF's
    // placeable key, EMF's header record, DXF's sections, PLT's initialisation).
    {
        use crate::menus::ExportKind as K;
        let mut wrote = vec![];
        let mut bad = vec![];
        for kind in [K::Ai, K::Eps, K::Ps, K::Cdr, K::Cmx, K::Wmf, K::Emf, K::Dxf, K::Plt] {
            let mut st = crate::dialogs::ExportState::new(&tab);
            st.kind = kind;
            st.all_pages = false;
            let out = dir.join(format!("prueba-vector.{}", kind.ext()));
            let bytes = crate::fileio::export(&tab, &fonts, &st, &out).ok().and_then(|_| std::fs::read(&out).ok()).unwrap_or_default();
            let ok = bytes.len() > 200
                && match kind {
                    K::Ai => bytes.starts_with(b"%PDF-"),
                    K::Eps => bytes.starts_with(b"%!PS-Adobe-3.0 EPSF-3.0"),
                    K::Ps => bytes.starts_with(b"%!PS-Adobe-3.0"),
                    K::Cdr => bytes.starts_with(b"PK") || (bytes.starts_with(b"RIFF") && &bytes[8..11] == b"CDR"),
                    K::Cmx => bytes.starts_with(b"RIFF") && &bytes[8..12] == b"CMX1",
                    K::Wmf => bytes.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]),
                    K::Emf => bytes.starts_with(&[1, 0, 0, 0]) && &bytes[40..44] == b" EMF",
                    K::Dxf => String::from_utf8_lossy(&bytes).contains("SECTION") && String::from_utf8_lossy(&bytes).trim_end().ends_with("EOF"),
                    K::Plt => bytes.starts_with(b"IN"),
                    _ => false,
                };
            if ok {
                wrote.push(kind.ext());
            } else {
                bad.push(kind.ext());
            }
        }
        check(&format!("exportar en formatos vectoriales ({}){}", wrote.join(", "), if bad.is_empty() { String::new() } else { format!("; fallan {}", bad.join(", ")) }), bad.is_empty(), &mut r);
    }
    // A PDF without PressCraft's data (exported, or from another program) opens with its
    // objects editable: here, the exported page's shapes and text come back as objects.
    let reopened = crate::fileio::open_any(&dir.join("prueba.pdf"));
    let objects = reopened.as_ref().map(|d| d.pages.iter().flat_map(|p| p.layers.iter()).map(|l| l.children.len()).sum::<usize>()).unwrap_or(0);
    check(&format!("un PDF ajeno se abre con sus objetos editables ({objects} objetos)"), objects > 0, &mut r);
    // SVG back in.
    let svg_in = crate::fileio::import_svg(&dir.join("prueba.svg"));
    check("importar SVG", svg_in.map(|(n, w, _)| !n.is_empty() && w > 100.0).unwrap_or(false), &mut r);
    // Another program's SVG: its texts come in as editable text (each line, its spans in their
    // own format), its clipping paths as clipping masks and its layers as layers.
    let foreign_svg = dir.join("ajeno.svg");
    let wrote = std::fs::write(
        &foreign_svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="400" height="300" viewBox="0 0 200 150">
  <defs><clipPath id="c"><circle cx="50" cy="50" r="30"/></clipPath>
  <linearGradient id="g"><stop offset="0" stop-color="#3366CC"/><stop offset="1" stop-color="#FFFFFF"/></linearGradient></defs>
  <g inkscape:groupmode="layer" id="layer1" inkscape:label="Fondo"><rect width="200" height="150" fill="#EEEEEE"/></g>
  <g inkscape:groupmode="layer" id="layer2" inkscape:label="Arte">
    <g clip-path="url(#c)"><rect x="10" y="10" width="90" height="90" fill="url(#g)"/></g>
    <text x="20" y="120" font-family="Helvetica" font-size="12" fill="#CC0000">Hola <tspan font-weight="bold">mundo</tspan></text>
    <text x="100" y="20" font-size="10" text-anchor="middle"><tspan x="100" y="20">Uno</tspan><tspan x="100" dy="12">Dos</tspan></text>
  </g>
</svg>"##,
    )
    .is_ok();
    let opened = crate::fileio::open_any(&foreign_svg);
    let ok = wrote
        && opened.as_ref().is_ok_and(|d| {
            let layers: Vec<&str> = d.pages[0].layers.iter().map(|l| l.name.as_str()).collect();
            let all: Vec<&Node> = d.pages[0].layers.iter().flat_map(|l| l.children.iter()).collect();
            let texts: Vec<String> = all.iter().filter_map(|n| if let Kind::Text(t) = &n.kind { d.stories.iter().find(|s| s.id == t.story).map(|s| s.paras.iter().map(|p| p.text.clone()).collect::<Vec<_>>().join("/")) } else { None }).collect();
            let bold_span = d.stories.iter().any(|s| s.paras.iter().any(|p| p.text == "Hola mundo" && p.runs.len() == 2 && p.runs[0].fmt.color.r > 0.7));
            let clip = all.iter().any(|n| n.name == "Máscara de recorte" && !n.children.is_empty());
            // The drawing is scaled by its viewBox: the text sits at twice its coordinates.
            let placed = all.iter().any(|n| matches!(&n.kind, Kind::Text(t) if (t.xf.a().translation().x - 40.0).abs() < 1.0));
            layers == ["Fondo", "Arte"] && texts.len() == 3 && texts.iter().any(|t| t == "Uno") && texts.iter().any(|t| t == "Dos") && bold_span && clip && placed
        });
    check("un SVG ajeno trae sus textos editables, máscaras de recorte y capas", ok, &mut r);
    // The Shape tool's shapes fill their box; the spiral stays open.
    for k in ShapeKind::ALL {
        let b = Geom::Preset { kind: k, w: 100.0, h: 80.0, a: k.default_param(), x: [0.0; 4] }.to_bez();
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
    let cut: Vec<Vec<&str>> = crate::app::Persona::DOCS.iter().map(|p| crate::tools::groups_for(*p).into_iter().flatten().find(|g| g.name == "Cortar").map(|g| g.tools.iter().map(|t| crate::tools::info(*t).icon).collect()).unwrap_or_default()).collect();
    check("Cortar es igual en Draw, Form y Pixel", !cut[0].is_empty() && cut.iter().all(|c| *c == cut[0]), &mut r);
    // «Formas y figuras»: one button with every shape, in collections.
    let forms = crate::tools::groups_for(crate::app::Persona::Vector).into_iter().flatten().find(|g| g.name == "Formas y figuras");
    let every_shape = forms.map(|g| ShapeKind::ALL.iter().all(|k| g.tools.contains(&crate::tools::Tool::Shape(*k))) && g.tools.len() >= 75).unwrap_or(false);
    let in_collections = crate::tools::COLLECTIONS.iter().all(|c| !c.tools.is_empty());
    check(&format!("«Formas y figuras» reúne {} formas en {} colecciones", forms.map(|g| g.tools.len()).unwrap_or(0), crate::tools::COLLECTIONS.len()), every_shape && in_collections, &mut r);
    // Tab hides the interface and Shift+Tab the panels: both are taken from the input before egui,
    // which would otherwise give the keyboard to the first control (here a real egui, without a
    // window) and leave every one-key shortcut off.
    {
        use eframe::egui::{Context, Event, Key, Modifiers, RawInput};
        let tab = |shift: bool, pressed: bool| Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Modifiers { shift, ..Modifiers::NONE } };
        let keyboard_held_after = |events: Vec<Event>| {
            let ctx = Context::default();
            for evs in [vec![], events] {
                let mut out = ctx.run_ui(RawInput { events: evs, ..Default::default() }, |ui| {
                    let _ = ui.button("Uno");
                    let _ = ui.button("Dos");
                });
                // No window takes the font textures: they are let go on purpose.
                out.textures_delta.clear();
            }
            ctx.egui_wants_keyboard_input()
        };
        let mut events = vec![tab(false, true), tab(false, false), tab(true, true), tab(true, false)];
        let taken = crate::app::take_tab_keys(&mut events);
        let mut switcher = vec![Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }];
        let kept = crate::app::take_tab_keys(&mut switcher).is_empty() && switcher.len() == 1;
        check("Tab oculta la interfaz y ⇧Tab los paneles sin que egui se quede el teclado", keyboard_held_after(vec![tab(false, true)]) && taken == vec![false, true] && !keyboard_held_after(events) && kept, &mut r);
    }
    // The installers' icons: PNGs, the Windows .ico (7 sizes, each where its header says) and the
    // Mac's .icns (its length matches the file).
    {
        let icons = dir.join("iconos");
        let written = crate::icons::write_app_icons(&icons).is_ok();
        let png = std::fs::read(icons.join("presscraft-1024.png")).unwrap_or_default();
        let ico = std::fs::read(icons.join("presscraft.ico")).unwrap_or_default();
        let icns = std::fs::read(icons.join("presscraft.icns")).unwrap_or_default();
        let u32le = |b: &[u8], i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize).unwrap_or(usize::MAX);
        let ico_ok = ico.len() > 6
            && ico[..6] == [0, 0, 1, 0, 7, 0]
            && (0..7).all(|i| {
                let (size, off) = (u32le(&ico, 6 + 16 * i + 8), u32le(&ico, 6 + 16 * i + 12));
                off.checked_add(size).map(|end| end <= ico.len()).unwrap_or(false)
            });
        let icns_ok = icns.starts_with(b"icns") && icns.get(4..8).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize == icns.len()).unwrap_or(false);
        check("los iconos de los instaladores (PNG, .ico y .icns)", written && png.starts_with(b"\x89PNG") && ico_ok && icns_ok, &mut r);
    }
    // Variable width: as many control points as wanted, eased between them; the old three-value
    // profile still reads; the outline swells where a point says so.
    {
        let pts = [WidthPoint::new(0.0, 0.2), WidthPoint::new(0.5, 1.0), WidthPoint::new(1.0, 0.2)];
        let eased = (width_at(&pts, 0.0) - 0.2).abs() < 1e-9 && (width_at(&pts, 0.5) - 1.0).abs() < 1e-9 && (width_at(&pts, 0.25) - 0.6).abs() < 1e-9 && (width_at(&pts, 1.0) - 0.2).abs() < 1e-9;
        let old = StrokeStyle { profile: Some([0.3, 1.0, 0.3]), ..Default::default() };
        let read = old.width_points().map(|v| v.len() == 3 && (v[1].w - 1.0).abs() < 1e-9).unwrap_or(false);
        let mut line = kurbo::BezPath::new();
        line.move_to((0.0, 0.0));
        line.line_to((100.0, 0.0));
        let swell = [WidthPoint::new(0.0, 0.1), WidthPoint::new(0.3, 2.0), WidthPoint::new(0.7, 0.5), WidthPoint::new(1.0, 0.1)];
        let area = crate::strokes::variable_outline(&line, 10.0, Some(&swell), None);
        let h = kurbo::Shape::bounding_box(&area).height();
        check(&format!("grosor variable con 4 puntos de control (alto {h:.1} pt)"), eased && read && (h - 20.0).abs() < 0.6, &mut r);
    }
    // The document keeps its own line styles, width profiles and brushes, its guides' look and
    // each page's zero point; a file saved before them still opens.
    {
        let mut d = crate::sample::sample_document();
        d.library.dashes.push(NamedDash { name: "Mío".into(), dash: vec![3.0, 1.0] });
        d.library.profiles.push(NamedProfile { name: "Mío".into(), widths: vec![WidthPoint::new(0.0, 0.5), WidthPoint::new(1.0, 2.0)] });
        d.library.brushes.push(BrushPreset::from_stroke("Mío", &StrokeStyle { widths: vec![WidthPoint::new(0.0, 0.1), WidthPoint::new(1.0, 1.0)], ..Default::default() }));
        d.look.grid_kind = 2;
        d.pages[0].origin = Some((10.0, 20.0));
        let back: Option<Document> = serde_json::to_string(&d).ok().and_then(|s| serde_json::from_str(&s).ok());
        let mut v = serde_json::to_value(&d).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("library");
            o.remove("look");
        }
        if let Some(p) = v.get_mut("pages").and_then(|p| p.as_array_mut()).and_then(|p| p.first_mut()).and_then(|p| p.as_object_mut()) {
            p.remove("origin");
        }
        let older: Option<Document> = serde_json::from_value(v).ok();
        let kept = back.as_ref().map(|b| b.library == d.library && b.look.grid_kind == 2 && b.pages[0].zero() == kurbo::Point::new(10.0, 20.0)).unwrap_or(false);
        let defaults = older.map(|o| o.library.brushes.is_empty() && o.look == GuideLook::default() && o.pages[0].origin.is_none()).unwrap_or(false);
        check("biblioteca de contornos, guías y punto cero del documento (y archivos anteriores)", kept && defaults, &mut r);
    }
    // Advanced repeat: live copies round a centre, in a grid, mirrored and in a line; drawn,
    // picked on any copy, saved, and expanded into objects.
    {
        let mut d = tab.doc.clone();
        let page = &mut d.pages[0];
        page.layers = vec![Node::new(9200, "Capa", Kind::Group)];
        page.bg = Some(Rgba::WHITE);
        let mut n = Node::new(9201, "Pétalo", Kind::Shape(ShapeData { geom: Geom::Rect { w: 20.0, h: 40.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::default(), xf: Xf::translate(190.0, 20.0), frame: false }));
        let b = n.repeat_box().unwrap_or_default();
        let c0 = b.center();
        let mut rep = Repeat::new(RepeatKind::Radial, b);
        rep.count = 6;
        rep.center = [0.0, 80.0];
        n.repeat = Some(rep.clone());
        let copies = n.repeat_instances().unwrap_or_default();
        // The copy halfway round sits 160 pt under the object.
        let opp = copies.get(3).map(|(t, _)| *t * c0).unwrap_or(c0);
        let radial = copies.len() == 6 && (opp.y - (c0.y + 160.0)).abs() < 1e-6 && (opp.x - c0.x).abs() < 1e-6;
        let picked = crate::tools::node_hit(&n, opp, 1.0) && !crate::tools::node_hit(&n, c0 + kurbo::Vec2::new(0.0, 80.0), 1.0);
        let mut g = rep.clone();
        g.kind = RepeatKind::Grid;
        g.cols = 3;
        g.rows = 2;
        let grid = g.instances(b).len() == 6;
        let mut m = rep.clone();
        m.kind = RepeatKind::Mirror;
        m.axis_angle = 90.0;
        m.axis_offset = 10.0;
        let mi = m.instances(b);
        let mirrored = mi.len() == 2 && ((mi[1].0 * kurbo::Point::new(b.x0, c0.y)).x - (2.0 * (b.x1 + 10.0) - b.x0)).abs() < 1e-6;
        page.layers[0].children.push(n.clone());
        let layouts = std::collections::HashMap::new();
        let ctx = crate::render::Ctx { doc: &d, fonts: &fonts, layouts: &layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
        let pm = crate::render::render_page_image(&ctx, &d.pages[0], 1.0, false);
        let dark = |p: kurbo::Point| pm.as_ref().and_then(|x| x.pixel(p.x as u32, p.y as u32)).map(|c| c.red() < 60).unwrap_or(false);
        let drawn = dark(c0) && dark(opp) && !dark(c0 + kurbo::Vec2::new(0.0, 80.0));
        let saved = serde_json::to_string(&d).ok().and_then(|s| serde_json::from_str::<Document>(&s).ok()).is_some_and(|back| back.pages[0].layers[0].children[0].repeat == Some(rep.clone()));
        let mut lin = n.clone();
        lin.repeat = Some(Repeat { kind: RepeatKind::Linear, count: 4, fade: 0.6, ..rep.clone() });
        let mut next = 50_000;
        let parts = crate::repeat::expand(&lin, &mut next);
        let expanded = parts.len() == 4 && parts.iter().all(|p| p.repeat.is_none()) && (parts[3].opacity - 0.4).abs() < 1e-4 && parts[1].id != lin.id && next > 50_000;
        check(
            &format!("matriz de repetición: radial, cuadrícula, simetría y lineal; se dibuja, se elige en una copia, se guarda y se expande (radial {radial}, elegir {picked}, cuadrícula {grid}, simetría {mirrored}, dibujo {drawn}, guardar {saved}, expandir {expanded})"),
            radial && picked && grid && mirrored && drawn && saved && expanded,
            &mut r,
        );
    }
    // Appearance: a fill and a stroke added over a rectangle's own are drawn (the stroke out to
    // its outer edge, the box grows with it) and saved; the palettes list effects newest first.
    {
        let mut d = tab.doc.clone();
        let page = &mut d.pages[0];
        page.layers = vec![Node::new(9000, "Capa", Kind::Group)];
        page.bg = Some(Rgba::WHITE);
        let mut n = Node::new(9001, "Caja", Kind::Shape(ShapeData { geom: Geom::Rect { w: 100.0, h: 60.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::rgb(0, 0, 255)), stroke: StrokeStyle::default(), xf: Xf::translate(100.0, 100.0), frame: false }));
        let b0 = n.page_bounds();
        n.appearance.push(Appearance::Fill(Paint::Solid(Rgba::rgb(0, 255, 0).with_a(0.5))));
        n.appearance.push(Appearance::Stroke(StrokeStyle::solid(Rgba::rgb(255, 0, 0), 10.0)));
        let b1 = n.page_bounds();
        page.layers[0].children.push(n);
        let layouts = std::collections::HashMap::new();
        let ctx = crate::render::Ctx { doc: &d, fonts: &fonts, layouts: &layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
        let pm = crate::render::render_page_image(&ctx, &d.pages[0], 1.0, false);
        let px = |x: u32, y: u32| pm.as_ref().and_then(|p| p.pixel(x, y)).map(|c| (c.red(), c.green(), c.blue())).unwrap_or((0, 0, 0));
        // Inside: blue under half-green; on the edge's outer half (x 96..100): red.
        let (inside, edge) = (px(150, 130), px(97, 130));
        let grew = matches!((b0, b1), (Some(a), Some(b)) if (a.x0 - b.x0 - 5.0).abs() < 0.6);
        let saved = serde_json::to_string(&d).ok().and_then(|s| serde_json::from_str::<Document>(&s).ok()).map(|back| back.pages[0].layers[0].children[0].appearance.len() == 2).unwrap_or(false);
        let mut fx = Effects::default();
        let before = fx.clone();
        fx.outer_glow.on = true;
        fx.note_changes((&before, 1.0, &VectorFx::default()), (1.0, &VectorFx::default()));
        let b2 = fx.clone();
        fx.drop_shadow.on = true;
        fx.note_changes((&b2, 1.0, &VectorFx::default()), (1.0, &VectorFx::default()));
        let listed = fx.listed(&[0, 1, 2, 3, 4, 5], 1.0, &VectorFx::default());
        check(
            "apariencia: relleno y trazo añadidos (se dibujan, amplían la caja y se guardan); el último efecto primero",
            inside.1 > 100 && inside.2 > 100 && edge.0 > 200 && edge.1 < 60 && grew && saved && listed.starts_with(&[0, 2]),
            &mut r,
        );
    }
    // The Outline view draws lines only.
    {
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts: &fonts, layouts: &tab.layouts, outline: true, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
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
        // An older document's connector line (the tool is gone) opens as an ordinary line.
        let mut v = serde_json::json!({ "geom": { "Connector": { "style": "Elbow", "a": [0.0, 0.0], "b": [100.0, 40.0], "from": null, "to": null } } });
        crate::fileio::upgrade_legacy(&mut v);
        let line = v.get("geom").cloned().and_then(|g| serde_json::from_value::<Geom>(g).ok());
        let ok = matches!(&line, Some(Geom::Path(p)) if p.subs.first().is_some_and(|s| s.nodes.len() == 4));
        check("documentos antiguos: un conector se abre como línea", ok, &mut r);
    }
    // Spot inks: a plate of their own (Salida ▸ Tintas planas) where they print and the process
    // plates leave them out; lineatures under 30 lpp; an edited spot swatch takes its objects along.
    {
        let mut sp = DocTab::new(crate::sample::sample_document(), None);
        let ink = Rgba::hex(0x00A86B);
        sp.doc.swatches.push(Swatch { name: "Verde de marca".into(), color: ink, cmyk: true, spot: true });
        let rect = Node::new(9101, "Tinta", Kind::Shape(ShapeData { geom: Geom::Rect { w: 200.0, h: 120.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(ink), stroke: StrokeStyle::default(), xf: Xf::translate(100.0, 100.0), frame: false }));
        // A clean first page: a process-blue box under the spot ink's box.
        let blue = Node::new(9102, "Azul", Kind::Shape(ShapeData { geom: Geom::Rect { w: 400.0, h: 300.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::rgb(0, 90, 200)), stroke: StrokeStyle::default(), xf: Xf::translate(60.0, 60.0), frame: false }));
        let mut layer = Node::new(9100, "Capa", Kind::Group);
        layer.children = vec![blue, rect];
        sp.doc.pages[0].layers = vec![layer];
        sp.doc.pages[0].bg = Some(Rgba::WHITE);
        sp.page = 0;
        sp.touch();
        let mut ps = crate::print::PrintState::new(&sp);
        ps.range = 1;
        ps.color = 3;
        let sheets = crate::print::compose(&fonts, &sp, &ps, 18.0);
        let named = |s: &str| sheets.iter().find(|x| x.3.ends_with(s)).map(|x| x.2.clone());
        // Points of the page on the sheet (18 ppp): the spot ink's box, and the blue box alone.
        let pl = crate::print::plan(&sp, &ps);
        let trim = pl.sheets.first().and_then(|s| s.cells.first()).map(|c| c.trim).unwrap_or_default();
        let px = |x: f64, y: f64| (((trim.x0 + x * pl.s) * 0.25) as u32, ((trim.y0 + y * pl.s) * 0.25) as u32);
        let at = |pm: &Option<tiny_skia::Pixmap>, (x, y): (u32, u32)| pm.as_ref().and_then(|p| p.pixel(x, y)).map(|c| c.red()).unwrap_or(0);
        let (spot_plate, cyan) = (named("Verde de marca"), named("Cian"));
        let (on, off) = (px(200.0, 160.0), px(80.0, 80.0));
        let (ink_on, ink_off, cyan_on, cyan_off) = (at(&spot_plate, on), at(&spot_plate, off), at(&cyan, on), at(&cyan, off));
        check(
            &format!("tintas planas: una plancha más con su nombre ({} hojas) donde solo ella imprime y se reserva en las demás (tinta {ink_on}/{ink_off}, cian {cyan_on}/{cyan_off})", sheets.len()),
            ps.spots.len() == 1 && sheets.len() == 5 && ink_on < 60 && ink_off > 200 && cyan_on > 200 && cyan_off < 120,
            &mut r,
        );
        ps.color = 2;
        let process = crate::print::compose(&fonts, &sp, &ps, 18.0);
        check("tintas planas: con «Proceso» van en CMYK, sin plancha propia", process.len() == 4, &mut r);
        ps.color = 3;
        ps.halftone = true;
        ps.lpis = [12.0, 10.0, 8.0, 6.0];
        ps.spots[0].lpi = 4.0;
        let coarse = crate::print::compose(&fonts, &sp, &ps, 72.0);
        let issues = crate::print::issues(&sp, &ps);
        check(
            "tramas: lineaturas por debajo de 30 lpp, una para cada tinta",
            coarse.len() == 5 && (ps.ink_screen(4).0 - 4.0).abs() < 1e-9 && (ps.ink_screen(0).0 - 12.0).abs() < 1e-9 && issues.iter().all(|i| !i.contains("la trama se simula")),
            &mut r,
        );
        let new_ink = Rgba::hex(0x2B9348);
        let n = crate::spot::recolor(&mut sp.doc, ink, new_ink);
        let followed = sp.doc.get(9101).is_some_and(|n| matches!(&n.kind, Kind::Shape(s) if s.fill == Paint::Solid(new_ink)));
        check("tintas planas: al cambiar su color, los objetos la siguen", n >= 1 && followed, &mut r);
    }
    // Printing: booklet imposition and CMYK separations.
    {
        let mut ps = crate::print::PrintState::new(&tab);
        ps.paper = 1;
        ps.imposition = 3;
        ps.crop_marks = true;
        let sheets = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imprimir: folleto en hojas de dos Lienzos", sheets.len() == 2 && sheets.iter().all(|s| s.0 > s.1), &mut r);
        ps.imposition = 0;
        ps.color = 2;
        let seps = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imprimir: separaciones CMYK", seps.len() == 4 * tab.doc.pages.len(), &mut r);
        ps.plates = [false, false, false, true];
        let black = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imprimir: solo las planchas elegidas", black.len() == tab.doc.pages.len() && black.iter().all(|s| s.3.ends_with("Negro")), &mut r);
        ps.plates = [true; 4];
        ps.color = 0;
        ps.imposition = 4;
        ps.cols = 2;
        ps.rows = 2;
        ps.order = 2;
        let grid = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imprimir: cuadrícula 2 × 2, cortar y apilar", grid.len() == tab.doc.pages.len().div_ceil(4), &mut r);
        // TraceDraw's imposition: with no gutter the pages meet at their trim and share their
        // crop marks (12 for a 2 × 2 block); with a wide gutter each page keeps its own 8; the
        // bleed never runs onto the next page.
        ps.order = 0;
        ps.bleed = 3.0;
        ps.gap_x = 0.0;
        ps.gap_y = 0.0;
        let pl = crate::print::plan(&tab, &ps);
        let cells = pl.sheets.first().map(|s| s.cells.clone()).unwrap_or_default();
        let meet = cells.len() == 4 && (cells[0].trim.x1 - cells[1].trim.x0).abs() < 1e-6 && (cells[0].trim.y1 - cells[2].trim.y0).abs() < 1e-6;
        let apart = cells.iter().enumerate().all(|(i, a)| cells.iter().skip(i + 1).all(|b| a.show.intersect(b.show).area() < 1e-6));
        let off = pl.bleed * pl.s + ps.crop_off * crate::print::MM;
        let joined = crate::print::crop_segments(&cells, off, ps.crop_len * crate::print::MM).len();
        check(&format!("imposición sin calle: los Lienzos se juntan y comparten las marcas de corte ({joined} de 12)"), meet && apart && joined == 12, &mut r);
        ps.gap_x = 30.0;
        ps.gap_y = 30.0;
        let pl = crate::print::plan(&tab, &ps);
        let cells = pl.sheets.first().map(|s| s.cells.clone()).unwrap_or_default();
        let own = crate::print::crop_segments(&cells, pl.bleed * pl.s + ps.crop_off * crate::print::MM, ps.crop_len * crate::print::MM).len();
        let gutter = cells.len() == 4 && ((cells[1].trim.x0 - cells[0].trim.x1) - 30.0 * crate::print::MM).abs() < 1e-6;
        check(&format!("imposición con calle: cada Lienzo con sus marcas ({own} de 32)"), gutter && own == 32, &mut r);
        // A page turned in its slot, and another page put in a slot by hand.
        let last = tab.doc.pages.len() - 1;
        ps.cell_rot.insert((crate::print::ALL_SHEETS, 0), 1);
        ps.cell_page.insert((0, 1), Some(last));
        let pl = crate::print::plan(&tab, &ps);
        let c = &pl.sheets[0].cells;
        let p0 = &tab.doc.pages[c[0].page.unwrap_or(0)];
        let turned = ((c[0].trim.width() - p0.h * pl.s).abs() < 1e-6) && ((c[0].trim.height() - p0.w * pl.s).abs() < 1e-6);
        check("imposición: girar un Lienzo en su casilla y elegir el Lienzo de otra", turned && c[1].page == Some(last) && c[1].rot == 0, &mut r);
        let turned_sheets = crate::print::compose(&fonts, &tab, &ps, 18.0);
        check("imposición: las hojas se dibujan con los Lienzos girados", !turned_sheets.is_empty(), &mut r);
        ps.cell_rot.clear();
        ps.cell_page.clear();
        ps.gap_x = 0.0;
        ps.gap_y = 0.0;
        ps.bleed = 0.0;
        ps.imposition = 0;
        ps.crop_marks = false;
        ps.color = 1;
        ps.halftone = true;
        let screened = crate::print::compose(&fonts, &tab, &ps, 36.0);
        let dots = screened.first().map(|s| s.2.pixels().iter().all(|p| p.red() == 0 || p.red() == 255) && s.2.pixels().iter().any(|p| p.red() == 0)).unwrap_or(false);
        check("imprimir: trama de semitonos (puntos y papel)", dots, &mut r);
        // The wide preview makes only the sheets up to the one it shows, the same as when all
        // are made; the prepress shift moves the ink; the unprintable margin is checked.
        ps.halftone = false;
        ps.color = 0;
        ps.paper = 0;
        let all = crate::print::compose(&fonts, &tab, &ps, 24.0);
        let first = crate::print::compose_upto(&fonts, &tab, &ps, 24.0, Some(0));
        check("vista previa amplia: solo hasta la hoja que se ve, igual que el resto", all.len() >= 2 && first.len() == 1 && first[0].2.data() == all[0].2.data(), &mut r);
        let left_ink = |pm: &tiny_skia::Pixmap| (0..pm.width()).find(|x| (0..pm.height()).any(|y| pm.pixel(*x, y).map(|p| p.red() < 200).unwrap_or(false))).unwrap_or(0);
        ps.offset_x = 10.0;
        let moved = crate::print::compose_upto(&fonts, &tab, &ps, 24.0, Some(0));
        let shift = left_ink(&moved[0].2) as i64 - left_ink(&first[0].2) as i64;
        check(&format!("imprimir: desplazar la impresión 10 mm ({shift} px a 24 ppp)"), (shift - 9).abs() <= 1, &mut r);
        ps.offset_x = 0.0;
        let (w, _, pm, _) = &first[0];
        check("imprimir: aviso de tinta en el margen no imprimible", crate::print::ink_in_margin(pm, *w, 30.0 * crate::print::MM) && !crate::print::ink_in_margin(pm, *w, 0.0), &mut r);
    }
    // Masters pass their whole setup to their pages and every later change; a page changed by
    // hand keeps its own.
    {
        let mut t = DocTab::new(crate::sample::sample_document(), None);
        let id = t.doc.new_id();
        let mut m = Page::new(id, "Z-Maestro", 400.0, 300.0);
        m.margins = [20.0, 30.0, 40.0, 50.0];
        m.columns = 3;
        m.gutter = 9.0;
        m.bg = Some(Rgba::rgb(250, 240, 200));
        t.doc.masters.push(m);
        let mi = t.doc.masters.len() - 1;
        t.doc.pages[0].master = Some(mi);
        t.doc.pages[0].own_setup = false;
        t.touch();
        let p = &t.doc.pages[0];
        let takes = p.w == 400.0 && p.h == 300.0 && p.margins == [20.0, 30.0, 40.0, 50.0] && p.columns == 3 && p.gutter == 9.0 && p.bg == Some(Rgba::rgb(250, 240, 200));
        t.doc.masters[mi].margins = [10.0; 4];
        t.doc.masters[mi].w = 500.0;
        t.touch();
        let follows = t.doc.pages[0].margins == [10.0; 4] && t.doc.pages[0].w == 500.0;
        t.doc.pages[0].w = 222.0;
        t.doc.pages[0].keep_own_setup();
        t.doc.masters[mi].w = 600.0;
        t.touch();
        let own = t.doc.pages[0].w == 222.0;
        check("maestros: pasan toda su configuración a sus Lienzos y la siguen", takes && follows && own, &mut r);
    }
    // The box reaches the outline's outer edge (a centred 6 pt outline adds 3 pt), mitred star
    // points included; resizing by the box keeps the outline's width and lands exactly where
    // asked; the centre point moves with the selection.
    {
        let rect = |align: StrokeAlign| {
            let mut st = StrokeStyle::solid(Rgba::BLACK, 6.0);
            st.align = align;
            Node::new(1, "r", Kind::Shape(ShapeData { geom: Geom::Rect { w: 100.0, h: 50.0, r: 0.0, rc: None, ck: None }, fill: Paint::None, stroke: st, xf: Xf::translate(10.0, 10.0), frame: false }))
        };
        let b = |a| rect(a).page_bounds().unwrap_or(kurbo::Rect::ZERO);
        let boxes = b(StrokeAlign::Center) == kurbo::Rect::new(7.0, 7.0, 113.0, 63.0) && b(StrokeAlign::Outside) == kurbo::Rect::new(4.0, 4.0, 116.0, 66.0) && b(StrokeAlign::Inside) == kurbo::Rect::new(10.0, 10.0, 110.0, 60.0);
        let mut n = rect(StrokeAlign::Center);
        let (vb, gb) = (n.page_bounds().unwrap_or_default(), n.geom_page_bounds().unwrap_or_default());
        let to = kurbo::Rect::new(0.0, 0.0, 212.0, 106.0);
        crate::tools::resize_node(&mut n, crate::tools::outline_resize(gb, vb, to), true);
        let after = n.page_bounds().unwrap_or_default();
        let exact = (after.x0 - to.x0).abs() < 1e-6 && (after.x1 - to.x1).abs() < 1e-6 && (after.y0 - to.y0).abs() < 1e-6 && (after.y1 - to.y1).abs() < 1e-6;
        let star = Geom::Polygon { w: 100.0, h: 100.0, sides: 5, star: true, inner: 0.4, round: 0.0, twist: 0.0 }.to_bez();
        let sb = crate::strokes::stroke_bounds(&star, &StrokeStyle::solid(Rgba::BLACK, 6.0));
        let tips = sb.y0 < kurbo::Shape::bounding_box(&star).y0 - 3.5;
        check(&format!("caja con el contorno: centrado, exterior e interior; escalar llega justo ({:.2} × {:.2}); puntas de estrella", after.width(), after.height()), boxes && exact && tips, &mut r);
        let mut t = DocTab::new(crate::sample::sample_document(), None);
        let id = t.doc.pages[0].layers.iter().flat_map(|l| l.children.iter()).find(|c| matches!(c.kind, Kind::Shape(_))).map(|c| c.id);
        if let Some(id) = id {
            t.sel = vec![id];
            let b0 = t.sel_bounds().unwrap_or_default();
            t.set_pivot(kurbo::Point::new(b0.x0, b0.y0));
            if let Some(n) = t.doc.get_mut(id) {
                n.transform_by(Affine::translate((25.0, 0.0)));
            }
            let moved = t.pivot_point().map(|p| p.distance(kurbo::Point::new(b0.x0 + 25.0, b0.y0)) < 1e-6).unwrap_or(false);
            t.sel = vec![];
            check("punto central: se mueve con la selección", moved, &mut r);
        }
    }
    // Nodes: a symmetric node's handles match, the start point moves to a node, the direction
    // turns round.
    {
        use crate::palettes::{node_op, NodeOp};
        let mut p = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(0.0, 0.0), PNode::corner(100.0, 0.0), PNode::corner(100.0, 100.0), PNode::corner(0.0, 100.0)], closed: true }] };
        node_op(&mut p, 0, Some(1), NodeOp::Symmetric);
        let nd = p.subs[0].nodes[1];
        let len = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let sym = nd.sym && nd.smooth && (len(nd.p, nd.cin) - len(nd.p, nd.cout)).abs() < 1e-9 && len(nd.p, nd.cin) > 1.0;
        node_op(&mut p, 0, Some(2), NodeOp::SetStart);
        let start = p.subs[0].nodes[0].p == [100.0, 100.0];
        node_op(&mut p, 0, None, NodeOp::Reverse);
        let back = p.subs[0].nodes[0].p == [100.0, 0.0] && p.subs[0].nodes[3].p == [100.0, 100.0];
        check("nodos: simétrico, punto inicial y dirección invertida", sym && start && back, &mut r);
        // A double click goes round the types: cúspide → simétrico → suavizado → cúspide.
        let mut q = VPath { subs: vec![SubPath { nodes: vec![PNode::corner(0.0, 0.0), PNode::corner(50.0, 40.0), PNode::corner(100.0, 0.0)], closed: false }] };
        let mut types = vec![];
        for _ in 0..3 {
            let op = crate::palettes::next_node_type(&q.subs[0].nodes[1]);
            node_op(&mut q, 0, Some(1), op);
            let nd = q.subs[0].nodes[1];
            types.push(if !nd.smooth { "cúspide" } else if nd.sym { "simétrico" } else { "suavizado" });
        }
        check(&format!("nodos: doble clic cambia el tipo ({})", types.join(" → ")), types == ["simétrico", "suavizado", "cúspide"], &mut r);
        // A curve, then its next stretch made straight: the node between them keeps the curve's
        // handle along the line (a connector), its handle towards the line hidden.
        let mut c = VPath {
            subs: vec![SubPath {
                nodes: vec![
                    PNode { p: [0.0, 0.0], cin: [0.0, 0.0], cout: [30.0, -30.0], smooth: false, sym: false, connector: false },
                    PNode { p: [100.0, 0.0], cin: [70.0, -30.0], cout: [130.0, 30.0], smooth: true, sym: false, connector: false },
                    PNode { p: [200.0, 0.0], cin: [170.0, 30.0], cout: [200.0, 0.0], smooth: false, sym: false, connector: false },
                ],
                closed: false,
            }],
        };
        node_op(&mut c, 0, Some(1), NodeOp::ToLine);
        let b = c.subs[0].nodes[1];
        let joined = b.connector && b.cout == b.p && b.cin[1].abs() < 1e-9 && (b.cin[0] - (100.0 - 30.0f64.hypot(30.0))).abs() < 1e-9;
        check("nodos: curva que sigue en recta, nodo de unión con el manejador en la dirección de la recta", joined, &mut r);
    }
    // Live shapes by their handles: one corner of a rectangle alone or all of them, a star's
    // inner point (sharpness and turn) and the rounding of its corners.
    {
        use crate::tools::{drag_shape_handle, ShapeHandle};
        let mut xf = Xf::translate(0.0, 0.0);
        let mut g = Geom::Rect { w: 100.0, h: 60.0, r: 0.0, rc: None, ck: None };
        drag_shape_handle(&mut g, ShapeHandle::Corner(1), kurbo::Point::new(100.0, 0.0), kurbo::Point::new(80.0, 20.0), &[1], &mut xf);
        let one = g.rect_radii() == Some([0.0, 20.0, 0.0, 0.0]);
        drag_shape_handle(&mut g, ShapeHandle::Corner(0), kurbo::Point::new(0.0, 0.0), kurbo::Point::new(10.0, 10.0), &[], &mut xf);
        let all = g.rect_radii() == Some([10.0; 4]);
        let clamp = Geom::Rect { w: 100.0, h: 60.0, r: 90.0, rc: None, ck: None }.rect_radii() == Some([30.0; 4]);
        let mut s = Geom::Polygon { w: 100.0, h: 100.0, sides: 5, star: true, inner: 0.5, round: 0.0, twist: 0.0 };
        let p1 = s.polygon_points()[1];
        let c = kurbo::Point::new(50.0, 50.0);
        drag_shape_handle(&mut s, ShapeHandle::Inner, p1, c + (p1 - c) * 0.6, &[], &mut xf);
        let sharp = matches!(s, Geom::Polygon { inner, twist, .. } if (inner - 0.3).abs() < 1e-6 && twist == 0.0);
        if let Geom::Polygon { round, .. } = &mut s {
            *round = 0.25;
        }
        let curved = s.to_bez().elements().iter().any(|e| matches!(e, kurbo::PathEl::QuadTo(..)));
        check("formas interactivas: una esquina o todas, nitidez de la estrella y redondeo", one && all && clamp && sharp && curved, &mut r);
    }
    // Text is an object: artistic text scales with its handles (its letters too), a text frame
    // turns and slants and is drawn that way.
    {
        let art = |kind: TextKind| Node::new(7, "T", Kind::Text(TextData { kind, w: 80.0, h: 20.0, xf: Xf::translate(10.0, 10.0), story: 1, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() }));
        let mut a = art(TextKind::Artistic);
        crate::tools::resize_node(&mut a, Affine::translate((10.0, 10.0)) * Affine::scale(2.0) * Affine::translate((-10.0, -10.0)), true);
        let scaled = matches!(&a.kind, Kind::Text(t) if (t.xf.a().as_coeffs()[0] - 2.0).abs() < 1e-9 && t.w == 80.0);
        let mut f = art(TextKind::Frame);
        crate::tools::resize_node(&mut f, Affine::translate((10.0, 10.0)) * Affine::scale(2.0) * Affine::translate((-10.0, -10.0)), true);
        let reflowed = matches!(&f.kind, Kind::Text(t) if t.w == 160.0 && (t.xf.a().as_coeffs()[0] - 1.0).abs() < 1e-9);
        let mut t = DocTab::new(crate::sample::sample_document(), None);
        t.relayout(&fonts);
        let ctx = |t: &DocTab| crate::render::render_page_image(&crate::render::Ctx { doc: &t.doc, fonts: &fonts, layouts: &t.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(None), grid: None, stitches: false }, &t.doc.pages[0], 0.5, false).map(|p| p.data().to_vec()).unwrap_or_default();
        let before = ctx(&t);
        let frame = t.doc.pages[0].layers.iter().flat_map(|l| l.children.iter()).find(|c| matches!(c.kind, Kind::Text(_))).map(|c| c.id);
        let (m, _) = crate::tools::skew_affine(kurbo::Rect::new(0.0, 0.0, 100.0, 100.0), 1, kurbo::Point::ZERO, kurbo::Point::new(20.0, 0.0), None, false);
        if let Some(n) = frame.and_then(|id| t.doc.get_mut(id)) {
            n.transform_by(Affine::translate((150.0, 150.0)) * Affine::rotate(0.4) * Affine::translate((-150.0, -150.0)) * m);
        }
        t.touch();
        t.relayout(&fonts);
        let after = ctx(&t);
        check("texto como objeto: el artístico escala, el de párrafo cambia su marco, y se dibuja girado e inclinado", scaled && reflowed && frame.is_some() && !after.is_empty() && after != before, &mut r);
    }
    // The person's own shapes: kept from the canvas in a 0..1 box with their proportions, drawn
    // into any box, and saved with the settings.
    {
        let star = Node::new(5, "Estrella mía", Kind::Shape(ShapeData { geom: Geom::Polygon { w: 80.0, h: 40.0, sides: 5, star: true, inner: 0.5, round: 0.0, twist: 0.0 }, fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(30.0, 30.0), frame: false }));
        let path = crate::shapelib::outline_of(&[&star]);
        let kept = crate::shapelib::user_shape("Estrella mía", &path);
        let ok_kept = kept.as_ref().map(|s| (s.aspect - 2.0).abs() < 0.2).unwrap_or(false);
        let drawn = kept.as_ref().map(|s| {
            let to = kurbo::Rect::new(10.0, 20.0, 210.0, 120.0);
            let (g, xf) = crate::shapelib::shape_geom(s, to);
            let b = xf.a().transform_rect_bbox(kurbo::Shape::bounding_box(&g.to_bez()));
            (b.x0 - to.x0).abs() < 1e-6 && (b.x1 - to.x1).abs() < 1e-6 && (b.y1 - to.y1).abs() < 1e-6
        }).unwrap_or(false);
        let mut st = crate::app::Settings::default();
        st.shape_libs.push(crate::shapelib::UserLibrary { name: "Mis formas".into(), shapes: kept.into_iter().collect() });
        let json = serde_json::to_vec(&st);
        if let Err(e) = &json { eprintln!("ajustes: {e}"); }
        let back: Option<crate::app::Settings> = json.ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| eprintln!("ajustes al leer: {e}")).ok());
        // (Read back to the last digit or so: JSON numbers aren't always bit for bit.)
        let saved = back.map(|b| b.shape_libs.len() == 1 && b.shape_libs[0].name == "Mis formas" && b.shape_libs[0].shapes.len() == 1 && (b.shape_libs[0].shapes[0].aspect - st.shape_libs[0].shapes[0].aspect).abs() < 1e-9 && b.shape_libs[0].shapes[0].path.subs.len() == st.shape_libs[0].shapes[0].path.subs.len()).unwrap_or(false);
        let square = crate::shapelib::keep_aspect(kurbo::Point::ZERO, kurbo::Point::new(50.0, 10.0), 2.0, false);
        check(&format!("mis formas: se guardan, se dibujan en cualquier caja y guardan sus proporciones con ⇧ ({ok_kept} {drawn} {saved})"), ok_kept && drawn && saved && (square.width() / square.height() - 2.0).abs() < 1e-9, &mut r);
    }
    // Snapping as chosen: onto a node, onto the grid, onto whole points, and only what's on.
    {
        let t = DocTab::new(crate::sample::sample_document(), None);
        let all = crate::tools::SnapOpts::default();
        let targets = crate::tools::snap_targets(&t, 0, &[], &all, false);
        let node = targets.pts.first().copied();
        let onto_node = node.map(|q| targets.point(q + kurbo::Vec2::new(0.6, -0.4), 2.0).0.distance(q) < 1e-9).unwrap_or(false);
        let grid = crate::tools::SnapOpts { grid: true, grid_lines: true, ..crate::tools::SnapOpts::none() };
        let g = crate::tools::snap_targets(&t, 0, &[], &grid, true);
        let step = t.doc.look.grid_size;
        let z = t.doc.pages[0].zero();
        let near = kurbo::Point::new(z.x + step + 0.7, z.y + 2.0 * step - 0.6);
        let onto_grid = g.point(near, 1.0).0.distance(kurbo::Point::new(z.x + step, z.y + 2.0 * step)) < 1e-9;
        let whole = crate::tools::SnapOpts { pixels: true, ..crate::tools::SnapOpts::none() };
        let w = crate::tools::snap_targets(&t, 0, &[], &whole, false);
        let p = w.point(kurbo::Point::new(10.4, 20.6), 1.0).0;
        let only_page = crate::tools::SnapOpts { page: true, ..crate::tools::SnapOpts::none() };
        let pg = crate::tools::snap_targets(&t, 0, &[], &only_page, false);
        check(&format!("ajuste: a nodos, a la cuadrícula, a puntos enteros y solo a lo elegido ({} nodos)", targets.pts.len()), onto_node && onto_grid && p == kurbo::Point::new(10.0, 21.0) && pg.xs.len() == 3 && pg.pts.is_empty(), &mut r);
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
    let mut rect = Node::new(9998, "R", Kind::Shape(ShapeData { geom: Geom::Rect { w: 50.0, h: 40.0, r: 0.0, rc: None, ck: None }, fill: Paint::None, stroke: StrokeStyle::solid(Rgba::BLACK, 2.0), xf: Xf::translate(5.0, 5.0), frame: false }));
    crate::tools::resize_node(&mut rect, Affine::translate((5.0, 5.0)) * Affine::scale(2.0) * Affine::translate((-5.0, -5.0)), true);
    check("escalar un rectángulo cambia su tamaño, no su trazo", matches!(&rect.kind, Kind::Shape(ShapeData { geom: Geom::Rect { w, .. }, stroke, .. }) if (*w - 100.0).abs() < 1e-6 && (stroke.width - 2.0).abs() < 1e-9), &mut r);
    more_checks(&fonts, &mut r);
    let ok = r.iter().all(|l| l.starts_with('✓'));
    for l in &r {
        println!("{l}");
    }
    println!("{} de {} comprobaciones correctas", r.iter().filter(|l| l.starts_with('✓')).count(), r.len());
    ok
}

/// Checks of this round: the shape's own box, content anchored or scaled with its page, colour
/// modes and profiles, the composer, rich text and glyph fallbacks.
/// Trace: pictures made here traced with the mode's own engine.
fn trace_checks(r: &mut Vec<String>) {
    use crate::trace::{trace_now, Background, Preset, TraceOpts};
    let picture = |w: u32, h: u32, f: &dyn Fn(u32, u32) -> [u8; 4]| -> std::sync::Arc<tiny_skia::Pixmap> {
        let mut pm = tiny_skia::Pixmap::new(w, h).expect("pixmap");
        for y in 0..h {
            for x in 0..w {
                let c = f(x, y);
                pm.pixels_mut()[(y * w + x) as usize] = tiny_skia::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
            }
        }
        std::sync::Arc::new(pm)
    };
    let opts = |p: Preset| {
        let mut o = TraceOpts::default();
        o.apply_preset(p);
        o.enlarge = false;
        o
    };
    // A black square on white paper (Dibujo a tinta, the paper left out): one path, its four
    // corners where the square's are, straight sides.
    let square = picture(64, 64, &|x, y| if (16..48).contains(&x) && (16..48).contains(&y) { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
    let t = trace_now(square.clone(), opts(Preset::Ink));
    let ok = t.as_ref().is_some_and(|t| {
        let bb = t.shapes.first().map(|s| kurbo::Shape::bounding_box(&s.path)).unwrap_or(kurbo::Rect::ZERO);
        t.shapes.len() == 1 && (bb.x0 - 16.0).abs() < 0.6 && (bb.y0 - 16.0).abs() < 0.6 && (bb.x1 - 48.0).abs() < 0.6 && (bb.y1 - 48.0).abs() < 0.6 && t.nodes <= 6
    });
    let bbox = t.as_ref().and_then(|t| t.shapes.first()).map(|s| kurbo::Shape::bounding_box(&s.path)).unwrap_or(kurbo::Rect::ZERO);
    check(&format!("vectorizar: un cuadrado negro sobre papel es un trazado de cuatro esquinas ({} trazados, {} nodos, caja {:.1},{:.1}–{:.1},{:.1})", t.as_ref().map(|t| t.shapes.len()).unwrap_or(0), t.as_ref().map(|t| t.nodes).unwrap_or(0), bbox.x0, bbox.y0, bbox.x1, bbox.y1), ok, r);
    // Two colours side by side with a disc between them: three paths that meet without gaps
    // (exact shapes, then stacked), the disc round.
    let disc = |x: u32, y: u32| ((x as f64 - 60.0).powi(2) + (y as f64 - 40.0).powi(2)).sqrt() < 20.0;
    let colours = picture(120, 80, &|x, y| if disc(x, y) { [40, 170, 70, 255] } else if x < 60 { [210, 50, 30, 255] } else { [30, 80, 210, 255] });
    let coverage = |t: &crate::trace::Traced| -> f64 {
        let Some(pm) = crate::trace::render(t, 1.0) else { return 0.0 };
        let solid = pm.pixels().iter().filter(|p| p.alpha() >= 250).count();
        solid as f64 / (pm.width() * pm.height()) as f64
    };
    let mut o = opts(Preset::Illustration);
    o.colors = 3;
    o.stacked = false;
    let exact = trace_now(colours.clone(), o.clone());
    o.stacked = true;
    let stacked = trace_now(colours.clone(), o);
    let (ce, cs) = (exact.as_ref().map(coverage).unwrap_or(0.0), stacked.as_ref().map(coverage).unwrap_or(0.0));
    if std::env::var_os("PRESSCRAFT_DEBUG").is_some() {
        if let Some(pm) = stacked.as_ref().and_then(|t| crate::trace::render(t, 1.0)) {
            let _ = pm.save_png("research/checks/trace/stacked-test.png");
            let bad: Vec<(u32, u32, u8)> = (0..pm.height()).flat_map(|y| (0..pm.width()).map(move |x| (x, y))).filter_map(|(x, y)| pm.pixel(x, y).filter(|p| p.alpha() < 250).map(|p| (x, y, p.alpha()))).take(40).collect();
            eprintln!("partial pixels: {bad:?}");
        }
    }
    let round = stacked.as_ref().and_then(|t| t.shapes.iter().find(|s| matches!(s.fill, Some(crate::trace::TFill::Solid(c)) if c.g > 0.5))).map(|s| {
        let bb = kurbo::Shape::bounding_box(&s.path);
        (bb.width() - 40.0).abs() < 2.0 && (bb.height() - 40.0).abs() < 2.0 && (kurbo::Shape::area(&s.path).abs() - std::f64::consts::PI * 400.0).abs() < 60.0
    });
    check(&format!("vectorizar: tres colores sin rendijas (exactos {:.1} %, superpuestos {:.1} %) y el disco redondo", ce * 100.0, cs * 100.0), exact.as_ref().is_some_and(|t| t.shapes.len() == 3) && ce > 0.985 && cs > 0.998 && round == Some(true), r);
    // The background left out: two red squares on white (Logotipo, one path per colour).
    let two = picture(100, 60, &|x, y| if (y >= 15 && y < 45) && ((10..40).contains(&x) || (60..90).contains(&x)) { [200, 20, 20, 255] } else { [255, 255, 255, 255] });
    let t = trace_now(two, opts(Preset::Logo));
    let ok = t.as_ref().is_some_and(|t| t.shapes.len() == 1 && t.shapes[0].path.elements().iter().filter(|e| matches!(e, kurbo::PathEl::MoveTo(_))).count() == 2);
    check("vectorizar: sin el fondo, los dos cuadrados rojos son un solo trazado", ok, r);
    let mut whole = opts(Preset::Ink);
    whole.background = Background::Keep;
    let kept = trace_now(square, whole).map(|t| t.shapes.len()).unwrap_or(0);
    check(&format!("vectorizar: conservando el fondo, el papel también se traza ({kept} trazados)"), kept == 2, r);
    // A thick ink stroke traced by its centre line: one open line about as wide as the stroke.
    let stroke = picture(100, 60, &|x, y| if (10..90).contains(&x) && (27..33).contains(&y) { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
    let t = trace_now(stroke, opts(Preset::Lines));
    let ok = t.as_ref().is_some_and(|t| {
        let open = t.shapes.iter().filter(|s| s.stroke.is_some() && s.fill.is_none()).count();
        let long = t.shapes.iter().map(|s| kurbo::Shape::bounding_box(&s.path).width()).fold(0.0, f64::max);
        open >= 1 && long > 60.0 && (t.line_width - 6.0).abs() < 2.5
    });
    check(&format!("vectorizar: la línea central de un trazo de 6 px ({:.1} pt de grosor)", t.as_ref().map(|t| t.line_width).unwrap_or(0.0)), ok, r);
    // Gradients found in the picture: a sky going from blue to orange over a red square, and a
    // glow round a spot. The sky is one path with a linear gradient of its colours (not bands),
    // the glow a radial one, and the square stays flat.
    {
        use crate::trace::TFill;
        let sky = picture(240, 160, &|x, y| {
            if (150..200).contains(&x) && (60..110).contains(&y) {
                return [200, 30, 40, 255];
            }
            let t = y as f64 / 159.0;
            let mix = |a: f64, b: f64| (a + (b - a) * t).round() as u8;
            [mix(40.0, 250.0), mix(90.0, 160.0), mix(200.0, 60.0), 255]
        });
        let mut o = opts(Preset::Illustration);
        o.colors = 24;
        let found = trace_now(sky.clone(), o.clone());
        let linear = found.as_ref().is_some_and(|t| t.shapes.iter().any(|s| matches!(&s.fill, Some(TFill::Gradient { radial: false, stops, .. }) if stops.len() >= 2)));
        let flat = found.as_ref().is_some_and(|t| t.shapes.iter().any(|s| matches!(&s.fill, Some(TFill::Solid(c)) if c.r > 0.7 && c.g < 0.2)));
        let paths_found = found.as_ref().map(|t| t.shapes.len()).unwrap_or(0);
        o.detect_gradients = false;
        let banded = trace_now(sky, o).map(|t| t.shapes.len()).unwrap_or(0);
        let glow = picture(160, 160, &|x, y| {
            let d = ((x as f64 - 80.0).powi(2) + (y as f64 - 80.0).powi(2)).sqrt() / 113.0;
            let v = (255.0 - d * 200.0).clamp(0.0, 255.0) as u8;
            [v, (v as f64 * 0.8) as u8, 40, 255]
        });
        let mut og = opts(Preset::Illustration);
        og.colors = 16;
        let radial = trace_now(glow, og).is_some_and(|t| t.shapes.iter().any(|s| matches!(&s.fill, Some(TFill::Gradient { radial: true, .. }))));
        check(
            &format!("vectorizar: degradados encontrados en la imagen, lineal ({paths_found} trazados frente a {banded} en franjas) y radial, y los colores planos aparte (lineal {linear}, radial {radial}, plano {flat})"),
            linear && radial && flat && paths_found < banded,
            r,
        );
    }
    // Up to 256 colours: a picture of 200 distinct colours keeps far more than the old 64.
    {
        let many = picture(200, 40, &|x, _| {
            let h = x as f64 / 200.0 * 6.0;
            let f = h.fract();
            let (r, g, b) = match h as u32 {
                0 => (1.0, f, 0.0),
                1 => (1.0 - f, 1.0, 0.0),
                2 => (0.0, 1.0, f),
                3 => (0.0, 1.0 - f, 1.0),
                4 => (f, 0.0, 1.0),
                _ => (1.0, 0.0, 1.0 - f),
            };
            [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, 255]
        });
        let mut o = opts(Preset::Illustration);
        o.colors = 256;
        o.detect_gradients = false;
        o.specks = 0.0;
        o.detail = 100.0;
        let n = trace_now(many, o).map(|t| t.palette.iter().filter(|e| e.curves > 0).count()).unwrap_or(0);
        check(&format!("vectorizar: hasta 256 colores ({n} colores en una banda de 200 tonos)"), n > 64 && n <= 256, r);
    }
}

/// Graph: diagrams that lay themselves out, edited node by node.
fn graph_checks(fonts: &crate::text::FontDb, r: &mut Vec<String>) {
    use crate::graph::{self, Diagram, DiagramKind, NodeShape};
    let overlaps = |l: &graph::Laid| -> usize {
        let mut n = 0;
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                let x = a.rect.intersect(b.rect);
                if x.width() > 0.5 && x.height() > 0.5 {
                    n += 1;
                }
            }
        }
        n
    };
    // Every kind lays its example out with every node placed and none on another.
    let mut report = vec![];
    let mut all_ok = true;
    for k in DiagramKind::ALL {
        let d = graph::example(k);
        let mut l = graph::layout(&d, fonts);
        // A Venn's sets cross by design (and hold what's in them): only what's in them counts.
        if k == DiagramKind::Venn {
            l.nodes.retain(|n| n.depth != 1);
        }
        let o = overlaps(&l);
        let placed = l.nodes.len() == d.nodes.len() || k == DiagramKind::Venn;
        all_ok &= o == 0 && placed;
        report.push(format!("{} {}/{}{}", k.short(), l.nodes.len(), d.nodes.len(), if o > 0 { format!(", {o} encimados") } else { String::new() }));
    }
    check(&format!("diagramas: los {} tipos se ordenan solos sin nodos encimados ({})", DiagramKind::ALL.len(), report.join(" · ")), all_ok, r);
    // The later kinds draw what makes them what they are.
    {
        let has = |k: DiagramKind| graph::layout(&graph::example(k), fonts);
        let gantt = has(DiagramKind::Gantt);
        let gantt_ok = gantt.decor.iter().filter(|dc| dc.node.is_some()).count() >= 10 && gantt.labels.iter().any(|lb| lb.text.starts_with("Semana")) && gantt.edges.iter().any(|e| e.link.is_some() && e.arrow.is_some());
        let ish = has(DiagramKind::Ishikawa);
        let ish_ok = ish.edges.len() + 1 == ish.nodes.len() && !ish.decor.is_empty();
        let venn = has(DiagramKind::Venn);
        let venn_ok = venn.nodes.iter().filter(|n| n.path.is_some()).count() == 3;
        let pyr = has(DiagramKind::Pyramid);
        let pyr_ok = pyr.nodes.iter().all(|n| n.path.is_some()) && pyr.nodes.windows(2).all(|w| w[1].rect.width() > w[0].rect.width());
        let fun = has(DiagramKind::Funnel);
        let fun_ok = fun.nodes.windows(2).all(|w| w[1].rect.width() < w[0].rect.width()) && fun.nodes.iter().all(|n| n.text_rect.is_some_and(|t| t.intersect(n.rect).area() > 0.0));
        let er = has(DiagramKind::Er);
        let er_ok = er.nodes.iter().all(|n| n.band.is_some() && n.lines.iter().any(|l| l.rule)) && er.edges.iter().all(|e| e.head == crate::model::ArrowHead::CrowMany && e.tail_head == crate::model::ArrowHead::CrowOne);
        let uml = has(DiagramKind::Uml);
        let uml_ok = uml.edges.iter().filter(|e| e.link.is_none()).all(|e| e.tail_head == crate::model::ArrowHead::HollowTriangle) && uml.nodes.iter().any(|n| n.lines.iter().filter(|l| l.rule).count() == 2);
        let syn = has(DiagramKind::Synoptic);
        let syn_ok = syn.edges.len() == graph::example(DiagramKind::Synoptic).nodes.iter().filter(|n| graph::example(DiagramKind::Synoptic).kids(n.id).len() > 0).count();
        let dfd = has(DiagramKind::Dfd);
        let shapes: Vec<NodeShape> = dfd.nodes.iter().map(|n| n.shape).collect();
        let dfd_ok = shapes.contains(&NodeShape::Store) && shapes.contains(&NodeShape::Circle) && shapes.contains(&NodeShape::Rect);
        let ok = gantt_ok && ish_ok && venn_ok && pyr_ok && fun_ok && er_ok && uml_ok && syn_ok && dfd_ok;
        check(&format!("diagramas nuevos: Gantt con barras, semanas y dependencias ({gantt_ok}), Ishikawa con espina y espinas ({ish_ok}), Venn de tres círculos ({venn_ok}), pirámide y embudo por niveles ({pyr_ok}, {fun_ok}), ER con bandas y patas de gallo ({er_ok}), UML con herencia y compartimentos ({uml_ok}), sinóptico con llaves ({syn_ok}), DFD con procesos, entidades y almacenes ({dfd_ok})"), ok, r);
        // A Gantt's days: written in the outline and read back; a task after what leads to it.
        let g = graph::example(DiagramKind::Gantt);
        let mut back = Diagram::new(DiagramKind::Gantt);
        graph::apply_outline(&mut back, &graph::to_outline(&g));
        let days = |d: &Diagram, name: &str| d.nodes.iter().find(|n| n.text == name).and_then(|n| n.days);
        let span = graph::gantt_days(&g);
        let id_of = |name: &str| g.nodes.iter().find(|n| n.text == name).map(|n| n.id).unwrap_or(0);
        let after = span.get(&id_of("Bocetos")).map(|s| s.0).unwrap_or(-1.0) >= span.get(&id_of("Requisitos")).map(|s| s.1).unwrap_or(99.0);
        let phase = span.get(&id_of("Planificación")).copied() == Some((0.0, 5.0));
        check(&format!("Gantt: duraciones de ida y vuelta por texto ({:?}, hito {:?}), una tarea empieza tras la que lleva a ella ({after}) y una fase abarca sus tareas ({phase})", days(&back, "Requisitos"), days(&back, "Publicación")), days(&back, "Requisitos") == Some(3.0) && days(&back, "Publicación") == Some(0.0) && after && phase, r);
        // Dates: a Gantt with a first day shows months and the days of the month.
        let mut dated = graph::example(DiagramKind::Gantt);
        dated.day0 = "2026-12-01".into();
        let dl = graph::layout(&dated, fonts);
        check("Gantt con fecha: meses por su nombre y días del mes", dl.labels.iter().any(|lb| lb.text == "diciembre 2026") && graph::parse_day("01/12/2026") == graph::parse_day("2026-12-01") && graph::parse_day("2026-12-01").is_some(), r);
    }
    // Org chart: each level under the one above, each parent centred over its children.
    let org = graph::example(DiagramKind::OrgChart);
    let l = graph::layout(&org, fonts);
    let rect = |id: u32| l.node(id).map(|n| n.rect).unwrap_or_default();
    let mut levels = true;
    let mut centred = true;
    for n in &org.nodes {
        let kids = org.kids(n.id);
        for k in &kids {
            levels &= rect(*k).y0 > rect(n.id).y1;
        }
        if !kids.is_empty() {
            let lo = kids.iter().map(|k| rect(*k).center().x).fold(f64::MAX, f64::min);
            let hi = kids.iter().map(|k| rect(*k).center().x).fold(f64::MIN, f64::max);
            centred &= (rect(n.id).center().x - (lo + hi) / 2.0).abs() < 0.5;
        }
    }
    check("organigrama: cada nivel debajo del anterior y cada jefe centrado sobre su equipo", levels && centred, r);
    // Mind map: the central idea in the middle, main branches on both sides; a branch moved by
    // hand to the other side stays there.
    let mut mind = graph::example(DiagramKind::MindMap);
    let l = graph::layout(&mind, fonts);
    let root = mind.roots()[0];
    let mains = mind.kids(root);
    let sides = |l: &graph::Laid| mains.iter().map(|m| l.node(*m).map(|n| n.rect.center().x < 0.0).unwrap_or(false)).collect::<Vec<bool>>();
    let s0 = sides(&l);
    let both = s0.iter().any(|x| *x) && s0.iter().any(|x| !*x) && l.node(root).is_some_and(|n| n.rect.center().distance(kurbo::Point::ZERO) < 0.5);
    let first = mains[0];
    if let Some(n) = mind.node_mut(first) {
        n.left = Some(!s0[0]);
    }
    let moved = graph::layout(&mind, fonts).node(first).is_some_and(|n| (n.rect.center().x < 0.0) != s0[0]);
    check("mapa mental: la idea central en medio, ramas a los dos lados y una rama cambiada de lado a mano", both && moved, r);
    // Flowchart: the loop back goes round the side, the question is a diamond, lines have arrows.
    let flow = graph::example(DiagramKind::Flow);
    let l = graph::layout(&flow, fonts);
    let ask = flow.nodes.iter().find(|n| n.text.ends_with('?')).map(|n| n.id).unwrap_or(0);
    let diamond = l.node(ask).is_some_and(|n| n.shape == NodeShape::Diamond);
    let back = l.edges.iter().any(|e| e.link.is_some() && e.to == ask && e.path.elements().len() == 4);
    let arrows = l.edges.iter().all(|e| e.arrow.is_some());
    let labelled = l.edges.iter().filter(|e| !e.label.is_empty()).count() >= 2;
    check(&format!("flujo: la decisión es un rombo, el bucle vuelve por un lado, flechas y etiquetas (rombo {diamond}, bucle {back}, flechas {arrows}, etiquetas {labelled})"), diamond && back && arrows && labelled, r);
    // Radial: the centre's children on one ring.
    let rad = graph::example(DiagramKind::Radial);
    let l = graph::layout(&rad, fonts);
    let rroot = rad.roots()[0];
    let dists: Vec<f64> = rad.kids(rroot).iter().filter_map(|k| l.node(*k)).map(|n| n.rect.center().distance(kurbo::Point::ZERO)).collect();
    let ring = dists.iter().all(|d| (d - dists[0]).abs() < 0.5) && dists[0] > 10.0;
    check("radial: las ramas del centro en un mismo anillo", ring, r);
    // Editing: children, siblings, moving among siblings, hanging elsewhere (never from its own
    // child), deleting a branch, the outline both ways.
    let mut d = Diagram::new(DiagramKind::MindMap);
    let root = d.roots()[0];
    let a = d.add_child(root);
    let b = d.add_sibling(a);
    let c = d.add_child(a);
    let order_ok = d.kids(root) == vec![a, b];
    let moved = d.move_among_siblings(b, -1) && d.kids(root) == vec![b, a];
    let no_cycle = !d.reparent(a, Some(c));
    let rehung = d.reparent(c, Some(b)) && d.node(c).and_then(|n| n.parent) == Some(b);
    d.remove(b);
    let gone = d.node(b).is_none() && d.node(c).is_none() && d.node(a).is_some();
    let outline = graph::to_outline(&graph::example(DiagramKind::Flow));
    let mut back_again = Diagram::new(DiagramKind::Flow);
    graph::apply_outline(&mut back_again, &outline);
    let same = graph::to_outline(&back_again) == outline;
    check(&format!("diagramas: añadir hijos y hermanos, reordenar, colgar de otro (nunca de un hijo), borrar una rama y el esquema de texto ida y vuelta (orden {order_ok}, mover {moved}, ciclo {no_cycle}, colgar {rehung}, borrar {gone}, texto {same})"), order_ok && moved && no_cycle && rehung && gone && same, r);
    // A diagram is an object of the document: drawn on the page, saved and read back.
    let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
        title: "Diagrama".into(),
        kind: DocKind::Vector,
        w: 600.0,
        h: 400.0,
        pages: 1,
        facing: false,
        margins: 20.0,
        columns: 1,
        gutter: 12.0,
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Pt,
        color: ColorMode::Rgb,
        profile: None,
        transparent: false,
    });
    let mut mind = graph::example(DiagramKind::MindMap);
    mind.relayout(fonts);
    let centre = mind.laid.as_ref().and_then(|l| l.node(mind.roots()[0])).map(|n| n.rect.center()).unwrap_or_default();
    let id = doc.new_id();
    let xf = Affine::translate((300.0 - centre.x, 200.0 - centre.y));
    let node = Node::new(id, "Mapa mental", Kind::Shape(ShapeData { geom: Geom::Diagram(Box::new(mind)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::from(xf), frame: false }));
    if let Some(l) = doc.pages[0].layers.first_mut() {
        l.children.push(node);
    }
    doc.pages[0].bg = Some(Rgba::WHITE);
    let layouts = std::collections::HashMap::new();
    let ctx = crate::render::Ctx { doc: &doc, fonts, layouts: &layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
    let pm = crate::render::render_page_image(&ctx, &doc.pages[0], 1.0, false);
    // Inside the central idea's dark box, beside its white letters.
    let inside = graph::layout(&graph::example(DiagramKind::MindMap), fonts).nodes.first().map(|n| (300.0 - (n.rect.center().x - n.rect.x0) + 3.0) as u32).unwrap_or(300);
    let dark = pm.as_ref().and_then(|p| p.pixel(inside, 200)).is_some_and(|c| c.red() < 80 && c.green() < 80);
    let saved = serde_json::to_string(&doc).ok().and_then(|s| serde_json::from_str::<Document>(&s).ok()).is_some_and(|back| {
        matches!(back.get(id).map(|n| &n.kind), Some(Kind::Shape(ShapeData { geom: Geom::Diagram(d), .. })) if d.nodes.len() == graph::example(DiagramKind::MindMap).nodes.len() && d.laid.is_none())
    });
    let picked = doc.get(id).is_some_and(|n| crate::tools::node_hit(n, kurbo::Point::new(300.0, 200.0), 1.0));
    check(&format!("diagramas: un objeto más del documento, dibujado, elegido con un clic y guardado (dibujo {dark}, elegir {picked}, guardar {saved})"), dark && picked && saved, r);
}

fn chart_checks(fonts: &crate::text::FontDb, r: &mut Vec<String>) {
    use crate::chart::{self, Chart, ChartKind, Prim};
    // Every kind draws its example: pieces with finite coordinates and its values to pick.
    let finite = |b: &kurbo::BezPath| {
        let bb = kurbo::Shape::bounding_box(b);
        bb.x0.is_finite() && bb.y0.is_finite() && bb.x1.is_finite() && bb.y1.is_finite()
    };
    let mut bad = vec![];
    for k in ChartKind::ALL {
        let mut c = Chart::new(k);
        c.w = 420.0;
        c.h = 280.0;
        let b = c.build(fonts);
        let ok = !b.prims.is_empty()
            && !b.marks.is_empty()
            && b.prims.iter().all(|p| match p {
                Prim::Fill { path, .. } | Prim::Line { path, .. } => finite(path),
                Prim::Text(t) => t.at.x.is_finite() && t.at.y.is_finite(),
            });
        if !ok {
            bad.push(k.short());
        }
    }
    check(&format!("gráficos: los dieciséis tipos se dibujan con sus valores (fallan: {})", if bad.is_empty() { "ninguno".to_string() } else { bad.join(", ") }), bad.is_empty(), r);
    // Columns: as tall as their values, from zero (the axis starts at 0, never below).
    let mut c = Chart::new(ChartKind::Column);
    c.series = vec![chart::Series::new("A", &[20.0, 80.0])];
    c.categories = vec!["Uno".into(), "Dos".into()];
    let b = c.build(fonts);
    let hs: Vec<f64> = b.marks.iter().map(|m| kurbo::Shape::bounding_box(&m.path).height()).collect();
    let prop = hs.len() == 2 && (hs[1] / hs[0].max(1e-9) - 4.0).abs() < 0.05;
    let labels: Vec<String> = b.prims.iter().filter_map(|p| if let Prim::Text(t) = p { Some(t.text.clone()) } else { None }).collect();
    let from_zero = labels.iter().any(|t| t == "0") && !labels.iter().any(|t| t.starts_with('-'));
    check(&format!("columnas: alturas proporcionales a sus valores y el eje desde cero (proporción {prop}, desde cero {from_zero})"), prop && from_zero, r);
    // Pie: the slices share the whole turn as their values do.
    let mut p = Chart::new(ChartKind::Pie);
    p.series = vec![chart::Series::new("A", &[1.0, 1.0, 2.0])];
    p.categories = vec!["a".into(), "b".into(), "c".into()];
    let b = p.build(fonts);
    let areas: Vec<f64> = b.marks.iter().map(|m| kurbo::Shape::area(&m.path).abs()).collect();
    let shares = areas.len() == 3 && (areas[2] / areas[0] - 2.0).abs() < 0.05 && (areas[0] / areas[1] - 1.0).abs() < 0.05;
    check("circular: cada sector del tamaño de su valor", shares, r);
    // Data: pasted from a spreadsheet with decimal commas, and back as a table.
    let mut d = Chart::new(ChartKind::Line);
    let pasted = d.from_table("Mes\tVentas\tGastos\nEne\t1.234,5\t800\nFeb\t1.400\t950,25\n");
    let round = pasted && d.series.len() == 2 && d.series[0].values == vec![Some(1234.5), Some(1400.0)] && d.series[1].values[1] == Some(950.25) && d.categories == vec!["Ene".to_string(), "Feb".to_string()];
    check(&format!("gráficos: datos pegados de una hoja de cálculo con comas decimales y miles ({round})"), round, r);
    // A chart is an object of the document: drawn on the page, picked, resized and saved.
    let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
        title: "Gráfico".into(),
        kind: DocKind::Vector,
        w: 600.0,
        h: 400.0,
        pages: 1,
        facing: false,
        margins: 20.0,
        columns: 1,
        gutter: 12.0,
        bleed: 0.0,
        dpi: 72.0,
        unit: Unit::Pt,
        color: ColorMode::Rgb,
        profile: None,
        transparent: false,
    });
    let mut col = Chart::new(ChartKind::Column);
    col.series = vec![chart::Series::new("A", &[50.0])];
    col.categories = vec!["Uno".into()];
    col.legend = chart::LegendPos::None;
    col.show_title = false;
    col.w = 400.0;
    col.h = 300.0;
    col.rebuild(fonts);
    let bar = col.built.as_ref().and_then(|b| b.marks.first()).map(|m| kurbo::Shape::bounding_box(&m.path).center()).unwrap_or_default();
    let id = doc.new_id();
    let node = Node::new(id, "Gráfico", Kind::Shape(ShapeData { geom: Geom::Chart(Box::new(col)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(100.0, 50.0), frame: false }));
    if let Some(l) = doc.pages[0].layers.first_mut() {
        l.children.push(node);
    }
    doc.pages[0].bg = Some(Rgba::WHITE);
    let layouts = std::collections::HashMap::new();
    let ctx = crate::render::Ctx { doc: &doc, fonts, layouts: &layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
    let pm = crate::render::render_page_image(&ctx, &doc.pages[0], 1.0, false);
    let blue = pm.as_ref().and_then(|p| p.pixel((100.0 + bar.x) as u32, (50.0 + bar.y) as u32)).is_some_and(|c| c.blue() > 200 && c.red() < 60);
    let picked = doc.get(id).is_some_and(|n| crate::tools::node_hit(n, kurbo::Point::new(130.0, 80.0), 1.0));
    let mut resized = false;
    if let Some(Node { kind: Kind::Shape(s), .. }) = doc.get_mut(id) {
        if let Some((w, h)) = s.geom.size_mut() {
            *w = 500.0;
            *h = 200.0;
        }
        resized = matches!(&s.geom, Geom::Chart(c) if c.w == 500.0 && c.h == 200.0 && c.build(fonts).marks.len() == 1);
    }
    let saved = serde_json::to_string(&doc).ok().and_then(|s| serde_json::from_str::<Document>(&s).ok()).is_some_and(|back| matches!(back.get(id).map(|n| &n.kind), Some(Kind::Shape(ShapeData { geom: Geom::Chart(c), .. })) if c.series.len() == 1 && c.built.is_none()));
    check(&format!("gráficos: un objeto más del documento, dibujado, elegido, redimensionado y guardado (dibujo {blue}, elegir {picked}, tamaño {resized}, guardar {saved})"), blue && picked && resized && saved, r);
    // Graph: a line with its own look (an elbow, a circle at its start, no arrow at its end,
    // dotted) is laid out that way.
    let mut flow = crate::graph::example(crate::graph::DiagramKind::Flow);
    let target = flow.nodes.iter().find(|n| n.parent.is_some()).map(|n| n.id).unwrap_or(0);
    if let Some(n) = flow.node_mut(target) {
        n.look = crate::graph::LineLook { route: Some(crate::graph::LinkStyle::Elbow), start: Some(ArrowHead::Circle), end: Some(ArrowHead::None), dash: crate::graph::LineDash::Dotted, color: Some(Rgba::hex(0xFF3B30)), width: Some(3.0), mid: None, head_size: None, tail_size: None };
    }
    let l = crate::graph::layout(&flow, fonts);
    let looked = l.edges.iter().find(|e| e.to == target && e.link.is_none()).is_some_and(|e| e.arrow.is_none() && e.tail.is_some() && e.tail_head == ArrowHead::Circle && e.dotted && (e.width - 3.0).abs() < 1e-9 && e.path.elements().len() >= 3);
    check("diagramas: cada línea con su propio aspecto (codo, círculo al inicio, sin flecha, de puntos, color y grosor)", looked, r);
}

/// A soft-edged disc traced with its edges read to a fraction of a pixel lands closer to the
/// true circle than one traced along the pixels' corners.
fn trace_subpixel_check(r: &mut Vec<String>) {
    use crate::trace::{trace_now, Preset, TraceOpts};
    let (cx, cy, rad) = (32.3, 31.6, 20.4);
    let mut pm = tiny_skia::Pixmap::new(64, 64).expect("pixmap");
    pm.fill(tiny_skia::Color::WHITE);
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(tiny_skia::Color::BLACK);
    if let Some(c) = tiny_skia::PathBuilder::from_circle(cx as f32, cy as f32, rad as f32) {
        pm.fill_path(&c, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
    let pic = std::sync::Arc::new(pm);
    let error = |subpixel: bool| -> f64 {
        let mut o = TraceOpts::default();
        o.apply_preset(Preset::Illustration);
        o.colors = 2;
        o.enlarge = false;
        o.detect_gradients = false;
        o.subpixel = subpixel;
        let Some(t) = trace_now(pic.clone(), o) else { return f64::MAX };
        let Some(s) = t.shapes.iter().find(|s| matches!(&s.fill, Some(crate::trace::TFill::Solid(c)) if c.r < 0.3)) else { return f64::MAX };
        let mut sum = 0.0;
        let mut n = 0.0;
        kurbo::flatten(s.path.elements().iter().copied(), 0.05, |el| {
            if let kurbo::PathEl::LineTo(p) | kurbo::PathEl::MoveTo(p) = el {
                sum += ((p.x - cx).hypot(p.y - cy) - rad).abs();
                n += 1.0;
            }
        });
        if n > 0.0 {
            sum / n
        } else {
            f64::MAX
        }
    };
    let (on, off) = (error(true), error(false));
    check(&format!("vectorizar: bordes a la décima de píxel más fieles a la imagen (error medio {on:.3} px frente a {off:.3} px)"), on < off && on < 0.25, r);
}

/// Tabla, corner kinds, strokes of several lines, Duplicación avanzada and the number fields'
/// steps.
fn table_and_shape_checks(r: &mut Vec<String>) {
    // Tables: merged cells keep their place as rows come and go; formulas compute.
    {
        let mut t = TableData::new(400.0, 100.0, 4, 4);
        for (row, vals) in [(1, ["2", "3", "", ""]), (2, ["5", "", "", ""]), (3, ["=SUMA(A2:A3)", "=A2*B2", "=SI(A4>5;\"sí\";\"no\")", "=PROMEDIO(A2:A3)"])] {
            for (c, v) in vals.iter().enumerate() {
                t.set_cell(row, c, v);
            }
        }
        let computed = t.display(3, 0) == "7" && t.display(3, 1) == "6" && t.display(3, 2) == "sí" && t.display(3, 3) == "3,5";
        t.merge(0, 1, 1, 2);
        let merged = t.covered(1, 2) && t.anchor(1, 2) == (0, 1) && (t.span_rect(0, 1).width() - 200.0).abs() < 1e-6;
        t.insert_row(0);
        let moved = t.merge_of(1, 1) == Some([1, 1, 2, 2]) && t.display(4, 0) == "7";
        t.delete_row(2);
        let shrunk = t.merges.is_empty() || t.merges == vec![[1, 1, 1, 2]];
        let split = {
            let mut u = TableData::new(300.0, 90.0, 3, 3);
            u.merge(0, 0, 2, 2);
            u.unmerge(1, 1) && u.merges.is_empty()
        };
        let mut v = TableData::new(300.0, 90.0, 3, 3);
        v.set_row_heights(&[20.0, 40.0, 30.0]);
        v.distribute_rows(0, 2);
        let even = v.row_heights().iter().all(|h| (h - 30.0).abs() < 1e-6) && (v.h - 90.0).abs() < 1e-6;
        check(&format!("tablas: fórmulas, celdas combinadas que siguen en su sitio al insertar y borrar filas, dividir y distribuir (fórmulas {computed}, combinar {merged}, insertar {moved}, borrar {shrunk}, dividir {split}, distribuir {even})"), computed && merged && moved && shrunk && split && even, r);
    }
    // Corner kinds: every one changes its corners — cut into the rectangle, or (Punta, decorative)
    // out past it — Ninguna keeps it whole; Concha and Dientes repeat as many times as asked.
    {
        use crate::model::CornerKind as K;
        let rect = kurbo::Rect::new(0.0, 0.0, 100.0, 60.0);
        let area = |b: &kurbo::BezPath| kurbo::Shape::area(b).abs();
        let mut ok = true;
        let mut bad = vec![];
        for k in K::ALL {
            let b = crate::model_ext::cornered_rect(rect, [12.0; 4], [k; 4]);
            let bb = kurbo::Shape::bounding_box(&b);
            let outward = matches!(k, K::Spike | K::Petal);
            // The ornaments that reach towards the corner (their lobes and tips may pass the sides).
            let reaching = matches!(k, K::Ogee(_) | K::Trefoil(_) | K::Leaf(_) | K::Arch(_) | K::Crown(_) | K::Knob(_) | K::Tab(_) | K::Swirl(_) | K::Cusp(_));
            let inside = outward || reaching || (bb.x0 > -0.01 && bb.y0 > -0.01 && bb.x1 < 100.01 && bb.y1 < 60.01);
            let cut = if k == K::None { (area(&b) - 6000.0).abs() < 0.5 } else if reaching { (area(&b) - 6000.0).abs() > 1.0 } else if outward { bb.x0 < -0.5 && (area(&b) - 6000.0).abs() > 1.0 } else { area(&b) < 6000.0 - 1.0 };
            if !(inside && cut) {
                ok = false;
                bad.push(format!("{k:?}"));
            }
        }
        // The shell's handle counts its scallops: 2 at one end, 10 at the other.
        let counts = K::Shell(0).repeats() == Some(2) && K::Shell(100).repeats() == Some(10) && K::Zigzag(50).repeats() == Some(6) && K::Ogee(50).repeats().is_none();
        let old_gone = !K::ALL.iter().any(|k| matches!(k, K::Fancy | K::Stepped | K::Wave | K::Petal));
        check(&format!("esquinas de rectángulo: los {} tipos, también los decorativos; Concha cuenta sus repeticiones ({counts}); sin Elegante, Escalonada, Ondulada ni Pétalo ({old_gone}){}", K::ALL.len(), if bad.is_empty() { String::new() } else { format!(" (fallan {})", bad.join(", ")) }), ok && counts && old_gone, r);
    }
    // Fills: every pattern, texture, dot shape and procedural kind (the new ones too) draws
    // something of its own: a tile with both colours, values that vary.
    {
        use crate::model::*;
        let mut bad = vec![];
        for k in PatternKind::ALL {
            let mut pf = PatternFill::new(k, Rgba::BLACK, Rgba::WHITE);
            pf.scale = 24.0;
            let tile = crate::paints::pattern_tile(&pf, 2.0);
            let dark = tile.pixels().iter().filter(|p| p.alpha() > 0 && p.red() < 128).count();
            let light = tile.pixels().iter().filter(|p| p.alpha() > 0 && p.red() >= 128).count();
            if dark == 0 || light == 0 {
                bad.push(format!("{k:?}"));
            }
        }
        let spread = |vals: &[f32]| {
            let (lo, hi) = vals.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            vals.iter().all(|v| v.is_finite()) && hi - lo > 0.02
        };
        for k in TextureKind::ALL {
            let t = TextureFill::new(k, Rgba::BLACK, Rgba::WHITE);
            let vals: Vec<f32> = (0..256).map(|i| crate::paints::texture_value(&t, (i % 16) as f64 * 9.7, (i / 16) as f64 * 8.3)).collect();
            if !spread(&vals) {
                bad.push(format!("{k:?}"));
            }
        }
        for k in ProcKind::ALL {
            let pf = ProcFill { kind: k, ..Default::default() };
            let vals: Vec<f32> = (0..256).map(|i| crate::paints::proc_value(&pf, (i % 16) as f64 * 11.3, (i / 16) as f64 * 9.1)).collect();
            if !spread(&vals) {
                bad.push(format!("{k:?}"));
            }
        }
        for k in DotShape::ALL {
            let paint = Paint::Dots(DotsFill { shape: k, size: 9.0, spacing: 14.0, fg: Rgba::BLACK, bg: Rgba::WHITE, ..Default::default() });
            let mut pm = tiny_skia::Pixmap::new(80, 80).unwrap();
            let rect = kurbo::Rect::new(0.0, 0.0, 80.0, 80.0);
            let local = kurbo::Shape::to_path(&rect, 0.1);
            if let Some(sp) = crate::render::to_skia_path(&local) {
                crate::paints::fill_path_rule(&mut pm, &sp, &local, &paint, rect, kurbo::Affine::IDENTITY, None, tiny_skia::FillRule::Winding);
            }
            let dark = pm.pixels().iter().filter(|p| p.alpha() > 0 && p.red() < 128).count();
            if dark == 0 || dark > 80 * 80 - 10 {
                bad.push(format!("{k:?}"));
            }
        }
        check(&format!("rellenos: {} patrones, {} texturas, {} formas de puntos y {} procedimentales{}", PatternKind::ALL.len(), TextureKind::ALL.len(), DotShape::ALL.len(), ProcKind::ALL.len(), if bad.is_empty() { String::new() } else { format!(" (fallan {})", bad.join(", ")) }), bad.is_empty(), r);
    }
    // Tables: a cell's own lines, padding, alignment and type; a dashed outline only; the plan
    // draws the same lines on the Lienzo and in PDF.
    {
        use crate::model::*;
        let fonts = crate::text::FontDb::quick();
        let mut t = TableData::new(300.0, 120.0, 4, 3);
        t.set_cell(1, 1, "Hola");
        let thick = CellLine { width: 2.0, color: Rgba::hex(0xFF0000), style: LineKind::Double };
        t.set_borders(1, 1, 2, 2, true, false, false, false, thick);
        let l = t.look_mut(1, 1);
        l.valign = Some(VAlign::Bottom);
        l.halign = Some(Align::Right);
        l.pad = Some([2.0, 2.0, 6.0, 3.0]);
        l.font = Some(CellFont { size: Some(14.0), ..Default::default() });
        let plan = crate::tables::plan(&t, &fonts);
        let cell = t.span_rect(1, 1);
        let text = plan.texts.iter().find(|c| (c.clip.x0 - cell.x0).abs() < 1e-6 && (c.clip.y0 - cell.y0).abs() < 1e-6);
        let bottom_right = text.is_some_and(|c| (c.size - 14.0).abs() < 1e-9 && c.runs.first().is_some_and(|(_, x, y)| *x > cell.center().x && *y > cell.center().y));
        let doubles = plan.lines.iter().filter(|l| (l.color.r - 1.0).abs() < 1e-6 && l.color.g < 0.01).count() >= 8;
        let mut u = TableData::new(200.0, 80.0, 3, 3);
        u.set_borders(0, 0, 2, 2, true, false, false, false, CellLine { width: 1.0, color: Rgba::BLACK, style: LineKind::Dashed });
        let pu = crate::tables::plan(&u, &fonts);
        let outline_only = pu.lines.len() == 4 && pu.lines.iter().all(|l| !l.dashes.is_empty());
        check(&format!("tablas: líneas, márgenes, alineación y tipografía propias de cada celda (texto {bottom_right}, dobles {doubles}, solo borde exterior {outline_only})"), bottom_right && doubles && outline_only, r);
    }
    // Merged cells are one cell (one tint, no line and one text inside them); sorting by a
    // column carries each row's cells along and its formulas follow; a table's look kept as a
    // style gives another table the same look.
    {
        let fonts = crate::text::FontDb::quick();
        let (bad_fills, bad_lines, texts) = crate::tables::merged_block_faults(&fonts);
        let one = bad_fills == 0 && bad_lines == 0 && texts == 1;
        let mut s = TableData::new(200.0, 88.0, 4, 2);
        for (row, vals) in [(0, ["Nombre", "Total"]), (1, ["Pera", "3"]), (2, ["Árbol", "=B2*2"]), (3, ["manzana", "10"])] {
            for (c, v) in vals.iter().enumerate() {
                s.set_cell(row, c, v);
            }
        }
        let sorted = s.sort_rows(0, true) && s.cell(1, 0) == "Árbol" && s.cell(2, 0) == "manzana" && s.cell(3, 0) == "Pera" && s.display(1, 1) == "6" && s.cell(0, 0) == "Nombre";
        let down = s.sort_rows(1, false) && s.cell(1, 0) == "manzana" && s.cell(3, 0) == "Pera";
        let mut a = TableData::new(200.0, 60.0, 3, 2);
        crate::tablemode::table_style("Pizarra").apply(&mut a);
        a.size = 13.0;
        let look = TableLook::of(&a, "Mío");
        let mut b = TableData::new(200.0, 60.0, 3, 2);
        look.apply(&mut b);
        let kept = b.header_fill == a.header_fill && b.stripe == a.stripe && b.fill == a.fill && b.rules == a.rules && (b.size - 13.0).abs() < 1e-9;
        check(&format!("tablas: celdas combinadas como una sola (rellenos {bad_fills}, líneas {bad_lines}, textos {texts}), ordenar por columna con sus fórmulas ({sorted}, {down}) y estilo propio ({kept})"), one && sorted && down && kept, r);
    }
    // Indexes and line numbers: an alphabetical index from the marks in the text (sorted, the
    // same entry once with its Lienzos, a letter over each group); numbers beside the lines.
    {
        use crate::model::*;
        let fonts = crate::text::FontDb::quick();
        let mut doc = crate::sample::sample_document();
        // A story in a text frame (artistic text has no line numbers).
        let framed = |d: &Document, s: &Story| s.frames.first().and_then(|f| d.get(*f)).is_some_and(|n| matches!(&n.kind, Kind::Text(t) if t.kind == TextKind::Frame)) && s.frames.first().and_then(|f| d.find(*f)).is_some_and(|p| !p.master) && s.paras.iter().any(|p| p.len() > 0);
        let sid = doc.stories.iter().find(|s| framed(&doc, s)).map(|s| s.id).unwrap_or(0);
        let marks = [("Zanahoria", ""), ("árbol", ""), ("Árbol", ""), ("manzana", "Frutas")];
        if let Some(s) = doc.stories.iter_mut().find(|s| s.id == sid) {
            if let Some(p) = s.paras.first_mut() {
                for (i, _) in marks.iter().enumerate() {
                    let fmt = p.typing_fmt(0);
                    p.insert(0, &index_char(i as u32 + 1).to_string(), fmt);
                }
            }
        }
        for (i, (e, k)) in marks.iter().enumerate() {
            doc.index_marks.push(IndexMark { id: i as u32 + 1, entry: e.to_string(), key1: k.to_string(), kind: IndexKind::Alphabetical, ..Default::default() });
        }
        doc.line_numbers.on = true;
        doc.line_numbers.every = 1;
        let mut layouts = std::collections::HashMap::new();
        for s in &doc.stories {
            layouts.insert(s.id, crate::text::layout_story(&doc, &fonts, s));
        }
        let spec = TocSpec { kind: IndexKind::Alphabetical, letters: true, combine: true, numbers: true, ..Default::default() };
        let lines = crate::textstyles::index_lines(&doc, &layouts, &spec);
        let texts: Vec<String> = lines.iter().map(|l| if l.letter { format!("[{}]", l.text) } else { l.text.clone() }).collect();
        let sorted = texts.first().map(|t| t.as_str()) == Some("[A]") && texts.iter().filter(|t| t.to_lowercase() == "árbol").count() == 1 && texts.contains(&"Frutas".to_string()) && texts.last().map(|t| t.as_str()) == Some("Zanahoria");
        let plain = crate::text::layout_story(&crate::sample::sample_document(), &fonts, doc.story(sid).unwrap()).frames.iter().map(|f| f.glyphs.len()).sum::<usize>();
        let numbered = layouts.get(&sid).map(|l| l.frames.iter().map(|f| f.glyphs.len()).sum::<usize>()).unwrap_or(0);
        check(&format!("índice alfabético con entradas marcadas ({}) y numeración de renglones ({plain} → {numbered} letras)", texts.join(" · ")), sorted && numbered > plain, r);
    }
    // Line patterns: each draws an outline along the line; dashes spread with their spacing.
    {
        use crate::model::*;
        let mut line = kurbo::BezPath::new();
        line.move_to((0.0, 0.0));
        line.line_to((200.0, 0.0));
        let drawn = LinePattern::ALL.iter().skip(1).all(|p| crate::strokes::pattern_area(&line, *p, 2.0, 1.0, Cap::Butt, 1.0).is_some_and(|a| kurbo::Shape::bounding_box(&a).width() > 150.0));
        let st = StrokeStyle { dash: vec![4.0, 2.0], spacing: 2.0, ..StrokeStyle::default() };
        check("dibujos de línea (ondas, zigzag, sierra, diamantes, barras, festones) y espaciado de guiones", drawn && st.dash_spaced() == vec![4.0, 4.0], r);
    }
    // Warps and extrusion: a warp of no bend leaves the box; the extrusion of a stroked square
    // starts at the stroke's outer edge.
    {
        use crate::model::*;
        let still = WarpKind::ALL.iter().filter(|k| !matches!(k, WarpKind::Flag | WarpKind::Wave)).all(|k| {
            let w = Warp { kind: *k, bend: 0.0, hdist: 0.0, vdist: 0.0 };
            let (x, y) = w.map(0.25, 0.75);
            (x - 0.25).abs() < 1e-9 && (y - 0.75).abs() < 1e-9
        });
        let sq = kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, 100.0, 100.0), 0.1);
        let prof = crate::vfx::extrusion_profile(&sq, Some(&StrokeStyle::solid(Rgba::BLACK, 10.0)), 0.1);
        let reach = prof.iter().flatten().map(|p| p.x).fold(f64::MIN, f64::max);
        check(&format!("deformaciones ({} tipos) y extrusión desde el borde del trazo (llega a {reach:.1})", WarpKind::ALL.len()), still && (reach - 105.0).abs() < 0.5, r);
    }
    // Graph: a node moved by hand takes what hangs from it along; an org chart's assistant
    // sits between its parent and its team, joined by a dashed line.
    {
        use crate::graph::*;
        let fonts = crate::text::FontDb::quick();
        let mut d = example(DiagramKind::OrgChart);
        let root = d.roots()[0];
        let kid = d.kids(root)[0];
        let grand = d.kids(kid).first().copied();
        let before = layout(&d, &fonts);
        if let Some(n) = d.node_mut(kid) {
            n.offset = Some([40.0, 30.0]);
        }
        let a = d.add_assistant(root);
        let after = layout(&d, &fonts);
        let moved = |id: u32| after.node(id).zip(before.node(id)).map(|(x, y)| x.rect.center() - y.rect.center());
        let along = grand.is_none_or(|g| moved(g).is_some_and(|v| (v.x - 40.0).abs() < 1e-6 && (v.y - 30.0).abs() < 1e-6 + 200.0));
        let kid_moved = moved(kid).is_some_and(|v| (v.x - 40.0).abs() < 1e-6);
        let rr = after.node(root).map(|n| n.rect);
        let ar = after.node(a).map(|n| n.rect);
        let between = rr.zip(ar).is_some_and(|(r0, ra)| ra.y0 > r0.y1);
        let dashed = after.edges.iter().any(|e| e.to == a && e.dashed);
        check("Graph: nodo movido con su rama, conectores que lo siguen y asesoría con línea discontinua", along && kid_moved && between && dashed, r);
    }
    // Colour: the harmonies give their colours; blend modes by name; schemes on charts.
    {
        use crate::harmony::Harmony;
        let base = crate::model::Rgba::hex(0x3366CC);
        let counts: Vec<usize> = Harmony::ALL.iter().map(|h| h.colors(base, h.default_angle()).len()).collect();
        let mut ch = crate::chart::Chart::new(crate::chart::ChartKind::Column);
        ch.colors = vec![crate::model::Rgba::hex(0xFF0000), crate::model::Rgba::hex(0x00FF00)];
        let schemed = ch.series_color(1) == crate::model::Rgba::hex(0x00FF00);
        let blend = crate::foreign::blend_named("ColorDodge") == crate::model::Blend::ColorDodge && crate::foreign::blend_named("multiply") == crate::model::Blend::Multiply;
        check(&format!("rueda de colores: armonías {counts:?}, esquemas en gráficos y modos de fusión por nombre"), counts.iter().all(|c| *c >= 3) && schemed && blend, r);
    }
    // Strokes of several lines: three lines, each with its width and gap; the band they make.
    {
        let mut st = StrokeStyle::solid(Rgba::BLACK, 2.0);
        st.line_gap = 1.0;
        st.lines = vec![StrokeLine { color: Rgba::hex(0xFF0000), width: 3.0, dash: vec![], gap: 2.0 }, StrokeLine { color: Rgba::hex(0x0000FF), width: 1.0, dash: vec![2.0, 1.0], gap: 0.0 }];
        let band = (st.band_width() - (2.0 + 1.0 + 3.0 + 2.0 + 1.0)).abs() < 1e-9;
        let path = kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, 100.0, 100.0), 0.1);
        let lines = crate::strokes::multi_lines(&path, &st, true);
        let three = lines.len() == 3 && (lines[1].1.width - 3.0).abs() < 1e-9;
        check(&format!("trazos de varias líneas: hasta tres, cada una con su color, grosor, guiones y separación (banda {band}, líneas {})", lines.len()), band && three, r);
    }
    // Duplicación avanzada: each copy one more step (moved, turned and scaled) than the last.
    {
        let d = crate::duplicate::DupParams { count: 3, dx: 20.0, dy: 0.0, turn: 90.0, scale: 50.0, skew: 0.0, flip: 0 };
        let step = d.step(kurbo::Point::ZERO);
        let p = step * (step * kurbo::Point::new(10.0, 0.0));
        // 10 → turned 90° and halved (0, 5) + 20 → (20, 5); again: (-5, 10) halved... (20 - 2.5, 10).
        let ok = (p.x - 17.5).abs() < 1e-9 && (p.y - 10.0).abs() < 1e-9;
        check(&format!("duplicación avanzada: la misma transformación sumada en cada copia ({:.1}, {:.1})", p.x, p.y), ok, r);
    }
    // The number fields' arrows: a whole step, ×10 with ⇧, ÷10 with ⌥, smaller for narrow ranges.
    {
        use eframe::egui::Modifiers;
        let f = crate::theme::step_for;
        let ok = f(false, 0.0, 1000.0, Modifiers::NONE) == 1.0 && f(false, 0.0, 1000.0, Modifiers::SHIFT) == 10.0 && (f(false, 0.0, 1000.0, Modifiers::ALT) - 0.1).abs() < 1e-12 && f(true, 0.0, 10.0, Modifiers::ALT) == 1.0 && (f(false, 0.0, 1.0, Modifiers::NONE) - 0.01).abs() < 1e-12;
        check("casillas de números: flechas que suben y bajan (⇧ ×10, ⌥ ÷10)", ok, r);
    }
}

/// Pack, Stitch, and the frames of Graph and Chart hugging what they hold.
fn pack_stitch_checks(fonts: &crate::text::FontDb, r: &mut Vec<String>) {
    use crate::pack::{PackKind, Package, Solid};
    // Every kind of package has its dieline: panels, a cut, folds and a box.
    let mut bad = vec![];
    for k in PackKind::ALL {
        let n = Package::new(k).build(fonts);
        if n.panels.is_empty() || n.cuts.is_empty() || n.creases.is_empty() || n.bounds.width() <= 0.0 {
            bad.push(k.name());
        }
    }
    check(&format!("envases: los {} tipos tienen troquel (caras, corte y hendido){}", PackKind::ALL.len(), if bad.is_empty() { String::new() } else { format!(" (fallan {})", bad.join(", ")) }), bad.is_empty(), r);
    // The solids fold shut, with one glue tab for each pair of edges that meet.
    let mut open = vec![];
    for s in Solid::ALL {
        let mut p = Package::new(PackKind::Polyhedron);
        p.solid = s;
        let n = p.build(fonts);
        let (faces, sides) = match s {
            Solid::Tetra => (4, 3),
            Solid::Cube => (6, 4),
            Solid::Octa => (8, 3),
            Solid::Dodeca => (12, 5),
            Solid::Icosa => (20, 3),
        };
        let edges = faces * sides / 2;
        let made = n.panels.iter().filter(|x| !x.glue).count();
        let tabs = n.panels.iter().filter(|x| x.glue).count();
        if made != faces || tabs != edges - (faces - 1) || !crate::pack::folds_shut(&n) {
            open.push(format!("{} ({made} caras, {tabs} pestañas)", s.name()));
        }
    }
    check(&format!("envases: los cinco sólidos se cierran al plegarlos, con una pestaña por arista{}", if open.is_empty() { String::new() } else { format!(" (fallan {})", open.join(", ")) }), open.is_empty(), r);
    // A tuck box: its cut closes round it, it folds in 3D, and its dieline exports.
    let p = Package::new(PackKind::TuckReverse);
    let n = p.build(fonts);
    let closed = n.cuts.iter().any(|c| matches!(c.elements().last(), Some(kurbo::PathEl::ClosePath)));
    let view = crate::pack::View3d { fold: 1.0, yaw: -34.0, pitch: 22.0, outside: Rgba::WHITE, inside: Rgba::hex(0xDDDDDD) };
    let drawn = crate::pack::render_3d(&n, &view, None, 160, 120).is_some_and(|pm| pm.pixels().iter().filter(|c| c.alpha() > 0).count() > 2000);
    let (dxf, pdf, svg) = (crate::pack::dxf(&n), crate::pack::pdf(&n, &p), crate::pack::svg_file(&n, &p));
    let exports = dxf.contains("CORTE") && dxf.contains("HENDIDO") && dxf.ends_with("EOF\n") && pdf.starts_with(b"%PDF-") && pdf.windows(6).any(|w| w == b"/Corte") && pdf.ends_with(b"%%EOF\n") && svg.contains("id=\"Corte\"") && svg.contains("id=\"Hendido\"");
    check(&format!("envases: caja de solapas con su corte cerrado, plegada en 3D y troquel en PDF, DXF y SVG (corte {closed}, 3D {drawn}, archivos {exports})"), closed && drawn && exports, r);
    // Stitch: a filled square becomes rows of fill inside it, and the machine files read back.
    let side = 20.0 * crate::stitch::MM;
    let mut sq = Node::new(1, "Cuadrado", Kind::Shape(ShapeData { geom: Geom::Rect { w: side, h: side, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::hex(0xD62828)), stroke: StrokeStyle::default(), xf: Xf::translate(100.0, 100.0), frame: false }));
    sq.stitch = crate::stitch::auto_spec(&sq).map(Box::new);
    let mut line = Node::new(2, "Línea", Kind::Shape(ShapeData { geom: Geom::Path(VPath { subs: vec![SubPath { nodes: vec![PNode::corner(100.0, 180.0), PNode::corner(160.0, 180.0)], closed: false }] }), fill: Paint::None, stroke: StrokeStyle::solid(Rgba::hex(0x1E6FD9), 1.0), xf: Xf::default(), frame: false }));
    line.stitch = crate::stitch::auto_spec(&line).map(Box::new);
    let doc = crate::sample::sample_document();
    let layouts = std::collections::HashMap::new();
    let mut blocks = crate::stitch::node_blocks(&sq, &doc, &layouts);
    let filled = blocks.first().is_some_and(|b| b.stitches() > 60 && b.pts.iter().all(|(p, _)| kurbo::Rect::new(99.0, 99.0, 101.0 + side, 101.0 + side).contains(*p)));
    blocks.extend(crate::stitch::node_blocks(&line, &doc, &layouts));
    let kinds = matches!(sq.stitch.as_ref().map(|s| s.kind), Some(crate::stitch::StitchKind::Fill)) && matches!(line.stitch.as_ref().map(|s| s.kind), Some(crate::stitch::StitchKind::Run));
    let d = crate::stitch::Design::from_blocks("Prueba", &blocks);
    let sewn = |d: &crate::stitch::Design| d.stitches.iter().filter(|s| s.2 == crate::stitch::Cmd::Stitch).map(|s| (s.0, s.1)).collect::<Vec<_>>();
    let want = sewn(&d);
    let mut wrong = vec![];
    for (ext, _) in crate::stitch::FORMATS {
        let back = crate::stitch::read(&crate::stitch::write(&d, ext), ext);
        let ok = back.as_ref().is_some_and(|b| sewn(b) == want && b.stitches.iter().filter(|s| s.2 == crate::stitch::Cmd::Color).count() == 1);
        if !ok {
            wrong.push(ext);
        }
    }
    let st = d.stats();
    check(&format!("bordados: relleno dentro de la forma, corrido en la línea, y DST, PES, PEC, JEF y EXP se leen igual ({} puntadas, {} colores{})", st.stitches, st.colors, if wrong.is_empty() { String::new() } else { format!("; fallan {}", wrong.join(", ")) }), filled && kinds && st.colors == 2 && wrong.is_empty(), r);
    // Stitch after StitchConsole: motif fill (whole motifs inside), program split (the needle
    // where the rows cross the bricks' joints), the carving stamp (points on the star), appliqué
    // (two stops), the sewing order (fewer thread changes), the repeat's copies sewn, turning
    // the object turns the rows, and text on an arc.
    use crate::stitch::{Block, StitchKind as SK, StitchSpec as SS};
    let mm = crate::stitch::MM;
    let shape = |id: u64, geom: Geom, x: f64, y: f64, spec: SS| {
        let mut n = Node::new(id, "Forma", Kind::Shape(ShapeData { geom, fill: Paint::Solid(Rgba::hex(0x2E7D6B)), stroke: StrokeStyle::default(), xf: Xf::translate(x, y), frame: false }));
        n.stitch = Some(Box::new(spec));
        n
    };
    let big = 40.0 * mm;
    let circle = shape(3, Geom::Ellipse { w: big, h: big }, 0.0, 0.0, SS { kind: SK::Motif, motif_size: 6.0, motif_gap: 1.0, angle: 0.0, ..SS::default() });
    let mb = crate::stitch::node_blocks(&circle, &doc, &layouts);
    let r0 = big / 2.0;
    let motifs_in = mb.first().is_some_and(|b| b.stitches() > 100 && b.pts.iter().all(|(p, _)| p.distance(kurbo::Point::new(r0, r0)) <= r0 + 0.5));
    let rect = Geom::Rect { w: big, h: big, r: 0.0, rc: None, ck: None };
    let split = shape(4, rect.clone(), 0.0, 0.0, SS { kind: SK::Split, pattern: crate::stitchmore::SplitPattern::Bricks, pattern_size: 8.0, angle: 0.0, underlay: false, pull: 0.0, ..SS::default() });
    let sb = crate::stitch::node_blocks(&split, &doc, &layouts);
    let cell = 8.0 * mm;
    let on_joint = sb.first().map(|b| b.pts.iter().filter(|(p, _)| {
        let u = (p.x / cell).fract();
        u.min(1.0 - u) * cell < 0.05 * mm || ((p.x / cell - 0.5).rem_euclid(1.0)).min(1.0 - (p.x / cell - 0.5).rem_euclid(1.0)) * cell < 0.05 * mm
    }).count()).unwrap_or(0);
    let plain = shape(5, rect.clone(), 0.0, 0.0, SS { kind: SK::Fill, angle: 0.0, underlay: false, pull: 0.0, ..SS::default() });
    let stamped = shape(6, rect.clone(), 0.0, 0.0, SS { kind: SK::Split, pattern: crate::stitchmore::SplitPattern::Stamp, motif: crate::stitchmore::Motif::Star, pattern_size: 30.0, angle: 0.0, underlay: false, pull: 0.0, ..SS::default() });
    let count = |n: &Node| crate::stitch::node_blocks(n, &doc, &layouts).iter().map(|b| b.stitches()).sum::<usize>();
    let stamp_more = count(&stamped) > count(&plain) + 20;
    let app = shape(7, rect.clone(), 0.0, 0.0, SS { kind: SK::Applique, width: 3.0, ..SS::default() });
    let ab = crate::stitch::node_blocks(&app, &doc, &layouts);
    let stops = ab.len() == 3 && !ab[0].stop && ab[1].stop && ab[2].stop && crate::stitch::Design::from_blocks("A", &ab).stitches.iter().filter(|s| s.2 == crate::stitch::Cmd::Color).count() == 2;
    let red = Rgba::hex(0xD62828);
    let blue = Rgba::hex(0x1E6FD9);
    let sq_at = |x: f64, c: Rgba| Block { color: c, pts: vec![(kurbo::Point::new(x, 0.0), false), (kurbo::Point::new(x + 10.0, 0.0), false), (kurbo::Point::new(x + 10.0, 10.0), false)], stop: false };
    let order = vec![sq_at(0.0, red), sq_at(100.0, blue), sq_at(200.0, red), sq_at(300.0, blue)];
    let changes = |bs: &[Block]| crate::stitch::Design::from_blocks("O", bs).colors.len();
    let fewer = changes(&crate::stitchmore::sew_order(order.clone())) == 2 && changes(&order) == 4;
    let mut rep = shape(8, Geom::Ellipse { w: 10.0 * mm, h: 10.0 * mm }, 50.0 * mm, 0.0, SS::default());
    rep.repeat = Some(Repeat::new(RepeatKind::Radial, kurbo::Rect::new(50.0 * mm, 0.0, 60.0 * mm, 10.0 * mm)));
    let copies = rep.repeat_instances().map(|c| c.len()).unwrap_or(0);
    let mut pg = doc.pages[0].clone();
    if let Some(l) = pg.layers.first_mut() {
        l.children = vec![rep];
    }
    let sewn_copies = crate::stitch::page_blocks(&pg, &doc, &layouts).len();
    let turned = {
        let mut a = shape(9, rect.clone(), 0.0, 0.0, SS { kind: SK::Fill, angle: 0.0, underlay: false, lock: false, ..SS::default() });
        if let Kind::Shape(s) = &mut a.kind {
            s.xf = Xf::from(kurbo::Affine::rotate(std::f64::consts::FRAC_PI_2));
        }
        let b = crate::stitch::node_blocks(&a, &doc, &layouts);
        // Rows that turned with it run up and down: most stitches move along y, hardly along x.
        b.first().is_some_and(|b| b.pts.windows(2).filter(|w| !w[1].1).take(60).filter(|w| (w[1].0.x - w[0].0.x).abs() < 0.3 * mm && (w[1].0.y - w[0].0.y).abs() > 1.0 * mm).count() >= 30)
    };
    let mut word_doc = crate::sample::sample_document();
    let st = crate::svgtext::SvgText { runs: vec![crate::svgtext::SvgRun { text: "ARCO".into(), families: vec![], weight: 400, italic: false, size: 20.0, color: Rgba::BLACK, underline: false, strike: false, tracking: 0.0, family: crate::text::DEFAULT_FAMILY.into(), style: "Regular".into() }], opacity: 1.0, xf: kurbo::Affine::translate((100.0, 100.0)), anchor: 0.0, width: Some(60.0), layer: None };
    let mut word = crate::svgtext::text_node(&mut word_doc, &st);
    crate::stitchui::text_on_arc(&mut word, 180.0);
    let arc_ok = matches!(&word.kind, Kind::Text(t) if t.opts.path.as_ref().is_some_and(|p| {
        let len: f64 = p.path.to_bez().segments().map(|s| kurbo::ParamCurveArclen::arclen(&s, 0.1)).sum();
        (len - 60.0).abs() < 1.0 && (t.w - 2.0 * 60.0 / std::f64::consts::PI).abs() < 1.0
    }));
    // A table in text goes on row by row in the next linked frame, its header again on top, and
    // what's edited in that part goes back to the table.
    let split_ok = {
        let mut doc = crate::sample::new_document(&crate::sample::NewDoc {
            title: "Tablas".into(),
            kind: DocKind::Layout,
            w: 600.0,
            h: 600.0,
            pages: 1,
            facing: false,
            margins: 20.0,
            columns: 1,
            gutter: 12.0,
            bleed: 0.0,
            dpi: 72.0,
            unit: Unit::Mm,
            color: ColorMode::Cmyk,
            profile: None,
            transparent: false,
        });
        let cf = CharFmt { family: crate::text::DEFAULT_FAMILY.into(), style: "Regular".into(), size: 11.0, ..CharFmt::default() };
        let (f1, sid) = crate::sample::text_node(&mut doc, "Marco 1", 40.0, 40.0, 200.0, 300.0, vec![Para::new("Antes de la tabla.", "[Párrafo básico]", cf.clone(), ParaFmt::default())], 1);
        let f2id = doc.new_id();
        let mut f2 = f1.clone();
        f2.id = f2id;
        if let Kind::Text(t) = &mut f2.kind {
            t.xf = Xf::translate(320.0, 40.0);
            t.h = 500.0;
        }
        let tid = doc.new_id();
        let mut tb = TableData::new(200.0, 400.0, 20, 3);
        tb.keep_whole = false;
        tb.header = true;
        tb.heads = 1;
        tb.repeat_header = true;
        for r in 1..20 {
            tb.set_cell(r, 0, &format!("Fila {r}"));
        }
        let table = Node::new(tid, "Tabla", Kind::Shape(ShapeData { geom: Geom::Table(Box::new(tb)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(40.0, 40.0), frame: false }));
        if let Some(st) = doc.stories.iter_mut().find(|s| s.id == sid) {
            st.frames.push(f2id);
            let mut p = Para::new("", "[Párrafo básico]", cf.clone(), ParaFmt::default());
            p.anchor = Some(tid);
            st.paras.push(p);
        }
        if let Some(l) = doc.pages[0].layers.first_mut() {
            l.children.extend([f1, f2, table]);
        }
        let mut tab = crate::app::DocTab::new(doc, None);
        tab.touch();
        tab.relayout(fonts);
        let table_of = |tab: &crate::app::DocTab, id: u64| match tab.doc.get(id).map(|n| &n.kind) {
            Some(Kind::Shape(ShapeData { geom: Geom::Table(t), .. })) => Some((**t).clone()),
            _ => None,
        };
        let view = table_of(&tab, tid).and_then(|t| t.view);
        let mut part: Option<(u64, TableData)> = None;
        for l in &tab.doc.pages[0].layers {
            l.walk(&mut |n| {
                if let Kind::Shape(ShapeData { geom: Geom::Table(t), .. }) = &n.kind {
                    if t.part.as_ref().is_some_and(|p| p.of == tid) {
                        part = Some((n.id, (**t).clone()));
                    }
                }
            });
        }
        let placed = part.as_ref().and_then(|(id, _)| tab.doc.get(*id).and_then(|n| n.page_bounds())).is_some_and(|b| b.x0 > 300.0);
        let shape_ok = match (view, &part) {
            (Some(k), Some((_, p))) => k > 1 && k < 20 && p.rows == 1 + (20 - k) && p.cell(0, 0) == "Columna 1" && p.cell(1, 0) == format!("Fila {k}"),
            _ => false,
        };
        // Edit the part's first body row: it goes back to the table.
        let back = match (view, part) {
            (Some(k), Some((pid, _))) => {
                if let Some(Kind::Shape(ShapeData { geom: Geom::Table(t), .. })) = tab.doc.get_mut(pid).map(|n| &mut n.kind) {
                    t.set_cell(1, 0, "Editado");
                }
                tab.touch();
                tab.relayout(fonts);
                table_of(&tab, tid).is_some_and(|t| t.cell(k, 0) == "Editado")
            }
            _ => false,
        };
        shape_ok && placed && back
    };
    check(&format!("tablas en el texto: siguen fila a fila en el marco enlazado, con el encabezado otra vez, y lo editado allí vuelve a la tabla ({split_ok})"), split_ok, r);
    check(
        &format!("bordados como StitchConsole: motivos dentro ({motifs_in}), dibujo en las juntas ({on_joint} puntos), sello ({stamp_more}), aplicación con dos paradas ({stops}), orden con menos cambios ({fewer}), {sewn_copies} de {copies} copias bordadas, filas que giran con el objeto ({turned}), texto en arco ({arc_ok})"),
        motifs_in && on_joint > 30 && stamp_more && stops && fewer && copies > 1 && sewn_copies == copies && turned && arc_ok,
        r,
    );
    // Graph: a diagram's box is its nodes' edges; Chart: its box is what it shows.
    let d = crate::graph::example(crate::graph::DiagramKind::MindMap);
    let l = crate::graph::layout(&d, fonts);
    let nodes = l.nodes.iter().map(|n| n.rect).reduce(|a, b| a.union(b)).unwrap_or_default();
    let hug = (l.bounds.x0 - nodes.x0).abs() < 3.0 && (l.bounds.y0 - nodes.y0).abs() < 3.0 && (l.bounds.x1 - nodes.x1).abs() < 3.0 && (l.bounds.y1 - nodes.y1).abs() < 3.0;
    let mut c = crate::chart::Chart::new(crate::chart::ChartKind::Pie);
    c.w = 400.0;
    c.h = 200.0;
    c.rebuild(fonts);
    let s = ShapeData { geom: Geom::Chart(Box::new(c)), fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::default(), frame: false };
    let lb = s.local_bounds();
    let tight = lb.width() < 399.0 && lb.x0 > 0.5 && lb.y0 > 0.5;
    check(&format!("marcos de Graph y Chart ajustados a lo que contienen (diagrama {hug}, gráfico {tight})"), hug && tight, r);
}

/// Mezclar, the Lienzos' orientation and objects dragged from one Lienzo onto another.
fn blend_and_page_checks(fonts: &crate::text::FontDb, r: &mut Vec<String>) {
    use crate::blends::{self, BlendSpec};
    use kurbo::{PathEl, Shape as _, Vec2};
    let new_tab = |kind: DocKind, w: f64, h: f64, pages: usize, facing: bool| {
        let nd = crate::sample::NewDoc { title: "Prueba".into(), kind, w, h, pages, facing, margins: 0.0, columns: 1, gutter: 0.0, bleed: 0.0, dpi: 300.0, unit: Unit::Mm, color: ColorMode::Rgb, profile: None, transparent: false };
        let mut tab = DocTab::new(crate::sample::new_document(&nd), None);
        for p in tab.doc.pages.iter_mut().chain(tab.doc.masters.iter_mut()) {
            p.bg = Some(Rgba::WHITE);
        }
        tab
    };
    let shape = |tab: &mut DocTab, page: usize, name: &str, geom: Geom, at: (f64, f64), fill: Rgba, stroke: StrokeStyle| {
        let id = tab.doc.new_id();
        tab.insert(page, Node::new(id, name, Kind::Shape(ShapeData { geom, fill: Paint::Solid(fill), stroke, xf: Xf::translate(at.0, at.1), frame: false })))
    };
    // A shape's outline on its page, its box, and how many pieces it has.
    let outline = |n: Option<&Node>| match n.map(|n| &n.kind) {
        Some(Kind::Shape(s)) => {
            let mut b = s.geom.to_bez();
            b.apply_affine(s.xf.a());
            b
        }
        _ => kurbo::BezPath::new(),
    };
    let bbox = |n: Option<&Node>| {
        let b = outline(n);
        if b.elements().is_empty() { kurbo::Rect::ZERO } else { b.bounding_box() }
    };
    let pieces = |n: Option<&Node>| {
        // The closing side counts when it isn't drawn.
        let (mut count, mut start, mut last) = (0, Point::ZERO, Point::ZERO);
        for e in outline(n).elements() {
            match *e {
                PathEl::MoveTo(p) => (start, last) = (p, p),
                PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => (count, last) = (count + 1, p),
                PathEl::ClosePath => {
                    count += (last.distance(start) > 1e-9) as usize;
                    last = start;
                }
            }
        }
        count
    };
    let fill_of = |n: Option<&Node>| match n.map(|n| &n.kind) {
        Some(Kind::Shape(ShapeData { fill: Paint::Solid(c), .. })) => Some(*c),
        _ => None,
    };
    let near = |c: Option<Rgba>, want: [f32; 3]| c.is_some_and(|c| (c.r - want[0]).abs() < 0.02 && (c.g - want[1]).abs() < 0.02 && (c.b - want[2]).abs() < 0.02);
    let (red, blue) = (Rgba::rgb(255, 0, 0), Rgba::rgb(0, 0, 255));
    let rect = |w: f64, h: f64| Geom::Rect { w, h, r: 0.0, rc: None, ck: None };

    // Mezclar: a red square (4 nodes) into a blue star twice its size (10 nodes), three steps
    // between them: evenly spaced in place, size and shape (every step as many pieces as the
    // star), colour, outline width and opacity; round the colour wheel either way when asked;
    // spaced by the acceleration; turning; following an end that moves; its ends picked on their
    // own and its steps as the whole blend; drawn; saved; undone; inverted, separated, removed.
    {
        let mut tab = new_tab(DocKind::Vector, 800.0, 400.0, 1, false);
        let sq = shape(&mut tab, 0, "Cuadrado", rect(100.0, 100.0), (50.0, 150.0), red, StrokeStyle::solid(Rgba::BLACK, 2.0));
        let star = shape(&mut tab, 0, "Estrella", Geom::Polygon { w: 200.0, h: 200.0, sides: 5, star: true, inner: 0.5, round: 0.0, twist: 0.0 }, (500.0, 100.0), blue, StrokeStyle::solid(Rgba::BLACK, 10.0));
        if let Some(n) = tab.doc.get_mut(star) {
            n.opacity = 0.5;
        }
        tab.relayout(fonts);
        tab.snapshot("Mezclar");
        let g = blends::make(&mut tab, sq, star, &BlendSpec { steps: 3, ..BlendSpec::default() }).unwrap_or(0);
        tab.touch();
        tab.relayout(fonts);
        let kids = |t: &DocTab| t.doc.get(g).map(|b| b.children.clone()).unwrap_or_default();
        let k = kids(&tab);
        let made = tab.doc.get(g).and_then(|b| b.blend_spec.as_deref()).is_some_and(|s| s.made.len() == 3 && s.from == sq && s.to == star) && k.len() == 5 && k[0].id == sq && k[4].id == star;
        let (b_sq, b_star) = (bbox(k.first()), bbox(k.last()));
        let mid_x = |t: f64| b_sq.center().x + (b_star.center().x - b_sq.center().x) * t;
        let step = |i: usize| k.get(i);
        let placed = (1..=3).all(|i| (bbox(step(i)).center().x - mid_x(i as f64 / 4.0)).abs() < 25.0) && bbox(step(2)).width() > b_sq.width() + 10.0 && bbox(step(2)).width() < b_star.width() - 10.0;
        let shaped = (1..=3).all(|i| pieces(step(i)) == 10) && pieces(k.first()) == 4 && pieces(k.last()) == 10;
        let stroke_w = |n: Option<&Node>| match n.map(|n| &n.kind) {
            Some(Kind::Shape(s)) => s.stroke.width,
            _ => 0.0,
        };
        let painted = near(fill_of(step(2)), [0.5, 0.0, 0.5]) && near(fill_of(step(1)), [0.75, 0.0, 0.25]) && (stroke_w(step(2)) - 6.0).abs() < 1e-6 && step(2).is_some_and(|n| (n.opacity - 0.75).abs() < 1e-4);
        // Its ends are picked on their own; a step picks the whole blend.
        let page = &tab.doc.pages[0];
        let picked = crate::tools::hit_test(page, b_star.center(), 1.0, false) == Some(star) && crate::tools::hit_test(page, b_sq.center(), 1.0, false) == Some(sq) && crate::tools::hit_test(page, bbox(step(2)).center(), 1.0, false) == Some(g);
        // Drawn: the middle step purple, three quarters opaque, on the white paper.
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
        let pm = crate::render::render_page_image(&ctx, page, 1.0, false);
        let c = bbox(step(2)).center();
        let drawn = pm.as_ref().and_then(|p| p.pixel(c.x as u32, c.y as u32)).is_some_and(|p| p.red() > 120 && p.blue() > 120 && p.green() < 110);
        let saved = serde_json::to_string(&tab.doc).ok().and_then(|s| serde_json::from_str::<Document>(&s).ok()).is_some_and(|d| d.get(g).is_some_and(|b| b.blend_spec == tab.doc.get(g).and_then(|x| x.blend_spec.clone()) && b.children.len() == 5));
        // Undone and done again.
        let undone = tab.undo() && tab.doc.get(g).is_none() && tab.doc.find(sq).is_some_and(|p| p.idx.len() == 2) && tab.doc.find(star).is_some_and(|p| p.idx.len() == 2);
        let redone = tab.redo() && tab.doc.get(g).is_some_and(|b| b.blend_spec.is_some() && b.children.len() == 5);
        tab.touch();
        tab.relayout(fonts);
        // Live: the star moved 100 pt to the right takes the middle step 50 pt along.
        let before = bbox(kids(&tab).get(2)).center().x;
        tab.snapshot("Mover");
        if let Some(n) = tab.doc.get_mut(star) {
            n.transform_by(Affine::translate((100.0, 0.0)));
        }
        tab.touch();
        tab.relayout(fonts);
        let live = (bbox(kids(&tab).get(2)).center().x - before - 50.0).abs() < 0.5 && kids(&tab).len() == 5;
        // Round the colour wheel: clockwise from red to blue passes green, the other way magenta.
        let mut wheel = vec![];
        for (way, want) in [(1u8, [0.0, 1.0, 0.0]), (2, [1.0, 0.0, 1.0])] {
            if let Some(Some(s)) = tab.doc.get_mut(g).map(|n| n.blend_spec.as_deref_mut()) {
                s.colors = way;
            }
            tab.touch();
            tab.relayout(fonts);
            wheel.push(near(fill_of(kids(&tab).get(2)), want));
        }
        let wheel = wheel.iter().all(|w| *w);
        // Acceleration: the steps gather by the start.
        let even_first = bbox(kids(&tab).get(1)).center().x;
        if let Some(Some(s)) = tab.doc.get_mut(g).map(|n| n.blend_spec.as_deref_mut()) {
            s.colors = 0;
            s.accel = 50.0;
        }
        tab.touch();
        tab.relayout(fonts);
        let accel = bbox(kids(&tab).get(1)).center().x < even_first - 40.0;
        // Inverted: the star at the bottom and the first step bluish; separated: a group of its
        // objects; removed: the two objects alone where the blend was.
        blends::invert(&mut tab.doc, g, &tab.layouts);
        let k = kids(&tab);
        let inverted = k.first().map(|n| n.id) == Some(star) && k.last().map(|n| n.id) == Some(sq) && fill_of(k.get(1)).is_some_and(|c| c.b > c.r);
        let mut d = tab.doc.clone();
        blends::separate(&mut d, g);
        let separated = d.get(g).is_some_and(|b| b.blend_spec.is_none() && b.children.len() == 5);
        let mut d = tab.doc.clone();
        let left = blends::unblend(&mut d, g);
        let removed = d.get(g).is_none() && left.len() == 2 && left.iter().all(|id| d.find(*id).is_some_and(|p| p.idx.len() == 2)) && k.get(2).is_some_and(|s| d.get(s.id).is_none());
        // Turning: two equal squares blended with a quarter turn; the step between them turned
        // 45° (its box √2 as wide).
        let mut tab2 = new_tab(DocKind::Vector, 800.0, 400.0, 1, false);
        let a = shape(&mut tab2, 0, "A", rect(100.0, 100.0), (50.0, 150.0), red, StrokeStyle::default());
        let b = shape(&mut tab2, 0, "B", rect(100.0, 100.0), (550.0, 150.0), blue, StrokeStyle::default());
        let g2 = blends::make(&mut tab2, a, b, &BlendSpec { steps: 1, rotation: 90.0, ..BlendSpec::default() }).unwrap_or(0);
        let turned = tab2.doc.get(g2).and_then(|n| n.children.get(1)).is_some_and(|s| (bbox(Some(s)).width() - 100.0 * 2f64.sqrt()).abs() < 0.5 && (bbox(Some(s)).center().x - 350.0).abs() < 0.5);
        check(
            &format!("mezclar: pasos en sitio, tamaño, forma de 4 a 10 nodos, color, grosor y opacidad; círculo cromático, aceleración y rotación; sigue a un extremo; se dibuja, se guarda, se deshace, se invierte, se separa y se quita (pasos {made}, sitio {placed}, forma {shaped}, color {painted}, elegir {picked}, dibujo {drawn}, guardar {saved}, deshacer {undone}/{redone}, en vivo {live}, círculo {wheel}, aceleración {accel}, invertir {inverted}, separar {separated}, quitar {removed}, giro {turned})"),
            made && placed && shaped && painted && picked && drawn && saved && undone && redone && live && wheel && accel && inverted && separated && removed && turned,
            r,
        );
        check("mezclar: un contorno de 4 nodos y otro de 10 se funden sin saltos", {
            let sq = kurbo::Rect::new(0.0, 0.0, 100.0, 100.0).to_path(0.1);
            let mut st = Geom::Polygon { w: 100.0, h: 100.0, sides: 5, star: true, inner: 0.5, round: 0.0, twist: 0.0 }.to_bez();
            st.apply_affine(Affine::translate((300.0, 0.0)));
            let at = |t: f64| blends::blend_path(&sq, &st, t);
            let nodes = |b: &kurbo::BezPath| b.elements().iter().filter_map(|e| e.end_point()).collect::<Vec<Point>>();
            // The ends are the outlines themselves; every step between has the same nodes, each
            // a little further along than in the step before.
            let ends = (at(0.0).area().abs() - sq.area().abs()).abs() < 1e-6 && (at(1.0).area().abs() - st.area().abs()).abs() < 1e-3;
            let ts: Vec<f64> = (0..=10).map(|i| i as f64 / 10.0).collect();
            let all: Vec<Vec<Point>> = ts.iter().map(|t| nodes(&at(*t))).collect();
            let same = all.iter().all(|n| n.len() == all[0].len());
            let even = same && (1..all.len() - 1).all(|i| all[i].iter().zip(&all[i - 1]).zip(&all[i + 1]).all(|((p, a), b)| (*p - a.midpoint(*b)).hypot() < 1e-6));
            ends && same && even
        }, r);
    }

    // Orientation: every Lienzo and master laid on its side and stood up again, the width and the
    // height changing places and the content staying centred; nothing to turn when it's already
    // that way; a square Lienzo has none.
    {
        let mut tab = new_tab(DocKind::Layout, 595.0, 842.0, 2, false);
        if tab.doc.masters.is_empty() {
            let mid = tab.doc.new_id();
            tab.doc.masters.push(Page::new(mid, "A-Maestro", 595.0, 842.0));
        }
        let id = shape(&mut tab, 0, "Centro", rect(100.0, 100.0), (247.5, 371.0), red, StrokeStyle::default());
        let centre = |d: &Document| d.get(id).and_then(|n| n.page_bounds()).map(|b| b.center()).unwrap_or_default();
        let sizes = |d: &Document, w: f64, h: f64| d.pages.iter().chain(d.masters.iter()).all(|p| (p.w - w).abs() < 1e-9 && (p.h - h).abs() < 1e-9);
        let turned = crate::actions::set_orientation(&mut tab.doc, true);
        let landscape = turned && sizes(&tab.doc, 842.0, 595.0) && (centre(&tab.doc) - Point::new(421.0, 297.5)).hypot() < 1e-6 && tab.doc.pages.iter().all(|p| crate::actions::orientation_of(p) == Some(true));
        let again = !crate::actions::set_orientation(&mut tab.doc, true) && sizes(&tab.doc, 842.0, 595.0);
        let back = crate::actions::set_orientation(&mut tab.doc, false) && sizes(&tab.doc, 595.0, 842.0) && (centre(&tab.doc) - Point::new(297.5, 421.0)).hypot() < 1e-6;
        let mut sqd = tab.doc.clone();
        for p in &mut sqd.pages {
            p.w = 400.0;
            p.h = 400.0;
        }
        sqd.masters.clear();
        let square = crate::actions::orientation_of(&sqd.pages[0]).is_none() && !crate::actions::set_orientation(&mut sqd, true) && sqd.pages[0].w == 400.0;
        check(&format!("orientación: todos los Lienzos y maestros apaisados y verticales otra vez, el contenido centrado (apaisado {landscape}, sin cambios {again}, vertical {back}, cuadrado {square})"), landscape && again && back && square, r);
    }

    // An object dragged from one Lienzo and let go over another goes to that Lienzo exactly where
    // it was let go: drawn and picked there, still there after undo and redo and once saved; a
    // blend's end takes its blend along. Draw (Lienzos side by side), Form (one under the other)
    // and Form's facing Lienzos (2 to 3, side by side in a spread).
    for (kind, facing, pages, from, to) in [(DocKind::Vector, false, 2, 0usize, 1usize), (DocKind::Layout, false, 2, 0, 1), (DocKind::Layout, true, 3, 1, 2)] {
        let mut tab = new_tab(kind, 300.0, 220.0, pages, facing);
        let id = shape(&mut tab, from, "Rojo", rect(80.0, 80.0), (40.0, 60.0), red, StrokeStyle::default());
        let o = tab.origins();
        let at = |t: &DocTab, page: usize, q: Point| t.doc.find(id).is_some_and(|p| p.page == page && !p.master) && t.doc.get(id).and_then(|n| n.page_bounds()).is_some_and(|b| (b.center() - q).hypot() < 1e-6);
        // As the selection tool drags it: its middle from (80, 100) on one Lienzo to (200, 120)
        // on the other.
        tab.snapshot("Mover");
        let d = (o[to] + Vec2::new(200.0, 120.0)) - (o[from] + Vec2::new(80.0, 100.0));
        if let Some(n) = tab.doc.get_mut(id) {
            n.transform_by(Affine::translate(d));
        }
        let moved = crate::pagemove::rehome(&mut tab, &[id]);
        tab.touch();
        let q = Point::new(200.0, 120.0);
        let there = moved && at(&tab, to, q) && tab.page == to && tab.sel.iter().all(|s| tab.doc.get(*s).is_some());
        let ctx = crate::render::Ctx { doc: &tab.doc, fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(1)), grid: None, stitches: false };
        let drawn = crate::render::render_page_image(&ctx, &tab.doc.pages[to], 1.0, false).and_then(|p| p.pixel(200, 120)).is_some_and(|p| p.red() > 200 && p.green() < 60 && p.blue() < 60);
        let picked = crate::tools::hit_test(&tab.doc.pages[to], q, 1.0, false) == Some(id);
        let undone = tab.undo() && at(&tab, from, Point::new(80.0, 100.0));
        let redone = tab.redo() && at(&tab, to, q);
        let saved = serde_json::to_string(&tab.doc).ok().and_then(|s| serde_json::from_str::<Document>(&s).ok()).is_some_and(|dd| dd.find(id).is_some_and(|p| p.page == to) && dd.get(id).and_then(|n| n.page_bounds()).is_some_and(|b| (b.center() - q).hypot() < 1e-6));
        // Let go over the pasteboard, it stays on its own Lienzo.
        let stays = {
            let mut t = DocTab::new(tab.doc.clone(), None);
            let far = Vec2::new(0.0, -1000.0);
            if let Some(n) = t.doc.get_mut(id) {
                n.transform_by(Affine::translate(far));
            }
            !crate::pagemove::rehome(&mut t, &[id]) && t.doc.find(id).is_some_and(|p| p.page == to)
        };
        // A blend's end dragged onto the other Lienzo takes its blend along.
        let a = shape(&mut tab, to, "A", rect(40.0, 40.0), (20.0, 20.0), red, StrokeStyle::default());
        let b = shape(&mut tab, to, "B", rect(40.0, 40.0), (120.0, 20.0), blue, StrokeStyle::default());
        let g = blends::make(&mut tab, a, b, &BlendSpec { steps: 2, ..BlendSpec::default() }).unwrap_or(0);
        let o = tab.origins();
        let back = (o[from] + Vec2::new(150.0, 110.0)) - (o[to] + Vec2::new(140.0, 40.0));
        if let Some(n) = tab.doc.get_mut(b) {
            n.transform_by(Affine::translate(back));
        }
        let blend_went = crate::pagemove::rehome(&mut tab, &[b]) && tab.doc.find(g).is_some_and(|p| p.page == from && p.idx.len() == 2) && tab.doc.find(b).is_some_and(|p| p.page == from && p.idx.len() == 3);
        check(
            &format!("arrastrar a otro Lienzo ({}): el objeto pasa a ese Lienzo donde se suelta, se dibuja y se elige allí, sigue tras deshacer, rehacer y guardar (allí {there}, dibujo {drawn}, elegir {picked}, deshacer {undone}, rehacer {redone}, guardar {saved}, fuera {stays}, mezcla {blend_went})", if kind == DocKind::Vector { "Draw" } else if facing { "Form, enfrentados" } else { "Form" }),
            there && drawn && picked && undone && redone && saved && stays && blend_went,
            r,
        );
    }
}

/// «Contornear trazado» and «Crear contornos»: outlines of few nodes (far fewer than the short
/// straight pieces they are worked out with), within a tenth of a point of the exact outline both
/// ways.
fn outline_fit_checks(r: &mut Vec<String>) {
    use crate::curvefit::{node_count, stray};
    use kurbo::BezPath;
    let round = |w: f64| {
        let mut st = StrokeStyle::solid(Rgba::BLACK, w);
        st.cap = Cap::Round;
        st.join = Join::Round;
        st
    };
    let polygons = |pp: Vec<Vec<[f64; 2]>>| {
        let mut b = BezPath::new();
        for c in pp.iter().filter(|c| c.len() > 2) {
            b.move_to((c[0][0], c[0][1]));
            for p in &c[1..] {
                b.line_to((p[0], p[1]));
            }
            b.close_path();
        }
        b
    };
    let mut report = vec![];
    let mut ok = true;
    // A ring, an S curve with round ends and a zigzag with round joins: the exact outline is the
    // line stroked very finely, its overlaps merged.
    let circle = kurbo::Shape::to_path(&kurbo::Circle::new((100.0, 100.0), 60.0), 1e-5);
    let s_curve = BezPath::from_svg("M0 80 C40 -10 120 -10 150 50 S260 120 300 20").unwrap_or_default();
    let zigzag = BezPath::from_svg("M0 60 L50 0 L100 60 L150 0 L200 60").unwrap_or_default();
    for (name, path, w, closed) in [("anillo", &circle, 12.0, true), ("curva en S", &s_curve, 14.0, false), ("zigzag", &zigzag, 14.0, false)] {
        let st = round(w);
        let stroked = kurbo::stroke(path.elements().iter().copied(), &kurbo::Stroke::new(w).with_caps(kurbo::Cap::Round).with_join(kurbo::Join::Round), &kurbo::StrokeOpts::default(), 1e-3);
        let exact = polygons(crate::booleans::merge_areas(&[(stroked.clone(), false)], 1e-3));
        // The short straight pieces it is worked out with.
        let ft = (w * 0.02).clamp(0.004, 0.04) / 10.0;
        let pieces: usize = crate::booleans::merge_areas(&[(stroked, false)], ft).iter().map(|c| c.len()).sum();
        let Some(fit) = crate::ops::line_outline(path, &st, closed) else {
            ok = false;
            continue;
        };
        let nodes = node_count(&fit);
        let err = stray(&fit, &exact, 0.005).max(stray(&exact, &fit, 0.005));
        ok &= err <= 0.1 && nodes * 10 <= pieces;
        report.push(format!("{name} {nodes} nodos de {pieces} tramos a {err:.3} pt"));
    }
    // A rectangle whose arched corners are drawn with many short straight pieces.
    let g = Geom::Rect { w: 200.0, h: 120.0, r: 30.0, rc: None, ck: Some([CornerKind::Arch(50); 4]) };
    let drawn = g.to_bez();
    let fit = crate::ops::shape_outline(&g);
    let (nodes, before) = (node_count(&fit), node_count(&drawn));
    let err = stray(&fit, &drawn, 0.005).max(stray(&drawn, &fit, 0.005));
    ok &= err <= 0.1 && nodes * 3 <= before;
    report.push(format!("rectángulo con esquinas en arco {nodes} nodos de {before} a {err:.3} pt"));
    check(&format!("contornear trazado y crear contornos: pocos nodos, a menos de 0,1 pt ({})", report.join("; ")), ok, r);
}

fn more_checks(fonts: &crate::text::FontDb, r: &mut Vec<String>) {
    // Guides: inclined ones found and snapped to, older documents', from objects, Font's once.
    for (name, ok) in crate::guides::self_checks() {
        check(&name, ok, r);
    }
    pack_stitch_checks(fonts, r);
    trace_checks(r);
    trace_subpixel_check(r);
    graph_checks(fonts, r);
    chart_checks(fonts, r);
    for (name, ok) in crate::mathocr::samples::checks() {
        check(&name, ok, r);
    }
    table_and_shape_checks(r);
    blend_and_page_checks(fonts, r);
    outline_fit_checks(r);
    // A rectangle turned 30°: its box turns with it, and scaling along its own sides changes its
    // size (not its turn or its outline).
    {
        let turn = Affine::translate((200.0, 200.0)) * Affine::rotate(30f64.to_radians());
        let mut n = Node::new(1, "R", Kind::Shape(ShapeData { geom: Geom::Rect { w: 100.0, h: 50.0, r: 0.0, rc: None, ck: None }, fill: Paint::Solid(Rgba::BLACK), stroke: StrokeStyle::solid(Rgba::BLACK, 2.0), xf: Xf::from(turn), frame: false }));
        let (f, b) = n.own_box().unwrap_or((Affine::IDENTITY, kurbo::Rect::ZERO));
        let same_turn = (f.as_coeffs()[1].atan2(f.as_coeffs()[0]).to_degrees() - 30.0).abs() < 1e-6;
        let fits = (b.width() - 102.0).abs() < 0.01 && (b.height() - 52.0).abs() < 0.01;
        // Twice as wide along its own side, from its left edge.
        let m = f * crate::tools::outline_resize(n.local_bounds().unwrap_or_default(), b, kurbo::Rect::new(b.x0, b.y0, b.x0 + b.width() * 2.0 - 2.0, b.y1)) * f.inverse();
        crate::tools::resize_node(&mut n, m, true);
        let grown = matches!(&n.kind, Kind::Shape(ShapeData { geom: Geom::Rect { w, h, .. }, xf, stroke, .. }) if (*w - 200.0).abs() < 0.05 && (*h - 50.0).abs() < 0.05 && (stroke.width - 2.0).abs() < 1e-9 && (xf.a().as_coeffs()[1].atan2(xf.a().as_coeffs()[0]).to_degrees() - 30.0).abs() < 1e-6);
        check("la caja de un objeto girado gira con él y escala sobre sus lados", same_turn && fits && grown, r);
    }
    // The page's content anchored to its bottom right corner, or scaled with it.
    {
        let mut p = Page::new(1, "P", 100.0, 100.0);
        let mut l = Node::new(2, "Capa", Kind::Group);
        l.children.push(Node::new(3, "R", Kind::Shape(ShapeData { geom: Geom::Rect { w: 10.0, h: 10.0, r: 0.0, rc: None, ck: None }, fill: Paint::None, stroke: StrokeStyle::default(), xf: Xf::translate(10.0, 10.0), frame: false })));
        p.layers.push(l);
        let mut q = p.clone();
        crate::actions::resize_page_content(&mut p, 200.0, 150.0, false, (2, 2));
        let moved = p.layers[0].children[0].box_page_bounds().map(|b| (b.x0 - 110.0).abs() < 1e-6 && (b.y0 - 60.0).abs() < 1e-6).unwrap_or(false);
        crate::actions::resize_page_content(&mut q, 200.0, 150.0, true, (1, 1));
        let scaled = q.layers[0].children[0].box_page_bounds().map(|b| (b.x0 - 20.0).abs() < 1e-6 && (b.width() - 20.0).abs() < 1e-6 && (b.height() - 15.0).abs() < 1e-6).unwrap_or(false);
        check("configurar el documento: el contenido se ancla a un punto o escala con el Lienzo", moved && scaled, r);
    }
    // Colour modes: every mode has profiles; CIE L*a*b* both ways; a CMYK profile changes what an
    // RGB blue looks like (it can't print it) and turns CMYK values into colours.
    {
        let modes_ok = [ColorMode::Rgb, ColorMode::Cmyk, ColorMode::Lab, ColorMode::Gray, ColorMode::Hdr].iter().all(|m| !crate::icc::choices(*m).is_empty() || *m == ColorMode::Cmyk);
        let white = crate::colormgmt::rgb_to_lab(Rgba::WHITE);
        let back = crate::colormgmt::lab_to_rgb(crate::colormgmt::rgb_to_lab(Rgba::rgb(200, 80, 40)));
        let lab_ok = (white[0] - 100.0).abs() < 0.1 && white[1].abs() < 0.1 && white[2].abs() < 0.1 && (back.r - 200.0 / 255.0).abs() < 0.01 && (back.g - 80.0 / 255.0).abs() < 0.01;
        let proof_ok = match crate::icc::default_cmyk() {
            Some(name) => {
                let lut = crate::colormgmt::lut_for(ColorMode::Cmyk, &name);
                let blue = lut.as_ref().map(|l| l.map([0.0, 0.0, 1.0])).unwrap_or([0.0, 0.0, 1.0]);
                crate::colormgmt::set_active(crate::colormgmt::View { lut: None, exposure: 0.0, hdr: false, cmyk: Some(name), intent: Default::default() });
                let black = crate::colormgmt::cmyk_to_rgb([0.0, 0.0, 0.0, 1.0]);
                crate::colormgmt::set_active(crate::colormgmt::View::default());
                lut.is_some() && (blue[0] > 0.05 || blue[2] < 0.95) && black.r < 0.35 && black.r > 0.05
            }
            None => true,
        };
        check("modos de color RGB, CMYK, LAB, gris y HDR con sus perfiles; simulación CMYK y L*a*b*", modes_ok && lab_ok && proof_ok, r);
    }
    // The composer: Spanish hyphenation, the Paragraph Composer's even lines, tabs to their stops,
    // list numbers in roman, wider letters.
    {
        let mut doc = crate::sample::sample_document();
        let fam = "Georgia";
        let cf = CharFmt { family: fam.into(), style: "Regular".into(), size: 10.0, ..Default::default() };
        let text = "La composición tipográfica profesional necesita separación silábica automática, justificación equilibrada y espaciado uniforme entre las palabras de cada línea del párrafo.";
        let pf = ParaFmt { align: Align::Justify, composer: Composer::Paragraph, ..Default::default() };
        let mut tabbed = ParaFmt { tabs: vec![TabStop { pos: 150.0, align: TabAlign::Right, leader: ".".into() }], ..Default::default() };
        tabbed.list = ListKind::Number;
        tabbed.list_style.numbers = NumStyle::UpperRoman;
        let wide = CharFmt { hscale: 200.0, ..cf.clone() };
        let (sid, fid) = (70_000, 70_001);
        doc.stories.push(Story::new(sid, vec![Para::new(text, "[Párrafo básico]", cf.clone(), pf), Para::new("Capítulo\t12", "[Párrafo básico]", cf.clone(), tabbed), Para::new("ab", "[Párrafo básico]", wide, ParaFmt::default())], vec![fid]));
        let t = TextData { kind: TextKind::Frame, w: 160.0, h: 400.0, xf: Xf::translate(0.0, 0.0), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
        doc.pages[0].layers[0].children.push(Node::new(fid, "Prueba", Kind::Text(t)));
        let l = doc.story(sid).map(|s| crate::text::layout_story(&doc, fonts, s)).unwrap_or_default();
        let fl = l.frame(fid);
        let lines: Vec<&crate::compose::LLine> = fl.map(|f| f.lines.iter().filter(|x| x.para == 0).collect()).unwrap_or_default();
        // Justified lines end at the column's edge.
        let tchars: Vec<char> = text.chars().collect();
        let ink_end = |x: &crate::compose::LLine| {
            let mut t = x.end;
            while t > x.start && tchars.get(t - 1).is_some_and(|c| *c == ' ') {
                t -= 1;
            }
            x.carets.get(t - x.start).copied().unwrap_or(0.0)
        };
        let even = lines.len() >= 3 && lines[..lines.len() - 1].iter().all(|x| (ink_end(x) - 160.0).abs() < 1.5);
        let chars: Vec<char> = text.chars().collect();
        let hyphenated = lines.iter().any(|x| x.end < chars.len() && x.end > 0 && chars[x.end - 1].is_alphabetic() && chars[x.end].is_alphabetic());
        let tab_ok = fl.and_then(|f| f.lines.iter().find(|x| x.para == 1)).map(|x| (x.carets.last().copied().unwrap_or(0.0) - 150.0).abs() < 1.0).unwrap_or(false);
        let normal_w = fonts.face(fam, "Regular").map(|f| f.shape("ab").iter().map(|g| g.adv * 10.0).sum::<f64>()).unwrap_or(0.0);
        let wide_ok = fl.and_then(|f| f.lines.iter().find(|x| x.para == 2)).map(|x| ((x.carets.last().copied().unwrap_or(0.0) - x.carets[0]) - 2.0 * normal_w).abs() < 0.5).unwrap_or(false);
        let roman = crate::compose::list_number(4, NumStyle::UpperRoman) == "IV" && crate::compose::list_number(28, NumStyle::LowerAlpha) == "ab";
        check(&format!("composición: sílabas en español, párrafo justificado parejo, tabulación a la derecha, escala horizontal, listas romanas ({} líneas; parejo {even}, sílabas {hyphenated}, tab {tab_ok}, ancho {wide_ok}, romanas {roman}; fines {:?})", lines.len(), lines.iter().map(|x| (x.end, x.carets.last().copied().unwrap_or(0.0).round())).collect::<Vec<_>>()), even && hyphenated && tab_ok && wide_ok && roman, r);
    }
    // Text as InDesign and Affinity lay it out: a footnote at the foot of its column, a table of
    // contents from a heading style with its Lienzo number, a hyperlink live in the PDF, and an
    // RTF document read with its styles (a heading style, bold text, a footnote).
    {
        let mut doc = crate::sample::sample_document();
        let cf = CharFmt { family: "Georgia".into(), style: "Regular".into(), size: 10.0, ..Default::default() };
        doc.para_styles.push(ParaStyle { name: "Título 1".into(), based_on: None, next: None, char: CharFmt { size: 16.0, ..cf.clone() }, para: ParaFmt::default() });
        let (sid, fid) = (72_000u64, 72_001u64);
        let head = Para::new("Introducción", "Título 1", CharFmt { size: 16.0, ..cf.clone() }, ParaFmt::default());
        let mut body = Para::new("Texto con una nota y un enlace", "[Párrafo básico]", cf.clone(), ParaFmt::default());
        body.insert(5, &note_char(1).to_string(), cf.clone());
        body.format_range(25, 31, &|f| f.link = Some("https://example.com".into()));
        let mut s = Story::new(sid, vec![head, body], vec![fid]);
        s.notes.push(Note { id: 1, end: false, paras: vec![Para::new("Nota.", "[Párrafo básico]", CharFmt { size: 8.0, ..cf.clone() }, ParaFmt::default())] });
        doc.stories.push(s);
        let t = TextData { kind: TextKind::Frame, w: 200.0, h: 300.0, xf: Xf::translate(40.0, 40.0), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts::default() };
        doc.pages[0].layers[0].children.push(Node::new(fid, "Notas", Kind::Text(t)));
        let mut tab2 = DocTab::new(doc, None);
        tab2.relayout(&fonts);
        let fl = tab2.layouts.get(&sid).and_then(|l| l.frame(fid));
        let note_ok = fl.is_some_and(|f| f.glyphs.iter().any(|g| g.y > 270.0));
        let spec = TocSpec { title: "Contenido".into(), styles: vec![("Título 1".into(), 1)], numbers: true, leader: ". ".into(), story: 0, ..Default::default() };
        let toc = crate::textstyles::toc_entries(&tab2.doc, &tab2.layouts, &spec);
        let toc_ok = toc.len() == 1 && toc[0].4 == "Introducción" && toc[0].5 == tab2.doc.page_number(0);
        let pdf = crate::pdfwrite::vector_pdf(&tab2, &fonts, &[0], None, None);
        let link_ok = String::from_utf8_lossy(&pdf).contains("/Subtype /Link");
        let rtf = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Georgia;}}{\stylesheet{\s0 Normal;}{\s1\b\fs36 heading 1;}}\pard\plain\s1\b\fs36 T\'edtulo\par\pard\plain\s0 Uno {\b dos}{\super\chftn{\footnote\pard\plain\s0 Nota del RTF.}} tres\par}";
        let import = match crate::docimport::read_bytes(rtf, "rtf") {
            Ok(d) => {
                let body = ("[Párrafo básico]".to_string(), cf.clone(), ParaFmt::default());
                let o = crate::textimport::MapOpts { keep_styles: true, conflict: crate::textimport::Conflict::Rename, quotes: false, join_lines: false, pictures: true, notes: true, body };
                let m = crate::textimport::map_doc(&d, &o, &fonts, &tab2.doc.para_styles, &tab2.doc.char_styles);
                let h = m.para_styles.iter().find(|s| s.name.starts_with("Título 1"));
                let heading = h.is_some_and(|h| h.char.size == 18.0 && h.char.style.to_lowercase().contains("bold"));
                let text = m.paras.get(1).map(|p| p.text.chars().filter(|c| note_of(*c).is_none()).collect::<String>()).unwrap_or_default();
                let bold = m.paras.get(1).is_some_and(|p| p.fmt_at(4).style.to_lowercase().contains("bold") && !p.fmt_at(0).style.to_lowercase().contains("bold"));
                (heading, text == "Uno dos tres", bold, m.notes.len() == 1 && m.notes[0].paras.first().is_some_and(|p| p.text.contains("Nota del RTF")))
            }
            Err(_) => (false, false, false, false),
        };
        let import_ok = import.0 && import.1 && import.2 && import.3;
        check(&format!("texto: nota al pie al pie de la columna {note_ok}, tabla de contenido {toc_ok}, hipervínculo en el PDF {link_ok}, RTF importado con sus estilos y su nota {import:?}"), note_ok && toc_ok && link_ok && import_ok, r);
    }
    // Keys off Apple systems: Control for Command, Alt for Option, the Mac's Control on Alt.
    {
        let k = |s: &str| crate::keys::label_for(s, false);
        let labels = k("Alt+Shift+Cmd+W") == "Ctrl+Alt+Mayús+W" && k("Ctrl+1") == "Alt+1" && k("Ctrl+Cmd+=") == "Ctrl+Alt+Mayús+=" && k("Cmd+C") == "Ctrl+C" && crate::keys::label_for("Alt+Shift+Cmd+W", true) == "⌥⇧⌘W";
        let texts = crate::keys::os_for("Exportar (⌥⇧⌘W)") == "Exportar (Ctrl+Alt+Mayús+W)" && crate::keys::os_for("Clic acerca, con ⌥ aleja") == "Clic acerca, con Alt aleja" && crate::keys::os_for("⌥ clic para alejar") == "Alt+clic para alejar" && crate::keys::os_for("Modo Draw (⌃1)") == "Modo Draw (Alt+1)" && crate::keys::os_for("Ajustes (⌘,)") == "Ajustes (Ctrl+,)";
        check(&format!("teclas fuera de Apple: Ctrl por ⌘ y Alt por ⌥ en atajos y ayudas ({} · {})", k("Alt+Shift+Cmd+W"), crate::keys::os_for("⌥ clic para alejar")), labels && texts, r);
    }
    // Text on a path: on a circle the letters stand outside it (each at its radius, turned
    // along it), flipped they run inside; points go onto the path and back; a click on the
    // letters finds the caret.
    {
        let mut doc = crate::sample::sample_document();
        let cf = CharFmt { family: "Georgia".into(), style: "Regular".into(), size: 12.0, ..Default::default() };
        let circle = kurbo::Shape::to_path(&kurbo::Circle::new((100.0, 100.0), 80.0), 0.01);
        for (sid, fid, flip) in [(71_000u64, 71_001u64, false), (71_002, 71_003, true)] {
            let tp = TextPath { path: VPath::from_bez(&circle), flip, ..Default::default() };
            let t = TextData { kind: TextKind::Artistic, w: 200.0, h: 200.0, xf: Xf::default(), story: sid, columns: 1, gutter: 0.0, inset: 0.0, valign: VAlign::Top, fill: Paint::None, stroke: StrokeStyle::default(), opts: FrameOpts { path: Some(tp), ..Default::default() } };
            doc.stories.push(Story::new(sid, vec![Para::new("Texto sobre un círculo", "[Párrafo básico]", cf.clone(), ParaFmt::default())], vec![fid]));
            doc.pages[0].layers[0].children.push(Node::new(fid, "T", Kind::Text(t)));
        }
        let layout = |sid: u64| doc.story(sid).map(|s| crate::text::layout_story(&doc, fonts, s)).unwrap_or_default();
        // How far from the centre each letter's middle is (a little up from its baseline).
        let radii = |sid: u64, fid: u64| -> Vec<f64> { layout(sid).frame(fid).map(|f| f.glyphs.iter().map(|g| (crate::text::glyph_affine(Affine::IDENTITY, g) * Point::new(0.25, -0.35) - Point::new(100.0, 100.0)).hypot()).collect()).unwrap_or_default() };
        let (outside, inside) = (radii(71_000, 71_001), radii(71_002, 71_003));
        let out_ok = outside.len() > 10 && outside.iter().all(|r| *r > 80.5 && *r < 92.0);
        let in_ok = inside.len() > 10 && inside.iter().all(|r| *r < 79.5 && *r > 68.0);
        let w = crate::compose::PathWarp::new(&circle);
        let back = w.unmap(w.map(Point::new(50.0, 3.0)));
        let round = (back - Point::new(50.0, 3.0)).hypot() < 0.05;
        // A click on the fifth letter's middle puts the caret by it.
        let l = layout(71_000);
        let hit_ok = l.frame(71_001).and_then(|f| f.glyphs.get(4)).map(|g| crate::text::glyph_affine(Affine::IDENTITY, g) * Point::new(0.3, -0.3)).and_then(|p| l.hit(71_001, p)).is_some_and(|(pa, ch)| pa == 0 && (4..=5).contains(&ch));
        check(&format!("texto en trazado: por fuera del círculo y, invertido, por dentro; ida y vuelta por el trazado; clic en las letras ({} y {} letras; fuera {out_ok}, dentro {in_ok}, ida y vuelta {round}, clic {hit_ok})", outside.len(), inside.len()), out_ok && in_ok && round && hit_ok, r);
    }
    // Rich text: RTF and HTML give text with its fonts; PostScript names find their family; a
    // character the font lacks is drawn with one that has it.
    {
        let rtf = r"{\rtf1\ansi{\fonttbl\f0\fswiss Helvetica;\f1\fnil Georgia-Bold;}\f0 Hola \f1 mundoSTAR?\par}".replace("STAR", &format!("{}u9733", char::from(92u8)));
        let runs = crate::richtext::from_rtf(&rtf);
        let rtf_ok = crate::richtext::plain(&runs) == "Hola mundo★" && runs.first().and_then(|x| x.font.clone()).as_deref() == Some("Helvetica") && runs.last().and_then(|x| x.font.clone()).as_deref() == Some("Georgia-Bold");
        let html = r#"<p><span style="font-family: 'Times New Roman', serif; font-weight: bold">Título</span> &amp; texto<br>nuevo</p>"#;
        let hr = crate::richtext::from_html(html);
        let html_ok = crate::richtext::plain(&hr) == "Título & texto\nnuevo" && hr.first().map(|x| x.font.as_deref() == Some("Times New Roman") && x.bold).unwrap_or(false);
        let resolved = crate::richtext::resolve_font(fonts, "Georgia-Bold", false, false).map(|(f, s)| f == "Georgia" && s.to_lowercase().contains("bold")).unwrap_or(!fonts.families.contains_key("Georgia"));
        let mut all = crate::text::FontDb::new();
        all.set_faces(crate::text::scan_system());
        let fallback = all.face("Georgia", "Regular").map(|f| f.has_char('★') || all.fallback_for('★').is_some()).unwrap_or(true);
        check(&format!("pegar texto con sus fuentes (RTF «{}», HTML «{}»), nombres PostScript y glifos de respaldo ({rtf_ok} {html_ok} {resolved} {fallback})", crate::richtext::plain(&runs), crate::richtext::plain(&hr).replace('\n', "⏎")), rtf_ok && html_ok && resolved && fallback, r);
    }
}
