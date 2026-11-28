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

fn main() -> eframe::Result {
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
