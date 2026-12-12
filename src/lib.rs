//! PressCraft: illustration, page layout and photo editing in one app — the modes Draw, Form and
//! Pixel share one document (Trace, Graph and Chart are being prepared); PDF is its own file
//! format; the window follows Pixelmator Pro (the tools bar and the tool's options on the left,
//! layers on the right), in the FontCraft family's look. The whole app is this library: the
//! desktop program (main.rs), the Android package (mobile/) and the iOS and iPadOS app call it.
//!
//! `--screenshot <file.png>` opens the window without taking focus, draws about 120 frames,
//! saves the window's picture and quits (the automatic checks use it). `--studio draw|form|pixel`
//! opens a sample in that mode instead of the start window. `--selftest` checks the engines
//! without a window. `--version` prints the version; `--write-icons <folder>` writes the app's
//! icon at every size the installers need (packaging/).

mod actions;
mod arrowedit;
mod corneredit;
mod curvefit;
mod autoframe;
mod app;
mod booleans;
mod colormgmt;
mod colorui;
mod compose;
mod canvas;
mod dialogs;
mod dropstyle;
mod dialogs_ui;
mod dialogs_ui2;
mod export;
mod exportui;
mod fileio;
mod imgformats;
mod vecexport;
mod fontfile;
mod fontmode;
mod keys;
#[cfg(target_os = "macos")]
mod macbundle;
mod fillgizmo;
mod gradedit;
mod guides;
mod chart;
mod chartui;
mod duplicate;
mod formulas;
mod tablemode;
mod tablepointer;
mod harmony;
mod pdfwrite;
mod plot;
mod pdfread;
mod foreign;
mod pack;
mod packui;
mod stitch;
mod stitchmore;
mod tablesplit;
mod stitchui;
mod graph;
mod graphui;
mod forms;
mod figures;
mod selopts;
mod looks;
mod menustate;
mod cutting;
mod cuttools;
mod contour;
mod blends;
mod pagemove;
mod dims;
mod deck;
mod fontreq;
mod aimode;
mod datamerge;
mod codes;
mod codeui;
mod mathedit;
mod mathlayout;
mod mathobj;
mod mathocr;
mod mathui;
mod plotread;
mod svgtext;
mod filters;
mod icc;
mod icons;
mod interact;
mod interact2;
mod menus;
mod model;
mod model_ext;
mod ops;
mod ops2;
mod paints;
mod palettes;
mod panels;
mod print;
mod printsys;
mod print_preview;
mod print_ui;
mod raster;
mod render;
mod repeat;
mod review;
mod richtext;
mod sample;
mod selftest;
mod sidebar;
mod start;
mod strokes;
mod strokeui;
mod studio;
mod studio2;
mod styles;
mod tables;
mod tabruler;
mod text;
mod textedit;
mod textstyles;
mod textdialogs;
mod textimport;
pub mod docimport;
mod textpanels;
mod textpath;
mod shapes2;
mod shapelib;
mod snapping;
mod spell;
mod spot;
mod theme;
mod toolstrip;
mod tools;
mod units;
mod tooltest;
mod overflowtest;
mod trace;
mod traceui;
mod widths;
mod topbar;
mod vectorimport;
mod vfx;

use eframe::egui;
use std::path::PathBuf;

/// Runs PressCraft with the program's arguments (desktop, iOS and iPadOS).
pub fn run() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    // macOS: started from the bare program file, PressCraft runs again from an app bundle beside
    // it, so the system (and FontCraft) knows it as PressCraft.
    #[cfg(target_os = "macos")]
    {
        if let Some(code) = macbundle::relaunch_in_bundle(&args) {
            std::process::exit(code);
        }
        macbundle::follow_parent();
    }
    if args.iter().any(|a| a == "--selftest") {
        std::process::exit(if selftest::run() { 0 } else { 1 });
    }
    // Every installed family, as the font list and the text use them (its checks of fonts).
    if args.iter().any(|a| a == "--fonttest") {
        std::process::exit(if selftest::font_test() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--version") {
        println!("PressCraft {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }
    // The installers' icons, drawn from the app's own icon (packaging/ calls it).
    if let Some(i) = args.iter().position(|a| a == "--write-icons") {
        let dir = args.get(i + 1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        match icons::write_app_icons(&dir) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("no se pudieron escribir los iconos: {e}");
                std::process::exit(1);
            }
        }
    }
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Documents given on the command line (or by the Finder) open at start.
    let mut open: Vec<PathBuf> = vec![];
    let mut skip = false;
    for a in args.iter().skip(1) {
        if skip {
            skip = false;
            continue;
        }
        if a == "--screenshot" || a == "--studio" {
            skip = true;
            continue;
        }
        if !a.starts_with("--") && !a.starts_with("-psn") {
            open.push(PathBuf::from(a));
        }
    }
    // PRESSCRAFT_WINDOW=WxH opens the window at another size (checks of small screens).
    let size = std::env::var("PRESSCRAFT_WINDOW").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?]))).unwrap_or([1440.0, 900.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([900.0, 600.0])
        .with_title("PressCraft")
        // On Linux, the name of the menu entry (presscraft.desktop) that the dock shows for it.
        .with_app_id("presscraft")
        .with_icon(std::sync::Arc::new(icons::window_icon()))
        .with_drag_and_drop(true);
    // macOS: the top bar lives in the title bar (Pixelmator Pro's unified look).
    #[cfg(target_os = "macos")]
    {
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    // The test of every tool (PRESSCRAFT_TEST=alltools) also opens quietly and always ends.
    let tool_test = std::env::var("PRESSCRAFT_TEST").as_deref() == Ok("alltools");
    if tool_test && screenshot.is_none() {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(900));
            eprintln!("alltools: no terminó en 15 minutos (¿pantalla apagada o bloqueada?)");
            std::process::exit(2);
        });
        viewport = viewport.with_active(false);
    }
    // --screenshot: the window opens without taking focus, so a check never gets in the way of
    // what the person is doing; on Windows also behind other windows (a covered window still
    // draws there; on macOS and Linux it may stop drawing, so it isn't lowered).
    if screenshot.is_some() {
        // A window nobody can see (the display asleep, the screen locked) may never draw, and the
        // picture's own time limit only runs while it draws: this one always ends the run.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(150));
            eprintln!("screenshot: la ventana no se dibujó en 150 s (¿pantalla apagada o bloqueada?)");
            std::process::exit(2);
        });
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    {
        if screenshot.is_some() {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    #[cfg(target_os = "ios")]
    mobile_graphics(&mut options.wgpu_options);
    eframe::run_native("PressCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot, open)))))
}

/// Android: the activity's entry point (the `mobile` package builds it into the APK).
#[cfg(target_os = "android")]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) -> eframe::Result<()> {
    let mut options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    mobile_graphics(&mut options.wgpu_options);
    eframe::run_native("PressCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, None, vec![])))))
}

/// Phones and tablets ask the graphics chip only for what PressCraft needs, at the screen's own
/// resolution: some iPhones and iPads (and the iOS simulator) can't give egui's desktop defaults,
/// and without this the app closed itself as soon as it started.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn mobile_graphics(cfg: &mut eframe::WgpuConfiguration) {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;
    cfg.wgpu_setup = WgpuSetup::CreateNew(WgpuSetupCreateNew {
        device_descriptor: std::sync::Arc::new(|adapter: &wgpu::Adapter| wgpu::DeviceDescriptor {
            label: Some("PressCraft"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }),
        ..WgpuSetupCreateNew::without_display_handle()
    });
}
