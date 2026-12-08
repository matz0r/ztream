//! Embeds the app icon (and version info) into `ztream.exe` on Windows. Without
//! an icon resource, Explorer, the taskbar pin and the Start menu shortcut
//! (which points at `ztream.exe,0`) show a blank, generic icon.
//!
//! `assets/ztream.ico` is rendered from `assets/ztream-logo.svg` in sizes 16 to 256.

fn main() {
    println!("cargo:rerun-if-changed=assets/ztream.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/ztream.ico")
            .set("FileDescription", "ztream")
            .set("ProductName", "ztream");
        if let Err(e) = res.compile() {
            panic!("Could not embed the Windows icon: {e}");
        }
    }
}
