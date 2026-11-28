//! The downloads popover: a card per download with poster, progress, speed and actions.

use eframe::egui::{self, Color32, Rect, Sense, Stroke, pos2, vec2};

use crate::app::ZtreamApp;
use crate::downloads::{DlState, fmt_eta, fmt_size, open_folder};

const WIDTH: f32 = 500.0;
const POSTER: egui::Vec2 = vec2(48.0, 72.0);
const BTN: f32 = 30.0;
const GREEN: Color32 = Color32::from_rgb(90, 200, 120);

/// What the user clicked this frame (applied after drawing).
#[derive(Default)]
struct Clicks {
    cancel: Option<u64>,
    retry: Option<u64>,
    remove: Option<u64>,
    clear: bool,
    close: bool,
    open_dir: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy)]
enum Icon {
    Close,
    Retry,
    Folder,
}

impl ZtreamApp {
    /// The downloads popover, anchored below the top bar's buttons.
    pub fn downloads_window(&mut self, ctx: &egui::Context) {
        self.downloads.update_speeds();
        if !self.show_downloads {
            return;
        }
        // Posters are fetched through the logo cache; grab them before borrowing the list.
        let posters: Vec<Option<egui::TextureHandle>> = self
            .downloads
            .items()
            .iter()
            .map(|d| d.info.image.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .map(|url| self.logos.get(url.as_deref()).cloned())
            .collect();

        let mut clicks = Clicks::default();
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(Color32::from_gray(24))
            .stroke(Stroke::new(1.0, Color32::from_gray(52)))
            .corner_radius(14)
            .inner_margin(16);
        egui::Window::new("Downloads")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_TOP, vec2(-14.0, 62.0))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                self.downloads_header(ui, &mut clicks);
                ui.add_space(10.0);
                let items = self.downloads.items();
                if items.is_empty() {
                    empty_state(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 200.0).clamp(160.0, 520.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        // Newest first.
                        for (d, poster) in items.iter().zip(&posters).rev() {
                            download_card(ui, d, poster.as_ref(), &mut clicks);
                        }
                    });
            });

        if clicks.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_downloads = false;
        }
        if let Some(id) = clicks.cancel {
            self.downloads.cancel(id);
        }
        if let Some(id) = clicks.retry {
            self.downloads.retry(id);
        }
        if let Some(id) = clicks.remove {
            self.downloads.remove(id);
        }
        if clicks.clear {
            self.downloads.clear_finished();
        }
        if let Some(dir) = clicks.open_dir
            && let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| open_folder(&dir))
        {
            self.set_status(format!("Could not open {}: {e}", dir.display()), true);
        }
        // Keep the progress bars moving.
        if self.downloads.active_count() > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// Title, a one-line summary of what's going on, and the window actions.
    fn downloads_header(&self, ui: &mut egui::Ui, clicks: &mut Clicks) {
        let items = self.downloads.items();
        let active: Vec<_> = items.iter().filter(|d| d.state().is_active()).collect();
        let summary = if active.is_empty() {
            match items.len() {
                0 => "No downloads".to_string(),
                1 => "1 download finished".to_string(),
                n => format!("{n} downloads finished"),
            }
        } else {
            let speed: f64 = active.iter().map(|d| d.speed()).sum();
            let mut s = match active.len() {
                1 => "1 active".to_string(),
                n => format!("{n} active"),
            };
            if speed > 0.0 {
                s.push_str(&format!(" · {}/s", fmt_size(speed as u64)));
            }
            s
        };
        let finished = items.iter().any(|d| !d.state().is_active());

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new("Downloads").size(24.0).strong());
                ui.label(egui::RichText::new(summary).size(16.0).weak());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Close (Esc)", None).clicked() {
                    clicks.close = true;
                }
                let dir = self.config.downloads.dir();
                let tip = format!("Open download folder\n{}", dir.display());
                if icon_button(ui, Icon::Folder, &tip, None).clicked() {
                    clicks.open_dir = Some(dir);
                }
                if finished
                    && ui
                        .add(
                            egui::Button::new(egui::RichText::new("Clear finished").size(14.0))
                                .fill(Color32::from_gray(36))
                                .corner_radius(12),
                        )
                        .clicked()
                {
                    clicks.clear = true;
                }
            });
        });
    }
}

fn empty_state(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(18.0);
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 28.0, Color32::from_gray(34));
        super::paint_download_icon(ui.painter(), r.center(), 26.0, Color32::from_gray(140));
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("Nothing downloaded yet")
                .size(18.0)
                .strong(),
        );
        ui.add_space(18.0);
    });
}

fn download_card(
    ui: &mut egui::Ui,
    d: &crate::downloads::Download,
    poster: Option<&egui::TextureHandle>,
    clicks: &mut Clicks,
) {
    let state = d.state();
    let (received, total) = d.progress();
    let accent = ui.visuals().selection.bg_fill;

    egui::Frame::new()
        .fill(Color32::from_gray(31))
        .corner_radius(10)
        .inner_margin(10)
        .show(ui, |ui| {
            // Leave room for the scroll bar on the right.
            ui.set_width(ui.available_width() - 12.0);
            ui.horizontal(|ui| {
                // Poster with rounded corners (letter badge while missing).
                let (pr, _) = ui.allocate_exact_size(POSTER, Sense::hover());
                ui.painter().rect_filled(pr, 5, Color32::from_gray(42));
                match poster {
                    Some(tex) => {
                        egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                            .corner_radius(5)
                            .paint_at(ui, pr)
                    }
                    None => crate::logos::paint_badge(ui.painter(), pr, &d.info.title),
                }
                ui.add_space(4.0);

                let buttons_w = BTN * 2.0 + ui.spacing().item_spacing.x;
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - buttons_w - 8.0).max(80.0));
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(
                        egui::Label::new(egui::RichText::new(&d.info.title).strong().size(17.0))
                            .truncate(),
                    )
                    .on_hover_text(d.dest.display().to_string());
                    if !d.info.subtitle.is_empty() {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&d.info.subtitle).size(14.0).weak(),
                            )
                            .truncate(),
                        );
                    }
                    ui.add_space(2.0);

                    let weak = ui.visuals().weak_text_color();
                    let (line, color) = match &state {
                        DlState::Queued => ("Waiting in queue".to_string(), weak),
                        DlState::Running => {
                            let mut parts = vec![match total {
                                Some(t) => format!("{} of {}", fmt_size(received), fmt_size(t)),
                                None => fmt_size(received),
                            }];
                            let speed = d.speed();
                            if speed > 0.0 {
                                parts.push(format!("{}/s", fmt_size(speed as u64)));
                                if let Some(t) = total {
                                    let left = t.saturating_sub(received) as f64 / speed;
                                    parts.push(format!("{} left", fmt_eta(left)));
                                }
                            }
                            (parts.join("  ·  "), weak)
                        }
                        DlState::Done => (format!("Completed  ·  {}", fmt_size(received)), GREEN),
                        DlState::Failed(e) => (format!("Failed: {e}"), ui.visuals().error_fg_color),
                        DlState::Cancelled => ("Cancelled".to_string(), weak),
                    };
                    let resp = ui.add(
                        egui::Label::new(egui::RichText::new(&line).size(15.0).color(color))
                            .truncate(),
                    );
                    if matches!(state, DlState::Failed(_)) {
                        resp.on_hover_text(&line);
                    }

                    if state == DlState::Running {
                        ui.add_space(3.0);
                        let frac = total.map(|t| (received as f64 / t as f64) as f32);
                        progress_bar(ui, frac, accent);
                    }
                });

                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match &state {
                        DlState::Queued | DlState::Running => {
                            if icon_button(
                                ui,
                                Icon::Close,
                                "Cancel",
                                Some(Color32::from_rgb(235, 90, 90)),
                            )
                            .clicked()
                            {
                                clicks.cancel = Some(d.id);
                            }
                        }
                        DlState::Done => {
                            if icon_button(ui, Icon::Close, "Remove from list", None).clicked() {
                                clicks.remove = Some(d.id);
                            }
                            if icon_button(ui, Icon::Folder, "Show in folder", None).clicked() {
                                clicks.open_dir = d.dest.parent().map(|p| p.to_path_buf());
                            }
                        }
                        DlState::Failed(_) | DlState::Cancelled => {
                            if icon_button(ui, Icon::Close, "Remove from list", None).clicked() {
                                clicks.remove = Some(d.id);
                            }
                            if icon_button(ui, Icon::Retry, "Try again", Some(accent)).clicked() {
                                clicks.retry = Some(d.id);
                            }
                        }
                    },
                );
            });
        });
}

/// A slim rounded bar; `None` shows an indeterminate sweep (size unknown).
fn progress_bar(ui: &mut egui::Ui, frac: Option<f32>, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 2.5, Color32::from_gray(50));
    match frac {
        Some(f) => {
            let f = f.clamp(0.0, 1.0);
            if f > 0.0 {
                let fill = Rect::from_min_size(r.min, vec2((r.width() * f).max(5.0), r.height()));
                p.rect_filled(fill, 2.5, color);
            }
        }
        None => {
            let t = ui.input(|i| i.time) as f32;
            let seg = r.width() * 0.3;
            let x = r.left() - seg + (t * 0.6).fract() * (r.width() + seg);
            let fill = Rect::from_min_max(pos2(x, r.top()), pos2(x + seg, r.bottom()));
            p.with_clip_rect(r).rect_filled(fill, 2.5, color);
        }
    }
}

/// A round, borderless icon button; `hover_color` tints the circle when hovered.
fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    hover_color: Option<Color32>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(BTN, BTN), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();
    let c = rect.center();
    if hovered {
        let bg = hover_color.map_or(Color32::from_white_alpha(22), |c| c.gamma_multiply(0.85));
        p.circle_filled(c, BTN / 2.0, bg);
    }
    let color = if hovered {
        Color32::WHITE
    } else {
        Color32::from_gray(165)
    };
    let s = BTN / 30.0;
    let pt = |x: f32, y: f32| c + vec2(x * s, y * s);
    let stroke = Stroke::new(1.7 * s, color);
    match icon {
        Icon::Close => {
            p.line_segment([pt(-5.0, -5.0), pt(5.0, 5.0)], stroke);
            p.line_segment([pt(5.0, -5.0), pt(-5.0, 5.0)], stroke);
        }
        Icon::Retry => {
            // Open circle (gap at the top) with a filled arrow head pointing into the gap.
            let r = 6.0;
            let (a0, a1) = (-60f32.to_radians(), 240f32.to_radians());
            let pts: Vec<_> = (0..=28)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f32 / 28.0;
                    pt(a.cos() * r, a.sin() * r)
                })
                .collect();
            p.line(pts, stroke);
            let end = pt(a1.cos() * r, a1.sin() * r);
            let dir = vec2(-a1.sin(), a1.cos()); // tangent, direction of travel
            let out = vec2(a1.cos(), a1.sin()); // radial
            let tri = vec![
                end + dir * 4.0 * s,
                end - dir * 1.0 * s + out * 3.6 * s,
                end - dir * 1.0 * s - out * 3.6 * s,
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Folder => {
            p.line(
                vec![
                    pt(-7.0, -5.0),
                    pt(-2.5, -5.0),
                    pt(-0.5, -3.0),
                    pt(7.0, -3.0),
                    pt(7.0, 6.0),
                    pt(-7.0, 6.0),
                    pt(-7.0, -5.0),
                ],
                stroke,
            );
            p.line_segment([pt(-7.0, -0.5), pt(7.0, -0.5)], stroke);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}
