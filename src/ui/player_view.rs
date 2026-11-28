use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Layout, Rect, Sense, UiBuilder, pos2, vec2};

use crate::app::{Action, Loadable, NowPlaying, Playing, ZtreamApp};

use super::{fmt_clock, fmt_time};

const CONTROLS_TIMEOUT: Duration = Duration::from_millis(2500);

impl ZtreamApp {
    pub fn video_area(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let resp = ui.allocate_rect(rect, Sense::click());
                let state = self
                    .player
                    .as_ref()
                    .map(|p| p.state.clone())
                    .unwrap_or_default();

                if let Some(p) = &self.player
                    && state.active
                {
                    ui.painter().add(p.paint_callback(rect));
                } else {
                    let text = if self.player.is_none() {
                        "Video player unavailable"
                    } else if self.reconnect.is_some() {
                        "Reconnecting…"
                    } else {
                        "Open Live TV, Movies or Series at the top to pick something"
                    };
                    let logo_w = (rect.width() * 0.3).clamp(120.0, 360.0);
                    let logo_rect = Rect::from_center_size(
                        rect.center() - vec2(0.0, logo_w * 0.45),
                        vec2(logo_w, logo_w * 1000.0 / 1200.0),
                    );
                    crate::logo()
                        .tint(Color32::from_white_alpha(70))
                        .paint_at(ui, logo_rect);
                    ui.painter().text(
                        rect.center() + vec2(0.0, logo_w * 0.15),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(20.0),
                        Color32::from_gray(110),
                    );
                }

                if resp.double_clicked() {
                    actions.push(Action::ToggleFullscreen);
                }

                let moved =
                    ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down());
                if moved && resp.hovered() {
                    self.last_activity = Instant::now();
                }
                let bar = Rect::from_min_max(
                    pos2(rect.left(), rect.bottom() - self.controls_height(&state)),
                    rect.right_bottom(),
                );
                let over_bar = ui
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|p| bar.contains(p));
                let show_controls = state.active
                    && (self.last_activity.elapsed() < CONTROLS_TIMEOUT
                        || state.paused
                        || over_bar
                        || self.seek_drag.is_some()
                        // Keep the bar while the track menu is open.
                        || egui::Popup::is_any_open(ui.ctx()));

                if state.active && !show_controls {
                    if resp.hovered() && self.fullscreen {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                    }
                } else if state.active {
                    // Re-check once the timeout runs out so the controls fade away.
                    ui.ctx().request_repaint_after(CONTROLS_TIMEOUT);
                }

                if state.active && state.buffering && !state.paused {
                    let r = Rect::from_center_size(rect.center(), vec2(48.0, 48.0));
                    ui.put(r, egui::Spinner::new().size(48.0).color(Color32::WHITE));
                    if let Some(pct) = state.cache_percent.filter(|p| *p < 100) {
                        ui.painter().text(
                            rect.center() + vec2(0.0, 44.0),
                            egui::Align2::CENTER_CENTER,
                            format!("Buffering {pct}%"),
                            egui::FontId::proportional(14.0),
                            Color32::WHITE,
                        );
                    }
                }

                if show_controls {
                    if self.fullscreen
                        && let Some(np) = &self.now_playing
                    {
                        let top = Rect::from_min_max(
                            rect.left_top(),
                            pos2(rect.right(), rect.top() + 40.0),
                        );
                        ui.painter()
                            .rect_filled(top, 0.0, Color32::from_black_alpha(160));
                        ui.painter().text(
                            top.left_center() + vec2(14.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            &np.title,
                            egui::FontId::proportional(18.0),
                            Color32::WHITE,
                        );
                    }
                    self.controls_bar(ui, bar, &state, actions);
                }
            });
    }

    fn controls_bar(
        &mut self,
        ui: &mut egui::Ui,
        bar: Rect,
        state: &crate::player::PlayerState,
        actions: &mut Vec<Action>,
    ) {
        // Soft gradient from transparent to dark so the controls float over the video.
        let mut mesh = egui::Mesh::default();
        let top = Color32::from_black_alpha(0);
        let bottom = Color32::from_black_alpha(200);
        mesh.colored_vertex(bar.left_top(), top);
        mesh.colored_vertex(bar.right_top(), top);
        mesh.colored_vertex(bar.right_bottom(), bottom);
        mesh.colored_vertex(bar.left_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);

        let live = self.playing_live();
        let inner = bar.shrink2(vec2(12.0, 6.0));

        // Movies/episodes: a full-width seek row above the buttons.
        let buttons_rect = match state.duration.filter(|_| !live && state.seekable) {
            Some(dur) => {
                let seek_rect = Rect::from_min_max(
                    inner.left_top(),
                    pos2(inner.right(), inner.top() + SEEK_ROW_H),
                );
                self.seek_row(ui, seek_rect, state, dur, actions);
                Rect::from_min_max(pos2(inner.left(), seek_rect.bottom()), inner.max)
            }
            None => inner,
        };

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(buttons_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let ui = &mut child;
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        ui.spacing_mut().item_spacing.x = 2.0;

        let (icon, tip) = if state.paused {
            (Icon::Play, "Play (Space)")
        } else {
            (Icon::Pause, "Pause (Space)")
        };
        if icon_button(ui, icon, tip, true).clicked() {
            actions.push(Action::TogglePause);
        }
        if icon_button(ui, Icon::Stop, "Stop", true).clicked() {
            actions.push(Action::Stop);
        }

        if live {
            ui.add_space(6.0);
            if icon_button(ui, Icon::Prev, "Previous channel (PgUp)", true).clicked() {
                actions.push(Action::Zap(-1));
            }
            if icon_button(ui, Icon::Next, "Next channel (PgDn)", true).clicked() {
                actions.push(Action::Zap(1));
            }
            let back = self.previous_live.is_some();
            if icon_button(ui, Icon::Back, "Back to previous channel (Backspace)", back).clicked() {
                actions.push(Action::PreviousChannel);
            }
            ui.add_space(10.0);
            live_badge(ui);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (icon, tip) = if self.fullscreen {
                (Icon::ExitFullscreen, "Exit fullscreen (F)")
            } else {
                (Icon::Fullscreen, "Fullscreen (F)")
            };
            if icon_button(ui, icon, tip, true).clicked() {
                actions.push(Action::ToggleFullscreen);
            }
            tracks_menu(ui, state, actions);
            ui.add_space(8.0);

            let mut vol = state.volume;
            ui.spacing_mut().slider_width = 90.0;
            if ui
                .add(egui::Slider::new(&mut vol, 0.0..=150.0).show_value(false))
                .on_hover_text(format!("Volume {:.0}%", state.volume))
                .changed()
            {
                actions.push(Action::SetVolume(vol));
            }
            let muted = state.muted || vol <= 0.0;
            let icon = if muted { Icon::Muted } else { Icon::Volume };
            if icon_button(ui, icon, "Mute (M)", true).clicked() {
                actions.push(Action::ToggleMute);
            }
        });
    }

    fn playing_live(&self) -> bool {
        matches!(
            self.now_playing,
            Some(NowPlaying {
                what: Playing::Live { .. },
                ..
            })
        )
    }

    /// Height of the controls overlay for the current stream.
    fn controls_height(&self, state: &crate::player::PlayerState) -> f32 {
        let seek = state.duration.is_some() && state.seekable && !self.playing_live();
        BUTTON_ROW_H + 12.0 + if seek { SEEK_ROW_H } else { 0.0 }
    }

    /// Elapsed time · seek slider · total time, spanning the whole bar.
    fn seek_row(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        state: &crate::player::PlayerState,
        dur: f64,
        actions: &mut Vec<Action>,
    ) {
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let ui = &mut child;
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        let mut pos = self
            .seek_drag
            .unwrap_or(state.time_pos.unwrap_or(0.0))
            .clamp(0.0, dur);
        // Fixed-width time labels so the slider doesn't jitter as digits change.
        let time_w = 64.0;
        let label = |ui: &mut egui::Ui, text: String, align: Align| {
            ui.allocate_ui_with_layout(
                vec2(time_w, rect.height()),
                Layout::left_to_right(Align::Center).with_main_align(align),
                |ui| ui.label(egui::RichText::new(text).monospace().size(12.0)),
            );
        };
        label(ui, fmt_time(pos), Align::Min);
        ui.spacing_mut().slider_width = (ui.available_width() - time_w - 8.0).max(40.0);
        let r = ui.add(egui::Slider::new(&mut pos, 0.0..=dur).show_value(false));
        if r.dragged() {
            self.seek_drag = Some(pos);
        }
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            actions.push(Action::SeekAbsolute(pos));
            self.seek_drag = None;
        }
        label(ui, fmt_time(dur), Align::Max);
    }

    /// The bar below the video: one line (compact) or extended with details / full EPG.
    pub fn info_panel(&mut self, ui: &mut egui::Ui) {
        let expanded = self.config.info_expanded;
        let height = if expanded { 280.0 } else { 46.0 };
        egui::Panel::bottom("info")
            .resizable(false)
            .exact_size(height)
            .show(ui, |ui| {
                ui.add_space(4.0);
                let np = self.now_playing.clone();
                let row_h = 34.0;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), row_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        // Right side first: expand toggle + tech info.
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if expand_toggle(ui, expanded).clicked() {
                                self.config.info_expanded = !expanded;
                                self.save_config();
                            }
                            if np.is_some() {
                                ui.label(egui::RichText::new(self.tech_info()).weak().small());
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| match &np {
                                Some(np) => self.summary_line(ui, np),
                                None => {
                                    ui.label(egui::RichText::new("Nothing playing").weak());
                                }
                            });
                        });
                    },
                );

                if expanded {
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| match &np {
                            Some(np) => self.details(ui, np),
                            None => shortcuts_help(ui),
                        });
                }
            });
    }

    /// Video size, codec and hardware decoder of the current stream.
    fn tech_info(&self) -> String {
        let Some(p) = &self.player else {
            return String::new();
        };
        let st = &p.state;
        let mut tech = Vec::new();
        if let Some((w, h)) = st.video_size {
            tech.push(format!("{w}×{h}"));
        }
        if let Some(c) = &st.video_codec {
            tech.push(c.split_whitespace().next().unwrap_or(c).to_string());
        }
        if let Some(hw) = &st.hwdec {
            tech.push(format!("hw: {hw}"));
        }
        tech.join(" · ")
    }

    fn live_logo(&mut self, stream_id: i64) -> Option<egui::TextureHandle> {
        let icon = self.session.as_ref().and_then(|s| {
            s.live
                .values()
                .filter_map(|l| l.ready())
                .flatten()
                .find(|x| x.stream_id == stream_id)
                .and_then(|x| x.stream_icon.clone())
        });
        self.logos.get(icon.as_deref()).cloned()
    }

    fn poster(&mut self, what: &Playing) -> Option<egui::TextureHandle> {
        let url = self.session.as_ref().and_then(|s| match what {
            Playing::Movie { stream_id } => s
                .vod
                .values()
                .filter_map(|l| l.ready())
                .flatten()
                .find(|x| x.stream_id == *stream_id)
                .and_then(|x| x.stream_icon.clone()),
            Playing::Episode { series_id, .. } => s
                .open_series
                .as_ref()
                .map(|o| &o.series)
                .filter(|x| x.series_id == *series_id)
                .or_else(|| {
                    s.series
                        .values()
                        .filter_map(|l| l.ready())
                        .flatten()
                        .find(|x| x.series_id == *series_id)
                })
                .and_then(|x| x.cover.clone()),
            Playing::Live { .. } => None,
        });
        self.logos.get(url.as_deref()).cloned()
    }

    /// The one-line summary: logo, favorite star, title and the most useful extra info.
    fn summary_line(&mut self, ui: &mut egui::Ui, np: &NowPlaying) {
        if let Playing::Live { stream_id, .. } = &np.what {
            let tex = self.live_logo(*stream_id);
            let (r, _) = ui.allocate_exact_size(vec2(52.0, 30.0), Sense::hover());
            match &tex {
                Some(tex) => crate::logos::paint_fitted(ui.painter(), r, tex),
                None => crate::logos::paint_badge(ui.painter(), r.shrink(3.0), &np.title),
            }
        }
        if self.current_favorite_action().is_some() {
            let is_fav = self.current_is_favorite();
            if super::star_button(ui, is_fav, 22.0).clicked() {
                self.actions.push(Action::ToggleFavCurrent);
            }
        }
        ui.add(egui::Label::new(egui::RichText::new(&np.title).strong().size(15.0)).truncate());

        match &np.what {
            Playing::Live { stream_id, .. } => {
                let now = chrono::Utc::now().timestamp();
                if let Some(current) = self
                    .epg_listings(*stream_id)
                    .and_then(|l| l.iter().find(|l| is_airing(l, now)).cloned())
                {
                    ui.separator();
                    ui.label(egui::RichText::new("NOW").strong().small());
                    ui.add(egui::Label::new(&current.title).truncate());
                    if let (Some(a), Some(b)) = (current.start_timestamp, current.stop_timestamp)
                        && b > a
                    {
                        let frac = ((now - a) as f32 / (b - a) as f32).clamp(0.0, 1.0);
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width(90.0)
                                .desired_height(5.0),
                        );
                        ui.label(
                            egui::RichText::new(format!("{} min left", (b - now) / 60))
                                .weak()
                                .small(),
                        );
                    }
                }
            }
            Playing::Movie { stream_id } => {
                let meta = self
                    .session
                    .as_ref()
                    .and_then(|s| s.vod_info.get(stream_id))
                    .and_then(|i| i.ready())
                    .map(|v| {
                        let i = &v.info;
                        [&i.genre, &i.release_date, &i.duration]
                            .into_iter()
                            .filter_map(|x| x.as_deref())
                            .collect::<Vec<_>>()
                            .join(" · ")
                    })
                    .unwrap_or_default();
                if !meta.is_empty() {
                    ui.separator();
                    ui.add(egui::Label::new(egui::RichText::new(meta).weak()).truncate());
                }
            }
            Playing::Episode { .. } => {}
        }
    }

    fn epg_listings(&self, stream_id: i64) -> Option<&Vec<crate::xtream::EpgListing>> {
        self.session
            .as_ref()
            .and_then(|s| s.epg.as_ref())
            .filter(|e| e.stream_id == stream_id)
            .and_then(|e| e.listings.ready())
    }

    /// Extended mode content.
    fn details(&mut self, ui: &mut egui::Ui, np: &NowPlaying) {
        match &np.what {
            Playing::Live { stream_id, .. } => self.epg_full(ui, *stream_id),
            Playing::Movie { stream_id } => {
                let poster = self.poster(&np.what);
                let info = self
                    .session
                    .as_ref()
                    .and_then(|s| s.vod_info.get(stream_id))
                    .map(|l| match l {
                        Loadable::Ready(v) => Some(v.info.clone()),
                        _ => None,
                    });
                ui.horizontal_top(|ui| {
                    poster_box(ui, poster.as_ref(), &np.title);
                    ui.vertical(|ui| match info {
                        Some(Some(i)) => {
                            let meta: Vec<&str> =
                                [&i.genre, &i.release_date, &i.duration, &i.rating]
                                    .into_iter()
                                    .filter_map(|x| x.as_deref())
                                    .collect();
                            if !meta.is_empty() {
                                ui.label(egui::RichText::new(meta.join(" · ")).weak());
                            }
                            if let Some(plot) = &i.plot {
                                ui.add_space(4.0);
                                ui.label(plot);
                            }
                            ui.add_space(4.0);
                            if let Some(d) = &i.director {
                                ui.label(
                                    egui::RichText::new(format!("Director: {d}")).weak().small(),
                                );
                            }
                            if let Some(cast) = &i.cast {
                                ui.label(
                                    egui::RichText::new(format!("Cast: {cast}")).weak().small(),
                                );
                            }
                        }
                        Some(None) => {
                            ui.spinner();
                        }
                        None => {}
                    });
                });
            }
            Playing::Episode { plot, .. } => {
                let poster = self.poster(&np.what);
                ui.horizontal_top(|ui| {
                    poster_box(ui, poster.as_ref(), &np.title);
                    match plot {
                        Some(plot) => ui.label(plot),
                        None => ui.label(egui::RichText::new("No description").weak()),
                    };
                });
            }
        }
    }

    /// Full EPG: everything the server returned that hasn't ended yet.
    fn epg_full(&self, ui: &mut egui::Ui, stream_id: i64) {
        let Some(epg) = self
            .session
            .as_ref()
            .and_then(|s| s.epg.as_ref())
            .filter(|e| e.stream_id == stream_id)
        else {
            return;
        };
        let list = match &epg.listings {
            Loadable::Loading => {
                ui.spinner();
                return;
            }
            Loadable::Failed(e) => {
                ui.label(egui::RichText::new(format!("No EPG: {e}")).weak());
                return;
            }
            Loadable::Ready(list) => list,
        };
        let now = chrono::Utc::now().timestamp();
        let upcoming: Vec<_> = list
            .iter()
            .filter(|l| l.stop_timestamp.is_none_or(|s| s > now))
            .collect();
        if upcoming.is_empty() {
            ui.label(egui::RichText::new("No program information").weak());
            return;
        }
        egui::Grid::new("epg_full")
            .num_columns(3)
            .spacing([14.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                for l in upcoming {
                    let airing = is_airing(l, now);
                    let times = match (l.start_timestamp, l.stop_timestamp) {
                        (Some(a), Some(b)) => format!("{}–{}", fmt_clock(a), fmt_clock(b)),
                        _ => String::new(),
                    };
                    let tag = if airing { "NOW" } else { "" };
                    ui.label(egui::RichText::new(tag).strong().small());
                    ui.label(egui::RichText::new(times).monospace());
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&l.title).strong());
                            if airing
                                && let (Some(a), Some(b)) = (l.start_timestamp, l.stop_timestamp)
                                && b > a
                            {
                                let frac = ((now - a) as f32 / (b - a) as f32).clamp(0.0, 1.0);
                                ui.add(
                                    egui::ProgressBar::new(frac)
                                        .desired_width(90.0)
                                        .desired_height(5.0),
                                );
                                ui.label(
                                    egui::RichText::new(format!("{} min left", (b - now) / 60))
                                        .weak()
                                        .small(),
                                );
                            }
                        });
                        if !l.description.is_empty() {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&l.description).weak()).wrap(),
                            );
                        }
                    });
                    ui.end_row();
                }
            });
    }
}

fn is_airing(l: &crate::xtream::EpgListing, now: i64) -> bool {
    l.start_timestamp.is_some_and(|a| a <= now) && l.stop_timestamp.is_none_or(|b| b > now)
}

fn poster_box(ui: &mut egui::Ui, tex: Option<&egui::TextureHandle>, fallback: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(120.0, 180.0), Sense::hover());
    match tex {
        Some(tex) => crate::logos::paint_fitted(ui.painter(), r, tex),
        None => crate::logos::paint_badge(ui.painter(), r, fallback),
    }
    ui.add_space(8.0);
}

/// Keyboard shortcuts, shown in extended mode while nothing plays.
fn shortcuts_help(ui: &mut egui::Ui) {
    egui::Grid::new("shortcuts")
        .num_columns(2)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            for (key, what) in [
                ("Space", "Play / pause"),
                ("F · double-click", "Fullscreen (Esc leaves)"),
                ("← / →", "Seek ±10 s"),
                ("↑ / ↓", "Volume"),
                ("PgUp / PgDn", "Previous / next channel"),
                ("S", "Toggle favorite"),
                ("M", "Mute"),
                ("Tab", "Show / hide lists"),
            ] {
                ui.label(egui::RichText::new(key).monospace().strong());
                ui.label(egui::RichText::new(what).weak());
                ui.end_row();
            }
        });
}

/// Chevron button switching between compact and extended mode.
fn expand_toggle(ui: &mut egui::Ui, expanded: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, 15.0, Color32::from_white_alpha(14));
    }
    let color = if hovered {
        Color32::WHITE
    } else {
        Color32::from_gray(170)
    };
    let c = rect.center();
    // Up when compact (panel grows upward), down when expanded.
    let dy = if expanded { 3.0 } else { -3.0 };
    ui.painter().add(egui::Shape::line(
        vec![c + vec2(-6.0, -dy), c + vec2(0.0, dy), c + vec2(6.0, -dy)],
        egui::Stroke::new(2.0, color),
    ));
    let tip = if expanded {
        "Show less"
    } else {
        "Show details and full EPG"
    };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// Separate pickers for audio and subtitles; each only appears when there is a choice.
/// Laid out right-to-left, so subtitles end up to the right of audio.
fn tracks_menu(ui: &mut egui::Ui, state: &crate::player::PlayerState, actions: &mut Vec<Action>) {
    use crate::player::TrackKind;
    let of = |kind| -> Vec<_> { state.tracks.iter().filter(|t| t.kind == kind).collect() };
    let audio = of(TrackKind::Audio);
    let subs = of(TrackKind::Subtitle);

    if !subs.is_empty() {
        let resp = icon_button(ui, Icon::Subtitles, "Subtitles", true);
        egui::Popup::menu(&resp).show(|ui| {
            track_list_header(ui, "SUBTITLES");
            let none = !subs.iter().any(|t| t.selected);
            if ui.selectable_label(none, "Off").clicked() {
                actions.push(Action::SelectTrack(TrackKind::Subtitle, None));
            }
            for t in &subs {
                if ui.selectable_label(t.selected, &t.label).clicked() {
                    actions.push(Action::SelectTrack(TrackKind::Subtitle, Some(t.id)));
                }
            }
        });
    }
    if audio.len() >= 2 {
        let resp = icon_button(ui, Icon::Audio, "Audio track", true);
        egui::Popup::menu(&resp).show(|ui| {
            track_list_header(ui, "AUDIO");
            for t in &audio {
                if ui.selectable_label(t.selected, &t.label).clicked() {
                    actions.push(Action::SelectTrack(TrackKind::Audio, Some(t.id)));
                }
            }
        });
    }
}

fn track_list_header(ui: &mut egui::Ui, title: &str) {
    ui.visuals_mut().override_text_color = None;
    ui.set_min_width(240.0);
    ui.label(egui::RichText::new(title).small().strong().weak());
}

const BUTTON_ROW_H: f32 = 36.0;
const SEEK_ROW_H: f32 = 22.0;
const ICON_BUTTON: f32 = 34.0;

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Back,
    Volume,
    Muted,
    Fullscreen,
    ExitFullscreen,
    Audio,
    Subtitles,
}

/// A fixed-size round button with a painted icon, so every control has the
/// same size and center regardless of which icon it shows.
fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(ICON_BUTTON, ICON_BUTTON), sense);
    let hovered = enabled && resp.hovered();
    if hovered {
        ui.painter().circle_filled(
            rect.center(),
            ICON_BUTTON / 2.0,
            Color32::from_white_alpha(28),
        );
    }
    let color = if !enabled {
        Color32::from_white_alpha(70)
    } else if hovered {
        Color32::WHITE
    } else {
        Color32::from_gray(225)
    };
    paint_control_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(18.0, 18.0)),
        icon,
        color,
    );
    let resp = resp.on_hover_text(tooltip);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn paint_control_icon(p: &egui::Painter, r: Rect, icon: Icon, color: Color32) {
    use egui::{Shape, Stroke};
    let c = r.center();
    let s = r.width() / 18.0; // 18×18 design grid
    let pt = |x: f32, y: f32| pos2(c.x + x * s, c.y + y * s);
    let stroke = Stroke::new(1.8 * s, color);
    let fill = |pts: Vec<egui::Pos2>| Shape::convex_polygon(pts, color, Stroke::NONE);
    match icon {
        // Optically centered: a triangle's visual center is left of its box center.
        Icon::Play => {
            p.add(fill(vec![pt(-4.5, -7.0), pt(-4.5, 7.0), pt(7.0, 0.0)]));
        }
        Icon::Pause => {
            p.rect_filled(
                Rect::from_min_max(pt(-6.0, -7.0), pt(-1.5, 7.0)),
                1.0 * s,
                color,
            );
            p.rect_filled(
                Rect::from_min_max(pt(1.5, -7.0), pt(6.0, 7.0)),
                1.0 * s,
                color,
            );
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_min_max(pt(-6.0, -6.0), pt(6.0, 6.0)),
                1.5 * s,
                color,
            );
        }
        Icon::Prev => {
            p.rect_filled(
                Rect::from_min_max(pt(-7.0, -6.5), pt(-4.8, 6.5)),
                0.5 * s,
                color,
            );
            p.add(fill(vec![pt(6.5, -6.5), pt(6.5, 6.5), pt(-4.0, 0.0)]));
        }
        Icon::Next => {
            p.rect_filled(
                Rect::from_min_max(pt(4.8, -6.5), pt(7.0, 6.5)),
                0.5 * s,
                color,
            );
            p.add(fill(vec![pt(-6.5, -6.5), pt(-6.5, 6.5), pt(4.0, 0.0)]));
        }
        Icon::Back => {
            // U-turn arrow: line right→down→left, arrow head on the left.
            p.add(Shape::line(
                vec![
                    pt(-4.0, -4.0),
                    pt(3.0, -4.0),
                    pt(6.5, -0.5),
                    pt(3.0, 3.0),
                    pt(-2.0, 3.0),
                ],
                stroke,
            ));
            p.add(fill(vec![pt(-7.5, -4.0), pt(-3.0, -8.0), pt(-3.0, 0.0)]));
        }
        Icon::Volume | Icon::Muted => {
            p.add(fill(vec![
                pt(-7.5, -3.0),
                pt(-4.0, -3.0),
                pt(-4.0, 3.0),
                pt(-7.5, 3.0),
            ]));
            p.add(fill(vec![
                pt(-4.0, -3.0),
                pt(1.0, -7.5),
                pt(1.0, 7.5),
                pt(-4.0, 3.0),
            ]));
            if matches!(icon, Icon::Muted) {
                p.line_segment([pt(3.5, -3.5), pt(8.0, 3.5)], stroke);
                p.line_segment([pt(8.0, -3.5), pt(3.5, 3.5)], stroke);
            } else {
                for (radius, alpha) in [(4.5, 1.0), (8.0, 0.7)] {
                    let pts: Vec<_> = (0..=12)
                        .map(|i| {
                            let a = -0.85 + 1.7 * i as f32 / 12.0;
                            pt(1.0 + radius * a.cos(), radius * a.sin())
                        })
                        .collect();
                    p.add(Shape::line(
                        pts,
                        Stroke::new(1.6 * s, color.gamma_multiply(alpha)),
                    ));
                }
            }
        }
        Icon::Fullscreen | Icon::ExitFullscreen => {
            // Four corner brackets, pointing out (enter) or in (exit).
            let out = matches!(icon, Icon::Fullscreen);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = if out { 7.0 } else { 2.5 };
                let k = pt(sx * corner, sy * corner);
                let len = if out { 4.0 } else { -4.0 };
                let a = pt(sx * (corner - len), sy * corner);
                let b = pt(sx * corner, sy * (corner - len));
                p.add(Shape::line(vec![a, k, b], stroke));
            }
        }
        Icon::Subtitles => {
            // Screen with two caption lines.
            let body = Rect::from_min_max(pt(-8.0, -6.0), pt(8.0, 6.0));
            p.rect_stroke(body, 2.5 * s, stroke, egui::StrokeKind::Middle);
            let line = Stroke::new(1.8 * s, color);
            p.line_segment([pt(-5.0, 0.5), pt(-1.0, 0.5)], line);
            p.line_segment([pt(1.5, 0.5), pt(5.0, 0.5)], line);
            p.line_segment([pt(-5.0, 3.0), pt(2.5, 3.0)], line);
        }
        Icon::Audio => {
            // Headphones.
            let arc: Vec<_> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                    pt(6.5 * a.cos(), 1.0 + 6.5 * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, stroke));
            p.rect_filled(
                Rect::from_min_max(pt(-8.0, 1.5), pt(-4.5, 7.5)),
                1.5 * s,
                color,
            );
            p.rect_filled(
                Rect::from_min_max(pt(4.5, 1.5), pt(8.0, 7.5)),
                1.5 * s,
                color,
            );
        }
    }
}

/// Red "LIVE" pill.
fn live_badge(ui: &mut egui::Ui) {
    let galley = egui::WidgetText::from(egui::RichText::new("LIVE").strong().size(11.0))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );
    let size = galley.size() + vec2(14.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, Color32::from_rgb(210, 45, 45));
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
}
