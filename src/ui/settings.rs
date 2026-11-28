use eframe::egui;

use crate::app::{Action, SettingsSection, ZtreamApp};
use crate::config::{DEFAULT_USER_AGENT, DownloadSettings, PlaybackSettings, Profile};

/// Width of the settings (dialog and start screen).
const SETTINGS_W: f32 = 780.0;

/// Common user agents; some providers only serve known players.
const USER_AGENT_PRESETS: [(&str, &str); 4] = [
    ("ztream (default)", DEFAULT_USER_AGENT),
    ("VLC", "VLC/3.0.20 LibVLC/3.0.20"),
    (
        "Kodi",
        "Kodi/21.0 (X11; Linux x86_64) App_Bitness/64 Version/21.0",
    ),
    ("TiviMate", "TiviMate/4.7.0 (Linux; Android 12)"),
];
use crate::xtream::LiveFormat;

impl ZtreamApp {
    /// Shown when not connected: a splash while auto-connecting, otherwise the profile manager.
    pub fn start_screen(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            if self.auto_connecting
                && let Some(p) = &self.connecting
            {
                let name = p.name.clone();
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.25).max(24.0));
                    ui.add(crate::logo().max_width(260.0));
                    ui.add_space(20.0);
                    ui.spinner();
                    ui.label(egui::RichText::new(format!("Connecting to {name}…")).weak());
                    ui.add_space(12.0);
                    if ui.button("Cancel").clicked() {
                        self.connecting = None;
                        self.auto_connecting = false;
                    }
                });
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.add(crate::logo().max_width(200.0));
                    ui.label(egui::RichText::new("Xtream Codes IPTV player").weak());
                    ui.add_space(12.0);
                    if self.config.profiles.is_empty() {
                        ui.label(egui::RichText::new("Add your provider to get started.").strong());
                        ui.add_space(8.0);
                    }
                });
                let width = SETTINGS_W.min(ui.available_width());
                ui.vertical_centered(|ui| {
                    egui::Frame::group(ui.style())
                        .inner_margin(12)
                        .corner_radius(10)
                        .show(ui, |ui| {
                            ui.set_width(width - 26.0);
                            ui.set_min_height(420.0);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                self.settings_body(ui)
                            });
                        });
                });
            });
        });
    }

    /// The settings dialog, reachable from the top bar while connected.
    pub fn settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let resp = egui::Modal::new(egui::Id::unique("ztream_settings")).show(ctx, |ui| {
            let screen = ctx.content_rect();
            ui.set_width(SETTINGS_W.min(screen.width() - 48.0));
            ui.set_height(520.0_f32.min(screen.height() - 80.0));
            ui.horizontal(|ui| {
                ui.heading("Settings");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        self.show_settings = false;
                    }
                });
            });
            ui.separator();
            self.settings_body(ui);
        });
        if resp.should_close() && self.connecting.is_none() {
            self.show_settings = false;
        }
    }

    /// Section navigation on the left, the selected section on the right.
    /// New sections only need a `SettingsSection` variant and a match arm here.
    fn settings_body(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(150.0);
                let row_h = 30.0;
                for section in SettingsSection::ALL {
                    let selected = self.settings_section == section;
                    if super::list_row(ui, selected, section.title(), row_h).clicked() {
                        self.settings_section = section;
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("settings_content")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading(self.settings_section.title());
                        ui.add_space(6.0);
                        match self.settings_section {
                            SettingsSection::Profiles => {
                                self.profiles_ui(ui);
                                if let Some(s) = &self.session {
                                    let name = s.profile.name.clone();
                                    ui.add_space(12.0);
                                    ui.separator();
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("Connected to {name}"))
                                                .weak(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.button("Disconnect").clicked() {
                                                    self.actions.push(Action::Logout);
                                                    self.show_settings = false;
                                                }
                                            },
                                        );
                                    });
                                }
                            }
                            SettingsSection::Playback => self.playback_ui(ui),
                            SettingsSection::Downloads => self.downloads_settings_ui(ui),
                            SettingsSection::Updates => self.updates_settings_ui(ui),
                        }
                    });
            });
        });
    }

    fn downloads_settings_ui(&mut self, ui: &mut egui::Ui) {
        let hint = |ui: &mut egui::Ui, text: &str| {
            ui.label(
                egui::RichText::new(text)
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        };
        let default_dir = crate::downloads::default_dir();

        ui.label(egui::RichText::new("Download folder").strong());
        ui.add(
            egui::TextEdit::singleline(&mut self.downloads_draft.dir)
                .hint_text(default_dir.display().to_string())
                .desired_width(f32::INFINITY),
        );
        hint(
            ui,
            "Movies are saved directly in this folder, episodes in a sub-folder per series. \
             Leave empty to use your system's download folder.",
        );
        let target = self.downloads_draft.dir();
        ui.label(
            egui::RichText::new(format!("Saving to: {}", target.display()))
                .small()
                .weak(),
        );
        ui.add_space(16.0);

        let changed = self.downloads_draft != self.config.downloads;
        ui.horizontal(|ui| {
            if ui.add_enabled(changed, egui::Button::new("Save")).clicked() {
                self.actions
                    .push(Action::ApplyDownloadSettings(self.downloads_draft.clone()));
            }
            if ui
                .add_enabled(changed, egui::Button::new("Revert"))
                .clicked()
            {
                self.downloads_draft = self.config.downloads.clone();
            }
            if ui.button("Use default").clicked() {
                self.downloads_draft = DownloadSettings::default();
            }
            if ui.button("Open folder").clicked() {
                let dir = self.config.downloads.dir();
                if let Err(e) =
                    std::fs::create_dir_all(&dir).and_then(|_| crate::downloads::open_folder(&dir))
                {
                    self.set_status(format!("Could not open {}: {e}", dir.display()), true);
                }
            }
        });
        ui.add_space(12.0);
        hint(
            ui,
            "Downloads run one at a time. Each one uses a connection to your provider, so \
             watching while downloading may fail if your account allows only one.",
        );
    }

    fn playback_ui(&mut self, ui: &mut egui::Ui) {
        let hint = |ui: &mut egui::Ui, text: &str| {
            ui.label(
                egui::RichText::new(text)
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        };

        ui.label(egui::RichText::new("Buffer size").strong());
        ui.add(
            egui::Slider::new(&mut self.playback_draft.buffer_mib, 16..=2048)
                .logarithmic(true)
                .suffix(" MiB"),
        );
        hint(
            ui,
            "How much of the stream the player keeps ahead. Bigger buffers ride out network \
             hiccups better but use more memory.",
        );
        ui.add_space(14.0);

        ui.label(egui::RichText::new("User agent").strong());
        let current = USER_AGENT_PRESETS
            .iter()
            .find(|(_, ua)| *ua == self.playback_draft.user_agent.trim())
            .map_or("Custom", |(name, _)| *name);
        egui::ComboBox::from_id_salt("ua_preset")
            .selected_text(current)
            .width(220.0)
            .show_ui(ui, |ui| {
                for (name, ua) in USER_AGENT_PRESETS {
                    if ui.selectable_label(current == name, name).clicked() {
                        self.playback_draft.user_agent = ua.to_string();
                    }
                }
            });
        ui.add(
            egui::TextEdit::singleline(&mut self.playback_draft.user_agent)
                .hint_text(DEFAULT_USER_AGENT)
                .desired_width(f32::INFINITY),
        );
        hint(
            ui,
            "Sent to the server for the channel lists, logos and streams. Some providers only \
             accept known players. Try VLC if streams are refused.",
        );
        ui.add_space(16.0);

        let changed = self.playback_draft != self.config.playback;
        ui.horizontal(|ui| {
            if ui.add_enabled(changed, egui::Button::new("Save")).clicked() {
                self.actions
                    .push(Action::ApplyPlaybackSettings(self.playback_draft.clone()));
            }
            if ui
                .add_enabled(changed, egui::Button::new("Revert"))
                .clicked()
            {
                self.playback_draft = self.config.playback.clone();
            }
            if ui.button("Restore defaults").clicked() {
                self.playback_draft = PlaybackSettings::default();
            }
        });
        if !changed {
            hint(ui, "Changes apply to the next stream you start.");
        }
    }

    /// Saved profiles + add/edit form + connection status.
    fn profiles_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.player_init_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("⚠ Video player unavailable: {err}"),
            );
            ui.add_space(8.0);
        }
        self.saved_profiles_ui(ui);
        ui.add_space(12.0);
        self.profile_form_ui(ui);
        ui.add_space(8.0);
        if let Some(p) = &self.connecting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Connecting to {}…", p.name));
            });
        }
        if let Some(err) = &self.login_error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
    }

    fn saved_profiles_ui(&mut self, ui: &mut egui::Ui) {
        if self.config.profiles.is_empty() {
            return;
        }
        let busy = self.connecting.is_some();
        let mut delete = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Saved profiles").strong());
            ui.add_space(4.0);
            for (i, p) in self.config.profiles.iter().enumerate() {
                ui.horizontal(|ui| {
                    let active = self.session.as_ref().is_some_and(|s| s.profile == *p);
                    ui.label(egui::RichText::new(&p.name).strong());
                    ui.label(egui::RichText::new(&p.server).weak());
                    if active {
                        ui.label(
                            egui::RichText::new("● connected")
                                .small()
                                .color(egui::Color32::from_rgb(90, 200, 120)),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Delete").clicked() {
                            delete = Some(i);
                        }
                        if ui.small_button("Edit").clicked() {
                            self.form = p.clone();
                            self.form_editing = Some(i);
                        }
                        if ui
                            .add_enabled(!busy && !active, egui::Button::new("Connect"))
                            .clicked()
                        {
                            self.actions.push(Action::Connect(p.clone()));
                        }
                    });
                });
            }
        });
        if let Some(i) = delete {
            self.config.profiles.remove(i);
            if self.form_editing == Some(i) {
                self.form_editing = None;
            }
            self.save_config();
        }
    }

    fn profile_form_ui(&mut self, ui: &mut egui::Ui) {
        let busy = self.connecting.is_some();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = if self.form_editing.is_some() {
                "Edit profile"
            } else {
                "Add profile"
            };
            ui.label(egui::RichText::new(title).strong());
            ui.add_space(4.0);
            egui::Grid::new("profile_form")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    let w = ui.available_width().max(260.0);
                    ui.label("Name");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.name)
                            .hint_text("My provider")
                            .desired_width(w),
                    );
                    ui.end_row();
                    ui.label("Server URL");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.server)
                            .hint_text("http://example.com:8080")
                            .desired_width(w),
                    );
                    ui.end_row();
                    ui.label("Username");
                    ui.add(egui::TextEdit::singleline(&mut self.form.username).desired_width(w));
                    ui.end_row();
                    ui.label("Password");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form.password)
                            .password(true)
                            .desired_width(w),
                    );
                    ui.end_row();
                    ui.label("Live format");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.form.live_format, LiveFormat::Ts, "MPEG-TS (.ts)");
                        ui.radio_value(&mut self.form.live_format, LiveFormat::M3u8, "HLS (.m3u8)");
                    });
                    ui.end_row();
                });
            ui.add_space(8.0);

            let valid = !self.form.server.trim().is_empty()
                && !self.form.username.trim().is_empty()
                && !self.form.password.is_empty();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(valid && !busy, egui::Button::new("Save & Connect"))
                    .clicked()
                {
                    let p = self.store_form();
                    self.actions.push(Action::Connect(p));
                }
                if ui.add_enabled(valid, egui::Button::new("Save")).clicked() {
                    self.store_form();
                }
                if ui.button("Clear").clicked() {
                    self.form = Profile::default();
                    self.form_editing = None;
                }
            });
        });
    }

    /// Insert or update the form's profile in the config and persist it.
    fn store_form(&mut self) -> Profile {
        let mut p = self.form.clone();
        p.server = p.server.trim().to_string();
        p.username = p.username.trim().to_string();
        if p.name.trim().is_empty() {
            p.name = format!(
                "{}@{}",
                p.username,
                crate::xtream::client::normalize_server(&p.server)
            );
        }
        match self.form_editing {
            Some(i) if i < self.config.profiles.len() => self.config.profiles[i] = p.clone(),
            _ => {
                // Same name → overwrite rather than duplicate.
                if let Some(existing) = self.config.profiles.iter_mut().find(|x| x.name == p.name) {
                    *existing = p.clone();
                } else {
                    self.config.profiles.push(p.clone());
                }
            }
        }
        self.form_editing = self.config.profiles.iter().position(|x| x.name == p.name);
        self.save_config();
        p
    }
}
