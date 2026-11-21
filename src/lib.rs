//! PressCraft: illustration, page layout and photo editing in one app — the modes Draw, Form and
//! Pixel share one document (Trace, Graph and Chart are being prepared); PDF is its own file
//! format; the window follows Pixelmator Pro (layers on the left, tools and their options on the
//! right), in the FontCraft family's look. The whole app is this library: the desktop program
//! (main.rs), the Android package (mobile/) and the iOS and iPadOS app call it.
//!
//! `--screenshot <file.png>` opens the window without taking focus, draws about 120 frames,
//! saves the window's picture and quits (the automatic checks use it). `--studio draw|form|pixel`
//! opens a sample in that mode instead of the start window. `--selftest` checks the engines
//! without a window.

mod actions;
mod app;
mod booleans;
mod canvas;
mod dialogs;
mod dialogs_ui;
mod dialogs_ui2;
mod export;
mod fileio;
mod filters;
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
mod raster;
mod render;
mod sample;
mod selftest;
mod sidebar;
mod start;
mod strokes;
mod studio;
mod studio2;
mod tables;
mod text;
mod textedit;
mod theme;
mod toolstrip;
mod tools;
mod topbar;
mod vfx;

use eframe::egui;
use std::path::PathBuf;

/// Runs PressCraft with the program's arguments (desktop, iOS and iPadOS).
pub fn run() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--selftest") {
        std::process::exit(if selftest::run() { 0 } else { 1 });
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
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([900.0, 600.0])
        .with_title("PressCraft")
        .with_icon(std::sync::Arc::new(icons::window_icon()))
        .with_drag_and_drop(true);
    // macOS: the top bar lives in the title bar (Pixelmator Pro's unified look).
    #[cfg(target_os = "macos")]
    {
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    // --screenshot: the window opens without taking focus, so a check never gets in the way of
    // what the person is doing; on Windows also behind other windows (a covered window still
    // draws there; on macOS and Linux it may stop drawing, so it isn't lowered).
    if screenshot.is_some() {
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
    eframe::run_native("PressCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot, open)))))
}

/// Android: the activity's entry point (the `mobile` package builds it into the APK).
#[cfg(target_os = "android")]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) -> eframe::Result<()> {
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    eframe::run_native("PressCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, None, vec![])))))
}
