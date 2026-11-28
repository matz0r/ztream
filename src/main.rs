// Release builds on Windows are GUI apps: no console window pops up next to the player.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod downloads;
mod favorites;
mod logos;
mod player;
mod ui;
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

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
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
