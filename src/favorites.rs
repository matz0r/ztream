//! Favorites, stored per provider account in `~/.config/ztream/favorites.json`.
//!
//! Whole items are stored (not just ids) so the favorites list can be shown
//! without loading every category from the server first.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::xtream::{LiveStream, Series, VodStream};

pub trait FavItem: Clone {
    fn fav_id(&self) -> i64;
}

impl FavItem for LiveStream {
    fn fav_id(&self) -> i64 {
        self.stream_id
    }
}

impl FavItem for VodStream {
    fn fav_id(&self) -> i64 {
        self.stream_id
    }
}

impl FavItem for Series {
    fn fav_id(&self) -> i64 {
        self.series_id
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Favorites {
    #[serde(default)]
    pub live: Vec<LiveStream>,
    #[serde(default)]
    pub movies: Vec<VodStream>,
    #[serde(default)]
    pub series: Vec<Series>,
}

pub fn contains<T: FavItem>(list: &[T], id: i64) -> bool {
    list.iter().any(|x| x.fav_id() == id)
}

/// Add or remove `item`; returns `true` if it is a favorite afterwards.
pub fn toggle<T: FavItem>(list: &mut Vec<T>, item: &T) -> bool {
    if let Some(pos) = list.iter().position(|x| x.fav_id() == item.fav_id()) {
        list.remove(pos);
        false
    } else {
        list.push(item.clone());
        true
    }
}

/// Update stored favorites with fresh copies from a server list (new names, logos, …).
/// Returns `true` if anything changed.
pub fn refresh<T: FavItem + PartialEq>(favs: &mut [T], fresh: &[T]) -> bool {
    let mut changed = false;
    for fav in favs.iter_mut() {
        if let Some(new) = fresh.iter().find(|x| x.fav_id() == fav.fav_id())
            && new != fav
        {
            *fav = new.clone();
            changed = true;
        }
    }
    changed
}

/// Move the item at `from` so it ends up before the item that was at `to`
/// (`to == len` moves it to the end). Returns `true` if the order changed.
pub fn move_item<T>(list: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= list.len() || to > list.len() || to == from || to == from + 1 {
        return false;
    }
    let item = list.remove(from);
    let to = if to > from { to - 1 } else { to };
    list.insert(to, item);
    true
}

/// All accounts' favorites, keyed by `username@server`.
#[derive(Default, Serialize, Deserialize)]
pub struct FavoritesStore {
    #[serde(default)]
    accounts: BTreeMap<String, Favorites>,
}

fn store_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ztream").map(|d| d.config_dir().join("favorites.json"))
}

impl FavoritesStore {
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

    pub fn get(&self, account: &str) -> Favorites {
        self.accounts.get(account).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, account: &str, favs: &Favorites) -> Result<()> {
        self.accounts.insert(account.to_string(), favs.clone());
        let path = store_path().context("no config directory")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write atomically so a crash never leaves a truncated file.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: i64, name: &str) -> LiveStream {
        serde_json::from_value(serde_json::json!({"stream_id": id, "name": name})).unwrap()
    }

    #[test]
    fn toggle_adds_and_removes() {
        let mut list = Vec::new();
        assert!(toggle(&mut list, &ch(1, "a")));
        assert!(toggle(&mut list, &ch(2, "b")));
        assert!(contains(&list, 1));
        assert!(!toggle(&mut list, &ch(1, "a")));
        assert!(!contains(&list, 1));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn refresh_updates_changed_entries_only() {
        let mut favs = vec![ch(1, "Old name"), ch(2, "Same")];
        let fresh = vec![ch(2, "Same"), ch(1, "New name"), ch(3, "Other")];
        assert!(refresh(&mut favs, &fresh));
        assert_eq!(favs[0].name, "New name");
        assert_eq!(favs.len(), 2, "refresh never adds favorites");
        assert!(!refresh(&mut favs, &fresh), "no change the second time");
    }

    #[test]
    fn move_item_reorders() {
        let mut v = vec!['a', 'b', 'c', 'd'];
        assert!(move_item(&mut v, 0, 3)); // a before d
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        assert!(move_item(&mut v, 3, 0)); // d to the front
        assert_eq!(v, ['d', 'b', 'c', 'a']);
        assert!(move_item(&mut v, 1, 4)); // b to the end
        assert_eq!(v, ['d', 'c', 'a', 'b']);
        assert!(!move_item(&mut v, 2, 2), "dropping onto itself");
        assert!(!move_item(&mut v, 2, 3), "dropping right after itself");
        assert!(!move_item(&mut v, 9, 0), "out of range");
    }

    #[test]
    fn favorites_roundtrip_through_json() {
        let favs = Favorites {
            live: vec![ch(7, "News")],
            ..Default::default()
        };
        let json = serde_json::to_string(&favs).unwrap();
        let back: Favorites = serde_json::from_str(&json).unwrap();
        assert_eq!(back.live[0].stream_id, 7);
        assert_eq!(back.live[0].name, "News");
        assert_eq!(back.live[0].stream_icon, None);
    }
}
