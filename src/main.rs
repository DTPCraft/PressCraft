//! The PressCraft program for macOS, Windows, Linux, iOS and iPadOS: everything is in the
//! `presscraft` library (src/lib.rs).

// Windows: a window app, without a console window behind it (debug builds keep the console for
// their messages).
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result<()> {
    presscraft::run()
}
