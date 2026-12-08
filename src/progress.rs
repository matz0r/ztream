//! Playback positions of movies and episodes ("continue watching"), stored per
//! provider account in `~/.config/ztream/progress.json`.
//!
//! Entries of protected items (see `curation.rs`) are never stored: the app skips
//! them while playing, and [`AccountProgress::forget_protected`] drops any that
//! become protected later.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

/// Positions before this are not worth resuming from (seconds).
const MIN_RESUME: f64 = 30.0;
/// Watched this share of the runtime: counts as finished.
const FINISHED_SHARE: f64 = 0.95;
/// Or less than this left (seconds): counts as finished.
const FINISHED_LEFT: f64 = 60.0;

/// Where playback of one movie or episode stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Position in seconds.
    pub pos: f64,
    /// Runtime in seconds.
    pub duration: f64,
    /// Unix time of the last update.
    pub updated: i64,
    /// Category of the movie (or of the episode's series), to drop the entry
    /// if that category becomes protected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Episodes only: the series and a short label like `S01E04`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Entry {
    /// Share watched, 0.0–1.0.
    pub fn fraction(&self) -> f32 {
        if self.duration > 0.0 {
            (self.pos / self.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    pub fn finished(&self) -> bool {
        self.duration > 0.0
            && (self.pos >= self.duration * FINISHED_SHARE
                || self.duration - self.pos <= FINISHED_LEFT)
    }

    /// The position to continue from, if any (not for finished or barely started ones).
    pub fn resume_at(&self) -> Option<f64> {
        (self.pos >= MIN_RESUME && !self.finished()).then_some(self.pos)
    }

    /// Worth showing in the lists: started for a while, or finished.
    pub fn visible(&self) -> bool {
        self.finished() || self.pos >= MIN_RESUME
    }
}

/// Which movie or episode an entry belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressKey {
    Movie(i64),
    Episode(String),
}

/// One account's positions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountProgress {
    /// By movie `stream_id`.
    pub movies: BTreeMap<i64, Entry>,
    /// By episode id.
    pub episodes: BTreeMap<String, Entry>,
}

impl AccountProgress {
    pub fn movie(&self, id: i64) -> Option<&Entry> {
        self.movies.get(&id).filter(|e| e.visible())
    }

    pub fn episode(&self, id: &str) -> Option<&Entry> {
        self.episodes.get(id).filter(|e| e.visible())
    }

    pub fn get(&self, key: &ProgressKey) -> Option<&Entry> {
        match key {
            ProgressKey::Movie(id) => self.movies.get(id),
            ProgressKey::Episode(id) => self.episodes.get(id),
        }
    }

    pub fn insert(&mut self, key: &ProgressKey, entry: Entry) {
        match key {
            ProgressKey::Movie(id) => drop(self.movies.insert(*id, entry)),
            ProgressKey::Episode(id) => drop(self.episodes.insert(id.clone(), entry)),
        }
    }

    /// Forget an entry. Returns `true` if there was one.
    pub fn remove(&mut self, key: &ProgressKey) -> bool {
        match key {
            ProgressKey::Movie(id) => self.movies.remove(id).is_some(),
            ProgressKey::Episode(id) => self.episodes.remove(id).is_some(),
        }
    }

    /// The episode of a series that was watched last.
    pub fn latest_episode(&self, series_id: i64) -> Option<&Entry> {
        self.episodes
            .values()
            .filter(|e| e.series_id == Some(series_id) && e.visible())
            .max_by_key(|e| e.updated)
    }

    /// Drop the entries `protected` says yes to. Returns `true` if any were dropped.
    pub fn forget_protected(&mut self, protected: impl Fn(Option<i64>, &Entry) -> bool) -> bool {
        let before = self.movies.len() + self.episodes.len();
        self.movies.retain(|&id, e| !protected(Some(id), e));
        self.episodes.retain(|_, e| !protected(None, e));
        before != self.movies.len() + self.episodes.len()
    }
}

/// All accounts' positions, keyed by `username@server`.
#[derive(Default, Serialize, Deserialize)]
pub struct ProgressStore {
    #[serde(default)]
    accounts: BTreeMap<String, AccountProgress>,
}

fn store_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ztream").map(|d| d.config_dir().join("progress.json"))
}

impl ProgressStore {
    pub fn load() -> Self {
        let Some(path) = store_path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                eprintln!("ztream: ignoring invalid {}: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn get(&self, account: &str) -> AccountProgress {
        self.accounts.get(account).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, account: &str, progress: &AccountProgress) -> Result<()> {
        self.accounts.insert(account.to_string(), progress.clone());
        let path = store_path().context("no config directory")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write atomically so a crash never leaves a truncated file.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(pos: f64, duration: f64) -> Entry {
        Entry {
            pos,
            duration,
            updated: 0,
            category: None,
            series_id: None,
            label: None,
        }
    }

    #[test]
    fn resume_only_in_the_middle() {
        assert_eq!(entry(10.0, 3600.0).resume_at(), None, "barely started");
        assert_eq!(entry(600.0, 3600.0).resume_at(), Some(600.0));
        assert_eq!(entry(3500.0, 3600.0).resume_at(), None, "credits");
        assert!(entry(3500.0, 3600.0).finished());
        assert!(!entry(10.0, 3600.0).visible());
        assert!(entry(3600.0, 3600.0).visible());
    }

    #[test]
    fn latest_episode_of_a_series() {
        let mut p = AccountProgress::default();
        for (id, series, updated) in [("a", 1, 5), ("b", 1, 9), ("c", 2, 20)] {
            let mut e = entry(100.0, 1000.0);
            e.series_id = Some(series);
            e.updated = updated;
            e.label = Some(id.into());
            p.episodes.insert(id.into(), e);
        }
        assert_eq!(p.latest_episode(1).unwrap().label.as_deref(), Some("b"));
        assert!(p.latest_episode(3).is_none());
    }

    #[test]
    fn forget_protected_drops_entries() {
        let mut p = AccountProgress::default();
        p.movies.insert(1, entry(100.0, 1000.0));
        p.movies.insert(2, entry(100.0, 1000.0));
        assert!(p.forget_protected(|id, _| id == Some(2)));
        assert!(p.movies.contains_key(&1) && !p.movies.contains_key(&2));
        assert!(!p.forget_protected(|id, _| id == Some(2)));
    }
}
