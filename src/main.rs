// Release builds on Windows are GUI apps: no console window pops up next to the player.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod curation;
mod downloads;
mod favorites;
mod install;
mod logos;
mod player;
mod progress;
mod ui;
mod update;
#[cfg(target_os = "linux")]
mod x11_fullscreen;
mod xtream;

use eframe::egui;

pub const LOGO_SVG: &[u8] = include_bytes!("../assets/ztream-logo.svg");

/// The logo as an egui image source (rendered via egui_extras' SVG loader).
pub fn logo() -> egui::Image<'static> {
    egui::Image::from_bytes("bytes://ztream-logo.svg", LOGO_SVG)
}

/// Rasterize the (non-square) logo onto a transparent square canvas for the window icon.
fn window_icon() -> Option<egui::IconData> {
    const SIDE: usize = 256;
    let img = egui_extras::image::load_svg_bytes_with_size(
        LOGO_SVG,
        egui::load::SizeHint::Width(SIDE as u32),
        &Default::default(),
    )
    .ok()?;
    let [w, h] = img.size;
    let side = w.max(h);
    let (ox, oy) = ((side - w) / 2, (side - h) / 2);
    let mut rgba = vec![0u8; side * side * 4];
    for y in 0..h {
        for x in 0..w {
            let i = ((y + oy) * side + x + ox) * 4;
            rgba[i..i + 4].copy_from_slice(&img.pixels[y * w + x].to_srgba_unmultiplied());
        }
    }
    Some(egui::IconData {
        rgba,
        width: side as u32,
        height: side as u32,
    })
}

/// Release builds on Windows have no console, so a startup failure (e.g. no
/// usable OpenGL driver) would otherwise vanish silently. Show it in a dialog.
#[cfg(windows)]
fn report_fatal(msg: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, caption) = (wide(msg), wide("ztream"));
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn report_fatal(msg: &str) {
    eprintln!("{msg}");
}

/// Lets `--version`, `--install` etc. print to the terminal they were run from.
/// Without a console (started from Explorer) or with redirected output (run by
/// the updater) nothing changes.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: plain Win32 calls without pointers.
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_console() {}

/// Command-line modes: `--version`, `--update`, `--install`, `--uninstall`.
/// Returns None to start the player.
fn command_line() -> Option<std::process::ExitCode> {
    let first = std::env::args().nth(1)?;
    if !first.starts_with("--") {
        return None;
    }
    attach_console();
    let result = match first.as_str() {
        // Asked by the updater, to check a download before installing it.
        "--version" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        // Same as the Update button, from the command line.
        "--update" => update::update_now().map(|updated| match updated {
            Some(version) => println!("Updated ztream to {version}"),
            None => println!("ztream {} is up to date", env!("CARGO_PKG_VERSION")),
        }),
        // Same as Settings → Install & updates, without the UI. The updater runs
        // the downloaded program with `--install`.
        "--install" => install::install_running()
            .map(|location| println!("Installed ztream to {}", location.binary.display())),
        "--uninstall" => install::Location::user()
            .and_then(|location| location.uninstall())
            .map(|()| println!("Uninstalled ztream")),
        _ => Err(format!(
            "unknown option {first}\nusage: ztream [--version | --update | --install | --uninstall]"
        )),
    };
    Some(match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    })
}

#[cfg(target_os = "linux")]
fn retry_with_software_opengl(error: &eframe::Error) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;

    if !matches!(
        error,
        eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..)
    ) || (std::env::var("__GLX_VENDOR_LIBRARY_NAME").as_deref() == Ok("mesa")
        && std::env::var("LIBGL_ALWAYS_SOFTWARE").as_deref() == Ok("1"))
    {
        return Ok(());
    }

    // The OpenGL loader and winit have already initialized in this process.
    // Start fresh so Mesa sees the overrides before either initializes again.
    let executable = std::env::current_exe()?;
    eprintln!("OpenGL initialization failed ({error}). Retrying with Mesa software rendering.");
    Err(std::process::Command::new(executable)
        .args(std::env::args_os().skip(1))
        .env("__GLX_VENDOR_LIBRARY_NAME", "mesa")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .exec())
}

fn main() -> std::process::ExitCode {
    if let Some(code) = command_line() {
        return code;
    }
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            #[cfg(target_os = "linux")]
            if let Err(retry_error) = retry_with_software_opengl(&e) {
                eprintln!("Could not restart with Mesa software rendering: {retry_error}");
            }
            report_fatal(&format!("ztream could not start:\n\n{e}"));
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ztream")
        .with_app_id("ztream")
        .with_inner_size([1280.0, 780.0])
        .with_min_inner_size([720.0, 420.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "ztream",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(app::ZtreamApp::new(cc)?))
        }),
    )
}
