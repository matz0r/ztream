use eframe::egui;

use crate::app::{Action, SettingsSection, ZtreamApp};
use crate::config::{DEFAULT_USER_AGENT, DownloadSettings, PlaybackSettings, Profile};
use crate::ui::manage::{card_frame, pill_btn, pill_button, pill_text_edit};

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
                    if pill_button(ui, "Cancel", false).clicked() {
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
                    card_frame().inner_margin(18).show(ui, |ui| {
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
                ui.label(egui::RichText::new("Settings").size(22.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill_button(ui, "Close", false).clicked() {
                        self.show_settings = false;
                    }
                });
            });
            ui.add_space(12.0);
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
                ui.set_width(170.0);
                let row_h = 38.0;
                for section in SettingsSection::ALL {
                    let selected = self.settings_section == section;
                    if super::list_row(ui, selected, section.title(), row_h).clicked() {
                        self.settings_section = section;
                    }
                }
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("settings_content")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(self.settings_section.title())
                                .size(20.0)
                                .strong(),
                        );
                        ui.add_space(10.0);
                        match self.settings_section {
                            SettingsSection::Profiles => {
                                self.profiles_ui(ui);
                                if let Some(s) = &self.session {
                                    let name = s.profile.name.clone();
                                    ui.add_space(12.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("Connected to {name}"))
                                                .weak(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if pill_button(ui, "Disconnect", false).clicked() {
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
        ui.add_space(4.0);
        pill_text_edit(
            ui,
            "dl_dir",
            &mut self.downloads_draft.dir,
            &default_dir.display().to_string(),
            ui.available_width(),
            false,
        );
        ui.add_space(4.0);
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
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            if pill_btn(ui, "Save", true, changed).clicked() {
                self.actions
                    .push(Action::ApplyDownloadSettings(self.downloads_draft.clone()));
            }
            if pill_btn(ui, "Revert", false, changed).clicked() {
                self.downloads_draft = self.config.downloads.clone();
            }
            if pill_button(ui, "Use default", false).clicked() {
                self.downloads_draft = DownloadSettings::default();
            }
            if pill_button(ui, "Open folder", false).clicked() {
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
        ui.add_space(4.0);
        ui.scope(|ui| {
            let width = (ui.available_width() - 120.0).clamp(200.0, 420.0);
            let s = ui.spacing_mut();
            s.slider_width = width;
            s.slider_rail_height = 6.0;
            s.interact_size.y = 30.0;
            ui.add(
                egui::Slider::new(&mut self.playback_draft.buffer_mib, 16..=2048)
                    .logarithmic(true)
                    .suffix(" MiB"),
            );
        });
        hint(
            ui,
            "How much of the stream the player keeps ahead. Bigger buffers ride out network \
             hiccups better but use more memory.",
        );
        ui.add_space(14.0);

        ui.label(egui::RichText::new("User agent").strong());
        ui.add_space(4.0);
        // Presets by index; `usize::MAX` = a custom value.
        let current = USER_AGENT_PRESETS
            .iter()
            .position(|(_, ua)| *ua == self.playback_draft.user_agent.trim())
            .unwrap_or(usize::MAX);
        let mut options: Vec<(usize, String)> = USER_AGENT_PRESETS
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (i, name.to_string()))
            .collect();
        if current == usize::MAX {
            options.push((usize::MAX, "Custom".to_string()));
        }
        let mut picked = current;
        if super::catalog::pill_select(ui, "ua_preset", "Preset", 300.0, &options, &mut picked)
            && let Some((_, ua)) = USER_AGENT_PRESETS.get(picked)
        {
            self.playback_draft.user_agent = ua.to_string();
        }
        ui.add_space(8.0);
        pill_text_edit(
            ui,
            "user_agent",
            &mut self.playback_draft.user_agent,
            DEFAULT_USER_AGENT,
            ui.available_width(),
            false,
        );
        ui.add_space(4.0);
        hint(
            ui,
            "Sent to the server for the channel lists, logos and streams. Some providers only \
             accept known players. Try VLC if streams are refused.",
        );
        ui.add_space(16.0);

        let changed = self.playback_draft != self.config.playback;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            if pill_btn(ui, "Save", true, changed).clicked() {
                self.actions
                    .push(Action::ApplyPlaybackSettings(self.playback_draft.clone()));
            }
            if pill_btn(ui, "Revert", false, changed).clicked() {
                self.playback_draft = self.config.playback.clone();
            }
            if pill_button(ui, "Restore defaults", false).clicked() {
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
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Saved profiles").size(15.0).strong());
            ui.add_space(8.0);
            for (i, p) in self.config.profiles.iter().enumerate() {
                if i > 0 {
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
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
                        if pill_button(ui, "Delete", false).clicked() {
                            delete = Some(i);
                        }
                        if pill_button(ui, "Edit", false).clicked() {
                            self.form = p.clone();
                            self.form_editing = Some(i);
                        }
                        if pill_btn(ui, "Connect", true, !busy && !active).clicked() {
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
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = if self.form_editing.is_some() {
                "Edit profile"
            } else {
                "Add profile"
            };
            ui.label(egui::RichText::new(title).size(15.0).strong());
            ui.add_space(8.0);
            egui::Grid::new("profile_form")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    let w = ui.available_width().max(260.0);
                    let label = |ui: &mut egui::Ui, text: &str| {
                        ui.label(egui::RichText::new(text).size(14.0));
                    };
                    label(ui, "Name");
                    pill_text_edit(ui, "pf_name", &mut self.form.name, "My provider", w, false);
                    ui.end_row();
                    label(ui, "Server URL");
                    pill_text_edit(
                        ui,
                        "pf_server",
                        &mut self.form.server,
                        "http://example.com:8080",
                        w,
                        false,
                    );
                    ui.end_row();
                    label(ui, "Username");
                    pill_text_edit(ui, "pf_user", &mut self.form.username, "", w, false);
                    ui.end_row();
                    label(ui, "Password");
                    pill_text_edit(ui, "pf_pass", &mut self.form.password, "", w, true);
                    ui.end_row();
                    label(ui, "Live format");
                    let options = [
                        (LiveFormat::Ts, "MPEG-TS (.ts)".to_string()),
                        (LiveFormat::M3u8, "HLS (.m3u8)".to_string()),
                    ];
                    super::catalog::pill_select(
                        ui,
                        "pf_format",
                        "Format",
                        w.min(320.0),
                        &options,
                        &mut self.form.live_format,
                    );
                    ui.end_row();
                });
            ui.add_space(12.0);

            let valid = !self.form.server.trim().is_empty()
                && !self.form.username.trim().is_empty()
                && !self.form.password.is_empty();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                if pill_btn(ui, "Save & Connect", true, valid && !busy).clicked() {
                    let p = self.store_form();
                    self.actions.push(Action::Connect(p));
                }
                if pill_btn(ui, "Save", false, valid).clicked() {
                    self.store_form();
                }
                if pill_button(ui, "Clear", false).clicked() {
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
