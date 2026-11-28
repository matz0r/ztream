use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::xtream::LiveFormat;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub name: String,
    pub server: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub live_format: LiveFormat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub last_profile: Option<String>,
    #[serde(default = "default_volume")]
    pub volume: f64,
    /// The bar below the video shows details / full EPG instead of one line.
    #[serde(default)]
    pub info_expanded: bool,
    #[serde(default)]
    pub playback: PlaybackSettings,
    #[serde(default)]
    pub downloads: DownloadSettings,
}

/// Settings → Downloads.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DownloadSettings {
    /// Target folder; empty = the OS download folder.
    pub dir: String,
}

impl DownloadSettings {
    /// The folder to download into (`~` is expanded).
    pub fn dir(&self) -> PathBuf {
        let dir = self.dir.trim();
        if dir.is_empty() {
            return crate::downloads::default_dir();
        }
        if let Some(rest) = dir.strip_prefix("~")
            && (rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\'))
            && let Some(home) = directories::UserDirs::new().map(|d| d.home_dir().to_path_buf())
        {
            return home.join(rest.trim_start_matches(['/', '\\']));
        }
        PathBuf::from(dir)
    }
}

pub const DEFAULT_USER_AGENT: &str = "ztream/0.1";

/// Network/playback settings (Settings → Playback).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PlaybackSettings {
    /// Forward cache size of the player in MiB.
    pub buffer_mib: u32,
    /// HTTP User-Agent for the API, logos and streams. Some providers only accept known players.
    pub user_agent: String,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            buffer_mib: 150,
            user_agent: DEFAULT_USER_AGENT.to_string(),
        }
    }
}

impl PlaybackSettings {
    /// The user agent to send; falls back to the default when left empty.
    pub fn user_agent(&self) -> &str {
        let ua = self.user_agent.trim();
        if ua.is_empty() {
            DEFAULT_USER_AGENT
        } else {
            ua
        }
    }
}

fn default_volume() -> f64 {
    80.0
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            last_profile: None,
            volume: default_volume(),
            info_expanded: false,
            playback: PlaybackSettings::default(),
            downloads: DownloadSettings::default(),
        }
    }
}

fn config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ztream").map(|d| d.config_dir().join("config.toml"))
}

impl Config {
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                eprintln!("ztream: ignoring invalid config {}: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path().context("no config directory")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = toml::to_string_pretty(self)?;
        std::fs::write(&path, data)?;
        // Contains passwords: keep it private.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}
