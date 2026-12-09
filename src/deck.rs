//! The Deck mode: zooming presentations, Sozi's way. The content is laid out freely on a Lienzo
//! (as large as wanted); the presentation is a list of views of it (frames: a centre, a width, an
//! angle) that a camera flies between, zooming, panning and turning, each transition with its
//! duration and easing, and optionally moving on by itself. It is projected from PressCraft
//! (full screen, the keys and clicks move on) and exported as one web page (the Lienzo as SVG
//! and a small player) that any browser shows the same way.

use crate::app::App;
use crate::model::*;
use crate::theme::Tip;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Vec2};
use serde::{Deserialize, Serialize};

/// One view of the presentation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckFrame {
    pub name: String,
    /// The Lienzo it shows.
    pub page: usize,
    /// Its centre and width (its height follows the presentation's proportions), on the Lienzo.
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    /// Its turn, degrees.
    pub angle: f64,
    /// The flight to it: seconds and easing (0 even, 1 smooth, 2 bouncing in).
    pub duration: f64,
    pub ease: u8,
    /// Seconds before moving on by itself (0: waits for a key or a click).
    pub auto: f64,
    pub notes: String,
}

impl Default for DeckFrame {
    fn default() -> Self {
        DeckFrame { name: String::new(), page: 0, cx: 0.0, cy: 0.0, w: 400.0, angle: 0.0, duration: 1.0, ease: 1, auto: 0.0, notes: String::new() }
    }
}

/// A presentation: its views and its proportions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deck {
    pub frames: Vec<DeckFrame>,
    /// Width over height (16:9 by default).
    pub aspect: f64,
    /// After the last view, back to the first.
    pub loops: bool,
}

impl Default for Deck {
    fn default() -> Self {
        Deck { frames: vec![], aspect: 16.0 / 9.0, loops: false }
    }
}

pub const EASES: [&str; 3] = ["Uniforme", "Suave", "Con rebote"];

fn ease(kind: u8, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match kind {
        0 => t,
        2 => {
            // Out-back: a slight overshoot as it arrives.
            let c = 1.6;
            1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
        }
        _ => t * t * (3.0 - 2.0 * t),
    }
}

/// A camera: where it looks (centre), how wide and turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cam {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub angle: f64,
}

impl Cam {
    fn of(f: &DeckFrame) -> Cam {
        Cam { cx: f.cx, cy: f.cy, w: f.w.max(1.0), angle: f.angle }
    }
    /// Between two cameras: the zoom by its logarithm, so the flight feels even (and goes out
    /// a little when the two are far apart, as Sozi's does).
    fn lerp(a: Cam, b: Cam, t: f64) -> Cam {
        let dist = ((b.cx - a.cx).powi(2) + (b.cy - a.cy).powi(2)).sqrt();
        let lift = 1.0 + (dist / a.w.max(b.w)).min(2.0) * 0.5 * (std::f64::consts::PI * t).sin();
        let mut da = b.angle - a.angle;
        while da > 180.0 {
            da -= 360.0;
        }
        while da < -180.0 {
            da += 360.0;
        }
        Cam { cx: a.cx + (b.cx - a.cx) * t, cy: a.cy + (b.cy - a.cy) * t, w: (a.w.ln() + (b.w.ln() - a.w.ln()) * t).exp() * lift, angle: a.angle + da * t }
    }
    /// From the Lienzo to a screen rectangle `r` (the view filling it, its proportions kept).
    fn to_screen(&self, r: Rect, aspect: f64) -> kurbo::Affine {
        let h = self.w / aspect.max(0.1);
        let s = (r.width() as f64 / self.w).min(r.height() as f64 / h);
        kurbo::Affine::translate((r.center().x as f64, r.center().y as f64)) * kurbo::Affine::scale(s) * kurbo::Affine::rotate(-self.angle.to_radians()) * kurbo::Affine::translate((-self.cx, -self.cy))
    }
}

/// The presentation being shown.
pub struct Show {
    pub at: usize,
    from: Cam,
    started: f64,
    /// The Lienzos drawn once (the flights), and the view at rest drawn sharp.
    pages: Vec<Option<(egui::TextureHandle, f64)>>,
    sharp: Option<(usize, egui::TextureHandle)>,
}

/// The four corners of a frame on its Lienzo.
pub fn corners(f: &DeckFrame, aspect: f64) -> [kurbo::Point; 4] {
    let (hw, hh) = (f.w / 2.0, f.w / aspect.max(0.1) / 2.0);
    let a = kurbo::Affine::translate((f.cx, f.cy)) * kurbo::Affine::rotate(f.angle.to_radians());
    [a * kurbo::Point::new(-hw, -hh), a * kurbo::Point::new(hw, -hh), a * kurbo::Point::new(hw, hh), a * kurbo::Point::new(-hw, hh)]
}

/// The presentation as one web page: the Lienzo as SVG, flown through by a small player.
pub fn html(tab: &crate::app::DocTab, deck: &Deck) -> String {
    let page = deck.frames.first().map(|f| f.page).unwrap_or(0).min(tab.doc.pages.len().saturating_sub(1));
    let svg = crate::export::svg_page(tab, page);
    // The SVG's inside (its defs and drawing), placed in the player's own SVG.
    let inner = svg.find("<defs>").and_then(|a| svg.rfind("</svg>").map(|b| svg[a..b].to_string())).unwrap_or_default();
    let frames: Vec<String> = deck
        .frames
        .iter()
        .filter(|f| f.page == page)
        .map(|f| format!("{{cx:{:.3},cy:{:.3},w:{:.3},a:{:.3},d:{:.3},e:{},auto:{:.3},n:{}}}", f.cx, f.cy, f.w.max(1.0), f.angle, f.duration.max(0.0), f.ease, f.auto.max(0.0), serde_json::to_string(&f.name).unwrap_or_default()))
        .collect();
    let (vw, vh) = (1600.0, 1600.0 / deck.aspect.max(0.1));
    let title = tab.doc.title.replace('<', "&lt;");
    format!(
        r#"<!doctype html>
<html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title>
<style>
html,body{{margin:0;height:100%;background:#111;overflow:hidden;font-family:-apple-system,system-ui,sans-serif}}
svg{{position:absolute;inset:0;width:100%;height:100%;cursor:pointer}}
#bar{{position:fixed;left:50%;bottom:14px;transform:translateX(-50%);display:flex;gap:6px;align-items:center;padding:6px 10px;border-radius:14px;background:rgba(30,30,32,.72);color:#eee;font-size:13px;opacity:0;transition:opacity .3s}}
body:hover #bar{{opacity:1}}
#bar button{{background:none;border:0;color:#eee;font-size:16px;cursor:pointer;padding:2px 8px}}
</style></head>
<body>
<svg id="s" viewBox="0 0 {vw:.0} {vh:.0}" preserveAspectRatio="xMidYMid meet"><g id="cam">{inner}</g></svg>
<div id="bar"><button id="p" title="Anterior">‹</button><span id="n"></span><button id="x" title="Siguiente">›</button><button id="f" title="Pantalla completa">⤢</button></div>
<script>
const F=[{frames}], W={vw:.3}, H={vh:.3}, LOOP={loops};
const cam=document.getElementById('cam'), n=document.getElementById('n');
let at=0, cur=F.length?Object.assign({{}},F[0]):{{cx:W/2,cy:H/2,w:W,a:0}}, timer=null;
function ease(k,t){{t=Math.max(0,Math.min(1,t));if(k==0)return t;if(k==2){{const c=1.6;return 1+(c+1)*Math.pow(t-1,3)+c*Math.pow(t-1,2);}}return t*t*(3-2*t);}}
function put(c){{const s=Math.min(W/c.w,H/(c.w*H/W));cam.setAttribute('transform','translate('+W/2+' '+H/2+') scale('+s+') rotate('+(-c.a)+') translate('+(-c.cx)+' '+(-c.cy)+')');}}
function go(i){{if(!F.length)return;if(i<0)i=0;if(i>=F.length)i=LOOP?0:F.length-1;const a=Object.assign({{}},cur),b=F[i],d=Math.max(.01,b.d)*1000,t0=performance.now();
let da=b.a-a.a;while(da>180)da-=360;while(da<-180)da+=360;const dist=Math.hypot(b.cx-a.cx,b.cy-a.cy),far=Math.min(dist/Math.max(a.w,b.w),2)*.5;
at=i;n.textContent=(i+1)+' / '+F.length+(b.n?' · '+b.n:'');clearTimeout(timer);
function step(now){{const k=Math.min(1,(now-t0)/d),t=ease(b.e,k),lift=1+far*Math.sin(Math.PI*t);
cur={{cx:a.cx+(b.cx-a.cx)*t,cy:a.cy+(b.cy-a.cy)*t,w:Math.exp(Math.log(a.w)+(Math.log(b.w)-Math.log(a.w))*t)*lift,a:a.a+da*t}};put(cur);
if(k<1)requestAnimationFrame(step);else{{cur=Object.assign({{}},b);put(cur);if(b.auto>0)timer=setTimeout(()=>go(at+1),b.auto*1000);}}}}
requestAnimationFrame(step);}}
document.addEventListener('keydown',e=>{{if(['ArrowRight','ArrowDown','PageDown',' ','Enter'].includes(e.key)){{go(at+1);e.preventDefault();}}else if(['ArrowLeft','ArrowUp','PageUp','Backspace'].includes(e.key)){{go(at-1);e.preventDefault();}}else if(e.key=='Home')go(0);else if(e.key=='End')go(F.length-1);else if(e.key=='f')full();}});
document.getElementById('s').addEventListener('click',e=>go(e.shiftKey?at-1:at+1));
document.getElementById('p').onclick=e=>{{e.stopPropagation();go(at-1);}};
document.getElementById('x').onclick=e=>{{e.stopPropagation();go(at+1);}};
function full(){{if(!document.fullscreenElement)document.documentElement.requestFullscreen();else document.exitFullscreen();}}
document.getElementById('f').onclick=e=>{{e.stopPropagation();full();}};
put(cur);n.textContent=F.length?('1 / '+F.length+(F[0].n?' · '+F[0].n:'')):'';if(F.length&&F[0].auto>0)timer=setTimeout(()=>go(1),F[0].auto*1000);
</script></body></html>
"#,
        loops = deck.loops,
        frames = frames.join(","),
    )
}

impl App {
    /// The deck of the document in view (made when first wanted).
    fn deck(&self) -> Option<Deck> {
        self.tab().map(|t| t.doc.deck.as_deref().cloned().unwrap_or_default())
    }

    fn deck_set(&mut self, label: &str, d: Deck) {
        self.live_edit(label, |t| t.doc.deck = Some(Box::new(d.clone())));
    }

    /// A new view: the part of the Lienzo in view now (or the rectangle `r`, on page `page`).
    pub(crate) fn deck_add(&mut self, page: usize, r: Option<kurbo::Rect>) {
        let Some(mut d) = self.deck() else { return };
        let Some(tab) = self.tab() else { return };
        let rect = r.unwrap_or_else(|| {
            let a = self.page_point(tab, self.canvas_rect.min).1;
            let b = self.page_point(tab, self.canvas_rect.max).1;
            kurbo::Rect::from_points(a, b)
        });
        let w = rect.width().max(rect.height() * d.aspect).max(20.0);
        let n = d.frames.len() + 1;
        d.frames.push(DeckFrame { name: format!("Vista {n}"), page, cx: rect.center().x, cy: rect.center().y, w, ..Default::default() });
        self.deck_sel = Some(d.frames.len() - 1);
        self.deck_set("Nueva vista", d);
    }

    /// The Deck tool on the Lienzo: a drag draws a new view (in the presentation's proportions);
    /// a click picks the view under it.
    pub(crate) fn deck_press(&mut self, page: usize, p: kurbo::Point) -> bool {
        let Some(d) = self.deck() else { return false };
        // The topmost view under the point.
        let hit = d.frames.iter().enumerate().rev().find(|(_, f)| {
            if f.page != page {
                return false;
            }
            let inv = (kurbo::Affine::translate((f.cx, f.cy)) * kurbo::Affine::rotate(f.angle.to_radians())).inverse() * p;
            inv.x.abs() <= f.w / 2.0 && inv.y.abs() <= f.w / d.aspect / 2.0
        });
        if let Some((i, _)) = hit {
            self.deck_sel = Some(i);
            self.drag = crate::tools::Drag::DeckMove { page, index: i, start: p };
            return true;
        }
        self.drag = crate::tools::Drag::DeckNew { page, start: p, cur: p };
        true
    }

    /// The views over the Lienzo: each one's outline and number (the chosen one marked).
    pub(crate) fn deck_overlay(&self, painter: &egui::Painter, view: Rect) {
        if self.persona != crate::app::Persona::Deck {
            return;
        }
        let Some(tab) = self.tab() else { return };
        let Some(d) = tab.doc.deck.as_deref() else { return };
        for (i, f) in d.frames.iter().enumerate() {
            let a = crate::canvas::xf_to_screen(tab, view, f.page);
            let pts: Vec<Pos2> = corners(f, d.aspect).iter().map(|q| {
                let s = a * *q;
                Pos2::new(s.x as f32, s.y as f32)
            }).collect();
            let on = self.deck_sel == Some(i);
            let col = if on { self.pal.accent } else { Color32::from_rgb(0xFF, 0x9F, 0x0A) };
            for k in 0..4 {
                painter.extend(egui::Shape::dashed_line(&[pts[k], pts[(k + 1) % 4]], egui::Stroke::new(if on { 2.0 } else { 1.4 }, col), 6.0, 4.0));
            }
            let badge = Rect::from_center_size(pts[0] + Vec2::new(12.0, 12.0), Vec2::new(22.0, 18.0));
            painter.rect_filled(badge, 6.0, col);
            painter.text(badge.center(), egui::Align2::CENTER_CENTER, format!("{}", i + 1), egui::FontId::proportional(11.5), Color32::WHITE);
        }
        if let crate::tools::Drag::DeckNew { page, start, cur } = &self.drag {
            let a = crate::canvas::xf_to_screen(tab, view, *page);
            let (s, c) = (a * *start, a * *cur);
            painter.rect_stroke(Rect::from_two_pos(Pos2::new(s.x as f32, s.y as f32), Pos2::new(c.x as f32, c.y as f32)), 2.0, egui::Stroke::new(1.5, self.pal.accent), egui::StrokeKind::Middle);
        }
    }

    /// Deck's options: the views (their order, place, size, turn and flight), the
    /// presentation's proportions, projecting it and exporting it as a web page.
    pub(crate) fn deck_options(&mut self, ui: &mut egui::Ui) {
        use crate::theme::{pslider, section};
        let pal = self.pal;
        let Some(mut d) = self.deck() else { return };
        let before = d.clone();
        let page = self.tab().map(|t| t.page).unwrap_or(0);
        let mut present = false;
        let mut export = false;
        let mut add_view = false;
        section(ui, &pal, "Presentación", None, |ui| {
            crate::theme::note(ui, "Pon el contenido en el Lienzo y marca vistas: la cámara vuela de una a otra acercándose, girando y desplazándose. Con la herramienta Vistas, arrastra en el Lienzo para marcar una.");
            ui.horizontal_wrapped(|ui| {
                if crate::dialogs_ui::primary(ui, &pal, "Presentar") {
                    present = true;
                }
                if ui.button("Exportar página web…").tip("Un archivo HTML que cualquier navegador muestra igual: teclas, clic o la barra para avanzar").clicked() {
                    export = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Proporción");
                let mut k = if (d.aspect - 16.0 / 9.0).abs() < 0.01 { 0 } else if (d.aspect - 4.0 / 3.0).abs() < 0.01 { 1 } else { 2 };
                if crate::theme::segmented(ui, &pal, &mut k, &[(0, "16:9"), (1, "4:3"), (2, "1:1")], ui.available_width()) {
                    d.aspect = [16.0 / 9.0, 4.0 / 3.0, 1.0][k];
                }
            });
            ui.checkbox(&mut d.loops, "Volver al principio al terminar");
        });
        section(ui, &pal, "Vistas", None, |ui| {
            let mut swap: Option<(usize, usize)> = None;
            let mut remove = None;
            let n = d.frames.len();
            for (i, f) in d.frames.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let on = self.deck_sel == Some(i);
                    if ui.selectable_label(on, format!("{}", i + 1)).clicked() {
                        self.deck_sel = Some(i);
                    }
                    ui.add(egui::TextEdit::singleline(&mut f.name).desired_width((ui.available_width() - 132.0).max(40.0)));
                    if ui.add_enabled(i > 0, egui::Button::new("↑").small()).tip("Antes").clicked() {
                        swap = Some((i, i - 1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("↓").small()).tip("Después").clicked() {
                        swap = Some((i, i + 1));
                    }
                    if ui.small_button("−").tip("Quitar la vista").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some((a, b)) = swap {
                d.frames.swap(a, b);
                self.deck_sel = Some(b);
            }
            if let Some(i) = remove {
                d.frames.remove(i);
                self.deck_sel = None;
            }
            if d.frames.is_empty() {
                crate::theme::empty_state(ui, &pal, "Ninguna vista todavía", "Arrastra con la herramienta Vistas en el Lienzo, o añade la parte que se ve ahora.");
            }
            if ui.button("+ Vista de lo que se ve").tip("Una vista con la parte del Lienzo que se ve ahora").clicked() {
                add_view = true;
            }
        });
        if let Some(i) = self.deck_sel.filter(|i| *i < d.frames.len()) {
            section(ui, &pal, "Vista elegida", None, |ui| {
                let f = &mut d.frames[i];
                egui::Grid::new("deck-frame").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    for (label, v) in [("X", &mut f.cx), ("Y", &mut f.cy), ("Ancho", &mut f.w)] {
                        ui.label(label);
                        crate::theme::num_field!(ui, v, ui.add(crate::units::Num::new(v).speed(1.0).max_decimals(1).suffix(" pt")));
                        ui.end_row();
                    }
                });
                pslider(ui, "Giro", &mut f.angle, -180.0..=180.0, "°", 0, false).tip("La cámara gira para mostrarla derecha");
                pslider(ui, "Duración del vuelo", &mut f.duration, 0.0..=6.0, " s", 1, false).tip("Lo que tarda la cámara en llegar a esta vista");
                ui.horizontal(|ui| {
                    ui.label("Ritmo");
                    crate::theme::combo("deck-ease").selected_text(EASES[(f.ease as usize).min(2)]).show_ui(ui, |ui| {
                        for (k, e) in EASES.iter().enumerate() {
                            ui.selectable_value(&mut f.ease, k as u8, *e);
                        }
                    });
                });
                pslider(ui, "Avanzar sola a los", &mut f.auto, 0.0..=60.0, " s", 0, false).tip("0: espera a una tecla o un clic");
                ui.label(RichText::new("Notas").size(11.0).color(pal.muted));
                ui.add(egui::TextEdit::multiline(&mut f.notes).desired_rows(2).desired_width(f32::INFINITY));
                if ui.button("Tomar la parte que se ve").tip("La vista pasa a ser la parte del Lienzo que se ve ahora").clicked() {
                    if let Some(tab) = self.tab() {
                        let a = self.page_point(tab, self.canvas_rect.min).1;
                        let b = self.page_point(tab, self.canvas_rect.max).1;
                        let r = kurbo::Rect::from_points(a, b);
                        f.cx = r.center().x;
                        f.cy = r.center().y;
                        f.w = r.width().max(r.height() * d.aspect);
                        f.page = page;
                    }
                }
            });
        }
        if d != before {
            self.deck_set("Vistas", d.clone());
        }
        if add_view {
            self.deck_add(page, None);
        }
        if present {
            self.deck_start(0);
        }
        if export {
            self.deck_export();
        }
    }

    /// Projects the presentation from view `at`.
    pub(crate) fn deck_start(&mut self, at: usize) {
        let Some(d) = self.deck() else { return };
        let now = self.graph.now;
        if d.frames.is_empty() {
            self.notify("Marca al menos una vista para presentar.", now);
            return;
        }
        let f = &d.frames[at.min(d.frames.len() - 1)];
        self.deck_show = Some(Show { at: at.min(d.frames.len() - 1), from: Cam::of(f), started: now - 10.0, pages: vec![], sharp: None });
    }

    fn deck_export(&mut self) {
        let now = self.graph.now;
        let Some(tab) = self.tab() else { return };
        let d = tab.doc.deck.as_deref().cloned().unwrap_or_default();
        let page = tab.doc.html_safe_title();
        let text = html(tab, &d);
        let Some(path) = crate::fileio::pick_save(&page, "html") else { return };
        match std::fs::write(&path, text) {
            Ok(()) => self.notify("Presentación guardada como página web.", now),
            Err(e) => self.notify(format!("No se pudo guardar: {e}"), now),
        }
    }

    /// The presentation over everything, while it's shown: the camera flying between the views;
    /// the arrows, space, a click and the wheel move on, Esc ends it.
    pub(crate) fn deck_show_ui(&mut self, ctx: &egui::Context) {
        let Some(mut show) = self.deck_show.take() else { return };
        let Some(d) = self.deck() else { return };
        if d.frames.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let screen = ctx.content_rect();
        let target = &d.frames[show.at.min(d.frames.len() - 1)];
        let k = if target.duration <= 0.0 { 1.0 } else { ((now - show.started) / target.duration).clamp(0.0, 1.0) };
        let cam = Cam::lerp(show.from, Cam::of(target), ease(target.ease, k));
        let resting = k >= 1.0;
        // The keys and clicks.
        let mut next: Option<isize> = None;
        let mut close = false;
        ctx.input(|i| {
            for e in &i.events {
                if let egui::Event::Key { key, pressed: true, .. } = e {
                    use egui::Key as K;
                    match key {
                        K::ArrowRight | K::ArrowDown | K::Space | K::PageDown | K::Enter => next = Some(1),
                        K::ArrowLeft | K::ArrowUp | K::PageUp | K::Backspace => next = Some(-1),
                        K::Home => next = Some(-(show.at as isize)),
                        K::End => next = Some(d.frames.len() as isize - 1 - show.at as isize),
                        K::Escape => close = true,
                        _ => {}
                    }
                }
            }
            if i.pointer.primary_clicked() {
                next = Some(if i.modifiers.shift { -1 } else { 1 });
            }
        });
        if resting && target.auto > 0.0 && now - show.started >= target.duration + target.auto {
            next = next.or(Some(1));
        }
        if close {
            return;
        }
        if let Some(step) = next {
            let n = d.frames.len() as isize;
            let mut to = show.at as isize + step;
            if to >= n {
                to = if d.loops { 0 } else { n - 1 };
            }
            let to = to.max(0) as usize;
            if to != show.at {
                show.from = cam;
                show.at = to;
                show.started = now;
                show.sharp = None;
            }
        }
        let page = target.page.min(self.tab().map(|t| t.doc.pages.len().saturating_sub(1)).unwrap_or(0));
        // The Lienzo drawn once, for the flights (as sharp as a large texture allows).
        if show.pages.len() <= page {
            show.pages.resize_with(page + 1, || None);
        }
        if show.pages[page].is_none() {
            if let Some(tab) = self.tab() {
                let pg = &tab.doc.pages[page];
                let scale = (4096.0 / pg.w.max(pg.h).max(1.0)).min(4.0);
                let ctxr = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(page as u32 + 1)), grid: None, stitches: false };
                if let Some(pm) = crate::render::render_page_image(&ctxr, pg, scale, false) {
                    let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                    show.pages[page] = Some((ctx.load_texture(format!("deck-page-{page}"), img, egui::TextureOptions::LINEAR), scale));
                }
            }
        }
        // At rest, the view drawn sharp at the screen's size.
        if resting && show.sharp.as_ref().is_none_or(|(i, _)| *i != show.at) {
            if let Some(tab) = self.tab() {
                let pg = &tab.doc.pages[page];
                let ppp = ctx.pixels_per_point() as f64;
                let (w, h) = ((screen.width() as f64 * ppp) as u32, (screen.height() as f64 * ppp) as u32);
                if let Some(mut pm) = tiny_skia::Pixmap::new(w.max(2), h.max(2)) {
                    pm.fill(tiny_skia::Color::from_rgba8(17, 17, 17, 255));
                    let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(w as f32, h as f32));
                    let xf = Cam::of(target).to_screen(r, d.aspect);
                    let ctxr = crate::render::Ctx { doc: &tab.doc, fonts: &self.fonts, layouts: &tab.layouts, outline: false, draft: false, page_number: std::cell::Cell::new(Some(page as u32 + 1)), grid: None, stitches: false };
                    crate::render::render_page(&ctxr, pg, &mut pm, xf, true);
                    let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                    show.sharp = Some((show.at, ctx.load_texture("deck-sharp", img, egui::TextureOptions::LINEAR)));
                }
            }
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("deck-show"));
        let painter = ctx.layer_painter(layer);
        painter.rect_filled(screen, 0.0, Color32::from_rgb(17, 17, 17));
        match (&show.sharp, resting) {
            (Some((i, tex)), true) if *i == show.at => {
                painter.image(tex.id(), screen, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            _ => {
                if let Some(Some((tex, scale))) = show.pages.get(page) {
                    if let Some(tab) = self.tab() {
                        let pg = &tab.doc.pages[page];
                        let xf = cam.to_screen(screen, d.aspect);
                        let q = |x: f64, y: f64| {
                            let p = xf * kurbo::Point::new(x, y);
                            Pos2::new(p.x as f32, p.y as f32)
                        };
                        let mut mesh = egui::Mesh::with_texture(tex.id());
                        let _ = scale;
                        for (p, uv) in [(q(0.0, 0.0), Pos2::new(0.0, 0.0)), (q(pg.w, 0.0), Pos2::new(1.0, 0.0)), (q(pg.w, pg.h), Pos2::new(1.0, 1.0)), (q(0.0, pg.h), Pos2::new(0.0, 1.0))] {
                            mesh.vertices.push(egui::epaint::Vertex { pos: p, uv, color: Color32::WHITE });
                        }
                        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                        painter.add(egui::Shape::mesh(mesh));
                    }
                }
            }
        }
        // Where it is, faintly, at the bottom.
        let label = format!("{} / {}{}", show.at + 1, d.frames.len(), if target.name.is_empty() { String::new() } else { format!(" · {}", target.name) });
        painter.text(Pos2::new(screen.center().x, screen.bottom() - 18.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(12.0), Color32::from_white_alpha(90));
        // The presentation takes the keys and the pointer while it's shown.
        egui::Area::new(egui::Id::new("deck-show-catch")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_exact_size(screen.size(), egui::Sense::click());
        });
        ctx.request_repaint();
        self.deck_show = Some(show);
    }
}

impl Document {
    /// The document's title as a file name.
    pub fn html_safe_title(&self) -> String {
        let t: String = self.title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        if t.trim().is_empty() { "Presentación".into() } else { t.trim().to_string() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flights_and_page() {
        let a = Cam { cx: 0.0, cy: 0.0, w: 100.0, angle: 170.0 };
        let b = Cam { cx: 100.0, cy: 0.0, w: 400.0, angle: -170.0 };
        let m = Cam::lerp(a, b, 0.5);
        // The short way round, and the zoom by its logarithm (lifted midway).
        assert!((m.angle - 180.0).abs() < 1e-9);
        assert!(m.w > 200.0);
        assert!((ease(1, 0.5) - 0.5).abs() < 1e-9);
        let tab = crate::app::DocTab::new(crate::sample::sample_document(), None);
        let d = Deck { frames: vec![DeckFrame { name: "Uno".into(), cx: 100.0, cy: 100.0, ..Default::default() }], ..Default::default() };
        let page = html(&tab, &d);
        assert!(page.contains("<svg") && page.contains("const F=[{cx:100.000"));
    }
}
