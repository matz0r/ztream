//! Settings → Install & updates, the "Update to x.y.z" button in the top bar and
//! the restart dialog, as in xpaint. The work is done by `crate::install` and
//! `crate::update`.

use std::sync::mpsc::Receiver;

use eframe::egui;

use crate::app::ZtreamApp;
use crate::{install, update};

#[cfg(windows)]
const APP_MENU: &str = "Start menu";
#[cfg(not(windows))]
const APP_MENU: &str = "application menu";

/// After an install or update: what the restart dialog says.
pub enum Restart {
    /// The Update button installed this version.
    Updated(semver::Version),
    /// A downloaded copy was installed for this user.
    Installed,
}

#[derive(Default)]
pub struct Updates {
    /// Running from the installed copy: the only one that offers updates.
    eligible: bool,
    settings: update::Settings,
    /// An update is being downloaded and installed.
    updating: bool,
    rx: Option<Receiver<update::Msg>>,
    restart: Option<Restart>,
    /// Result of the last install/uninstall/update, shown in the settings
    /// (the top bar's status line is hidden on the start screen).
    message: Option<(String, bool)>,
}

impl Updates {
    pub fn new(ctx: &egui::Context) -> Self {
        // A downloaded copy neither reads nor changes the update settings.
        let mut updates = Self {
            eligible: update::eligible(),
            ..Self::default()
        };
        if updates.eligible {
            updates.settings = update::Settings::load();
            // Checked at start, at most once per day.
            if updates.settings.check && update::due(updates.settings.last_check, update::now()) {
                updates.rx = Some(update::check(ctx));
            }
        }
        updates
    }

    fn start_update(&mut self, ctx: &egui::Context, version: semver::Version) {
        self.updating = true;
        self.message = None;
        self.rx = Some(update::install(ctx, version));
    }

    /// "Update to x.y.z" when the daily check found a newer release. For the
    /// top bar's right-to-left layout.
    pub fn top_bar_button(&mut self, ui: &mut egui::Ui) {
        if self.updating {
            ui.label(egui::RichText::new("Updating…").weak());
            ui.spinner();
        } else if let Some(version) = self.settings.offered().cloned()
            && crate::ui::manage::pill_button(ui, &format!("Update to {version}"), true)
                .on_hover_text("Download it from GitHub and install it")
                .clicked()
        {
            self.start_update(ui.ctx(), version);
        }
    }
}

impl ZtreamApp {
    pub(super) fn updates_settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(format!("ztream {}", env!("CARGO_PKG_VERSION")));
        ui.add_space(6.0);

        ui.label(egui::RichText::new("Updates").strong());
        if self.updates.eligible {
            self.update_check_ui(ui);
        } else {
            ui.label(
                egui::RichText::new(
                    "Only the installed copy checks for updates. Install ztream below to get them.",
                )
                .weak(),
            );
        }

        ui.add_space(16.0);
        ui.label(egui::RichText::new("Install").strong());
        ui.add_space(6.0);
        let location = match install::Location::user() {
            Ok(location) => location,
            Err(e) => {
                ui.label(egui::RichText::new(e).weak());
                return;
            }
        };
        let tip = format!(
            "Copies ztream to {} and adds it to the {APP_MENU}. \
             Only for your user, no admin rights needed.",
            location.binary.display()
        );
        ui.horizontal(|ui| {
            if location.is_installed() {
                // Running another build, e.g. a newly downloaded one: offer to
                // replace the installed copy with it.
                if !location.is_running_installed()
                    && crate::ui::manage::pill_button(ui, "Update installation", true)
                        .on_hover_text(&tip)
                        .clicked()
                {
                    self.install_running();
                }
                if crate::ui::manage::pill_button(ui, "Uninstall", false)
                    .on_hover_text(format!(
                        "Removes ztream from the {APP_MENU} and from your user. \
                         Profiles and favorites are kept."
                    ))
                    .clicked()
                {
                    let result = location
                        .uninstall()
                        .map(|()| "Uninstalled ztream".to_owned());
                    self.update_message(result);
                }
            } else if crate::ui::manage::pill_button(ui, "Install for this user", true)
                .on_hover_text(&tip)
                .clicked()
            {
                self.install_running();
            }
        });
        if location.is_installed() && location.is_running_installed() {
            ui.label(
                egui::RichText::new(format!("Installed in {}", location.binary.display())).weak(),
            );
        }

        if let Some((msg, error)) = &self.updates.message {
            ui.add_space(8.0);
            let color = if *error {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(egui::RichText::new(msg).color(color));
        }
    }

    /// "Check for updates" switch, its status and the Update button
    /// (installed copy only).
    fn update_check_ui(&mut self, ui: &mut egui::Ui) {
        let u = &mut self.updates;
        let changed = crate::ui::manage::toggle_switch(
            ui,
            &mut u.settings.check,
            "Check for updates once a day",
        )
        .on_hover_text(
            "Looks for a new version on GitHub when ztream starts. \
                 Nothing is installed without your click.",
        )
        .changed();
        if changed {
            u.settings.save();
            // Turning it on checks right away; off cancels a running check.
            u.rx = (u.settings.check && !u.updating).then(|| update::check(ui.ctx()));
        }
        if u.updating {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new("Downloading and installing…").weak());
            });
        } else if !u.settings.check {
        } else if u.rx.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new("Checking…").weak());
            });
        } else if let Some(version) = u.settings.offered().cloned() {
            ui.horizontal(|ui| {
                ui.label(format!("Version {version} is available."));
                if crate::ui::manage::pill_button(ui, &format!("Update to {version}"), true)
                    .clicked()
                {
                    u.start_update(ui.ctx(), version);
                }
            });
        } else if u.settings.last_check > 0 {
            ui.label(egui::RichText::new("ztream is up to date.").weak());
        }
    }

    fn install_running(&mut self) {
        let result = install::install_running().map(|location| {
            self.updates.restart = Some(super::updates::Restart::Installed);
            format!("Installed ztream to {}", location.binary.display())
        });
        self.update_message(result);
    }

    fn update_message(&mut self, result: Result<String, String>) {
        let (msg, error) = match result {
            Ok(msg) => (msg, false),
            Err(e) => (e, true),
        };
        self.set_status(msg.clone(), error);
        self.updates.message = Some((msg, error));
    }

    /// Handles the result of an update check or installation.
    pub fn poll_update(&mut self) {
        let u = &mut self.updates;
        let Some(msg) = u.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        u.rx = None;
        match msg {
            update::Msg::Checked(latest) => {
                u.settings.last_check = update::now();
                u.settings.latest = latest;
                u.settings.save();
            }
            update::Msg::Installed(version) => {
                u.updating = false;
                u.restart = Some(Restart::Updated(version.clone()));
                self.update_message(Ok(format!("Installed ztream {version}")));
            }
            update::Msg::Failed(e) => {
                u.updating = false;
                self.update_message(Err(format!("Update failed: {e}")));
            }
        }
    }

    /// After an install or update: start the installed version now, or keep
    /// watching.
    pub fn restart_modal(&mut self, ctx: &egui::Context) {
        let Some(restart) = &self.updates.restart else {
            return;
        };
        let (heading, body) = match restart {
            Restart::Updated(version) => (
                format!("ztream {version} is installed"),
                "It is used from the next start of ztream.".to_owned(),
            ),
            Restart::Installed => (
                "ztream is installed".to_owned(),
                format!("Start it from the {APP_MENU} from now on."),
            ),
        };
        let playing = self.now_playing.is_some();
        let modal = egui::Modal::new(egui::Id::unique("update_restart")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.heading(heading);
            ui.label(body);
            if playing {
                ui.label("Restarting now stops playback.");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let restart = crate::ui::manage::pill_button(ui, "Restart now", true).clicked();
                let later = crate::ui::manage::pill_button(ui, "Later", false).clicked();
                (restart, later)
            })
            .inner
        });
        let (restart, later) = modal.inner;
        if restart {
            // The new process reads the config at start.
            self.save_config();
            match update::restart() {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.update_message(Err(e)),
            }
            self.updates.restart = None;
        } else if later || modal.should_close() {
            self.updates.restart = None;
        }
    }
}
