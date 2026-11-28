mod browser;
mod downloads;
pub mod movies_x; // Movies X (experimental)
mod player_view;
mod settings;
pub mod updates;

use chrono::TimeZone as _;
use eframe::egui;
use eframe::egui::IntoAtoms as _;

/// A full-width, single-line selectable list entry with left-aligned text.
pub fn list_row(ui: &mut egui::Ui, selected: bool, text: &str, height: f32) -> egui::Response {
    ui.add(row_button(
        selected,
        text,
        ui.available_width(),
        height,
        None,
    ))
}

/// Width reserved on the left of a row for the favorite star.
fn star_slot(height: f32) -> f32 {
    height * 0.8
}

/// Selectable row button; `leading` reserves empty space before the text (for an icon).
/// The trailing grow atom keeps the text left-aligned.
fn row_button(
    selected: bool,
    text: &str,
    width: f32,
    height: f32,
    leading: Option<f32>,
) -> egui::Button<'_> {
    let atoms: egui::Atoms<'_> = match leading {
        Some(w) => (
            egui::Atom::custom(egui::IdSalt::new("row_icon"), egui::vec2(w, w)),
            text,
        )
            .into_atoms(),
        None => text.into_atoms(),
    };
    egui::Button::selectable(selected, atoms)
        .truncate()
        .right_text("")
        .min_size(egui::vec2(width, height))
}

/// The row of the "Favorites" pseudo-category: a filled star before the label.
pub fn star_label_row(
    ui: &mut egui::Ui,
    selected: bool,
    text: &str,
    height: f32,
) -> egui::Response {
    let resp = ui.add(row_button(
        selected,
        text,
        ui.available_width(),
        height,
        Some(star_slot(height)),
    ));
    let c = star_center(ui, resp.rect, height);
    paint_star(ui.painter(), c, height * 0.32, true, FAV_COLOR);
    resp
}

fn star_center(ui: &egui::Ui, row: egui::Rect, height: f32) -> egui::Pos2 {
    egui::pos2(
        row.left() + ui.spacing().button_padding.x + star_slot(height) / 2.0,
        row.center().y,
    )
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn fmt_clock(ts: i64) -> String {
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn fmt_date(ts: i64) -> String {
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

pub const FAV_COLOR: egui::Color32 = egui::Color32::from_rgb(255, 196, 46);

/// A five-pointed star (filled or outlined), drawn as a mesh so it needs no font glyph.
pub fn paint_star(
    p: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    filled: bool,
    color: egui::Color32,
) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let pts: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { radius } else { radius * 0.45 };
            let a = -FRAC_PI_2 + i as f32 * PI / 5.0;
            center + egui::vec2(a.cos() * r, a.sin() * r)
        })
        .collect();
    if filled {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, color);
        for &pt in &pts {
            mesh.colored_vertex(pt, color);
        }
        for i in 0..10u32 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
        }
        p.add(mesh);
    } else {
        p.add(egui::Shape::closed_line(pts, egui::Stroke::new(1.3, color)));
    }
}

/// Download icon: an arrow pointing down onto a line, fitted into a square of `size`.
pub fn paint_download_icon(p: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let s = size / 18.0; // design grid is 18×18
    let pt = |x: f32, y: f32| center + egui::vec2(x * s, y * s);
    let stroke = egui::Stroke::new(1.8 * s, color);
    p.line_segment([pt(0.0, -8.0), pt(0.0, 3.5)], stroke);
    p.line(vec![pt(-5.0, -1.5), pt(0.0, 3.5), pt(5.0, -1.5)], stroke);
    p.line_segment([pt(-7.0, 8.0), pt(7.0, 8.0)], stroke);
}

/// A clickable star toggle.
pub fn star_button(ui: &mut egui::Ui, is_fav: bool, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let color = if is_fav {
        FAV_COLOR
    } else if resp.hovered() {
        egui::Color32::from_gray(220)
    } else {
        egui::Color32::from_gray(130)
    };
    paint_star(ui.painter(), rect.center(), size * 0.42, is_fav, color);
    let tip = if is_fav {
        "Remove from favorites (S)"
    } else {
        "Add to favorites (S)"
    };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// The image slot of a row: shows `tex`, or a letter badge for `fallback` until/unless one exists.
pub struct RowLogo<'a> {
    pub tex: Option<&'a egui::TextureHandle>,
    pub fallback: &'a str,
    pub size: egui::Vec2,
}

/// Channel logo slot for a row of the given height (logos are usually wider than tall).
pub fn logo_size(height: f32) -> egui::Vec2 {
    egui::vec2(height * 1.5, height * 0.8)
}

/// Movie poster slot (2:3 portrait) for a row of the given height.
pub fn poster_size(height: f32) -> egui::Vec2 {
    let h = height - 6.0;
    egui::vec2(h * 2.0 / 3.0, h)
}

/// A list row: favorite star, logo/poster, left-aligned text, optional right text.
/// Returns the row response and whether the star was clicked.
pub fn fav_row(
    ui: &mut egui::Ui,
    selected: bool,
    text: &str,
    height: f32,
    is_fav: bool,
    logo: RowLogo<'_>,
    right: &str,
) -> (egui::Response, bool) {
    let star_id = egui::IdSalt::new("row_star");
    let logo_id = egui::IdSalt::new("row_logo");
    let star_atom = egui::Atom::custom(star_id, egui::vec2(star_slot(height), height * 0.6));
    let atoms = (star_atom, egui::Atom::custom(logo_id, logo.size), text).into_atoms();
    let out = egui::Button::selectable(selected, atoms)
        .truncate()
        .right_text(
            egui::RichText::new(right)
                .small()
                .color(ui.visuals().weak_text_color()),
        )
        .min_size(egui::vec2(ui.available_width(), height))
        .atom_ui(ui);
    let row = out.response.clone();

    if let Some(r) = out.rect(logo_id) {
        match logo.tex {
            Some(tex) => crate::logos::paint_fitted(ui.painter(), r, tex),
            None => crate::logos::paint_badge(ui.painter(), r, logo.fallback),
        }
    }

    let center = out
        .rect(star_id)
        .map_or_else(|| star_center(ui, row.rect, height), |r| r.center());
    let star_rect = egui::Rect::from_center_size(center, egui::vec2(star_slot(height), height));
    // Registered after the row, so it sits on top and takes clicks on the star.
    let star = ui.interact(star_rect, row.id.with("fav"), egui::Sense::click());

    // Outline only on hover to keep long lists calm; favorites always show.
    if is_fav || row.hovered() || star.hovered() {
        let color = if is_fav {
            FAV_COLOR
        } else if star.hovered() {
            egui::Color32::from_gray(230)
        } else {
            egui::Color32::from_gray(120)
        };
        paint_star(ui.painter(), center, height.min(24.0) * 0.32, is_fav, color);
    }
    let star = star.on_hover_cursor(egui::CursorIcon::PointingHand);
    (row, star.clicked())
}
