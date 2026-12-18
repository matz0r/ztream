//! Embeds the app icon (and version info) into `ztream.exe` on Windows. Without
//! an icon resource, Explorer, the taskbar pin and the Start menu shortcut
//! (which points at `ztream.exe,0`) show a blank, generic icon.
//!
//! `assets/ztream.ico` is rendered from `assets/ztream-logo.svg` in sizes 16 to 256.

fn main() {
    // Taskbars can stretch a rectangular launcher icon to fill a square slot.
    // Center the original artwork with 100 transparent units above and below.
    println!("cargo:rerun-if-changed=assets/ztream-logo.svg");
    let logo = include_str!("assets/ztream-logo.svg");
    let icon = logo.replacen(
        r#"viewBox="0 0 1200 1000""#,
        r#"width="1200" height="1200" viewBox="0 -100 1200 1200""#,
        1,
    );
    assert_ne!(
        icon, logo,
        "Update the icon padding for the new logo dimensions"
    );
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("ztream-icon.svg"), icon).unwrap();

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
