//! PressCraft on Android: the activity starts here and runs the same app as the desktop.
//! Build the APK with `cargo apk build -p presscraft-mobile --target aarch64-linux-android`
//! (or x86_64-linux-android for the emulator). iOS and iPadOS use the `PressCraft` program
//! itself, packaged as an app bundle (see the README).

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    if let Err(e) = presscraft::run_android(app) {
        eprintln!("PressCraft: {e}");
    }
}
