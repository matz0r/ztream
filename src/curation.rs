//! The user's own order and filters for categories and entries (channels, movies,
//! series), stored per provider account in `~/.config/ztream/curation.json`.
//!
//! - **Order**: categories and the entries of a category can be dragged into a custom
//!   order. Entries the user never moved keep the provider's order, after the moved ones.
//! - **Hidden**: never shown in the browse window, the favorites or when zapping.
//! - **Protected**: like hidden until unlocked with the PIN (once per session).
//!
//! The PIN is only a lock against casual use: it is stored hashed, but anyone with
//! access to the config folder can remove it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::xtream::ContentKind;

/// Which of the three filter lists an entry is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    Normal,
    Protected,
    Hidden,
}

impl Bucket {
    pub const ALL: [Bucket; 3] = [Bucket::Normal, Bucket::Protected, Bucket::Hidden];

    pub fn label(self) -> &'static str {
        match self {
            Bucket::Normal => "Normal",
            Bucket::Protected => "Protected",
            Bucket::Hidden => "Hidden",
        }
    }

    /// Shown in the browse window (protected ones only while unlocked).
    pub fn visible(self, unlocked: bool) -> bool {
        match self {
            Bucket::Normal => true,
            Bucket::Protected => unlocked,
            Bucket::Hidden => false,
        }
    }
}

/// Order and filters of one content kind.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KindRules {
    /// Category ids in the user's order.
    pub cat_order: Vec<String>,
    pub cat_hidden: BTreeSet<String>,
    pub cat_protected: BTreeSet<String>,
    /// Per category id: entry ids in the user's order.
    pub item_order: BTreeMap<String, Vec<i64>>,
    pub item_hidden: BTreeSet<i64>,
    pub item_protected: BTreeSet<i64>,
}

impl KindRules {
    pub fn cat_bucket(&self, id: &str) -> Bucket {
        bucket_of(&self.cat_hidden, &self.cat_protected, &id.to_string())
    }

    pub fn item_bucket(&self, id: i64) -> Bucket {
        bucket_of(&self.item_hidden, &self.item_protected, &id)
    }

    pub fn set_cat_bucket(&mut self, id: &str, b: Bucket) {
        set_bucket(
            &mut self.cat_hidden,
            &mut self.cat_protected,
            id.to_string(),
            b,
        );
    }

    pub fn set_item_bucket(&mut self, id: i64, b: Bucket) {
        set_bucket(&mut self.item_hidden, &mut self.item_protected, id, b);
    }

    pub fn has_protected(&self) -> bool {
        !self.cat_protected.is_empty() || !self.item_protected.is_empty()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.cat_order.is_empty()
            && self.cat_hidden.is_empty()
            && self.cat_protected.is_empty()
            && self.item_order.is_empty()
            && self.item_hidden.is_empty()
            && self.item_protected.is_empty()
    }
}

fn bucket_of<K: Ord>(hidden: &BTreeSet<K>, protected: &BTreeSet<K>, id: &K) -> Bucket {
    if hidden.contains(id) {
        Bucket::Hidden
    } else if protected.contains(id) {
        Bucket::Protected
    } else {
        Bucket::Normal
    }
}

fn set_bucket<K: Ord>(hidden: &mut BTreeSet<K>, protected: &mut BTreeSet<K>, id: K, b: Bucket) {
    hidden.remove(&id);
    protected.remove(&id);
    match b {
        Bucket::Normal => {}
        Bucket::Protected => drop(protected.insert(id)),
        Bucket::Hidden => drop(hidden.insert(id)),
    }
}

/// Sort `indices` so the keys listed in `order` come first, in that order; the rest
/// keep their relative (provider) order after them.
pub fn apply_order<K: Eq + Hash>(order: &[K], indices: &mut [usize], key: impl Fn(usize) -> K) {
    if order.is_empty() {
        return;
    }
    let rank: HashMap<&K, usize> = order.iter().enumerate().map(|(i, k)| (k, i)).collect();
    indices.sort_by_key(|&i| rank.get(&key(i)).copied().unwrap_or(usize::MAX));
}

/// One account's order, filters and PIN.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountCuration {
    pub live: KindRules,
    pub movies: KindRules,
    pub series: KindRules,
    /// Hash of the PIN that unlocks protected entries; `None` = no PIN.
    pub pin_hash: Option<String>,
}

impl AccountCuration {
    pub fn kind(&self, kind: ContentKind) -> &KindRules {
        match kind {
            ContentKind::Live => &self.live,
            ContentKind::Movies => &self.movies,
            ContentKind::Series => &self.series,
        }
    }

    /// Whether an entry is protected, by itself or through its category.
    pub fn is_protected(&self, kind: ContentKind, id: i64, category: Option<&str>) -> bool {
        let rules = self.kind(kind);
        rules.item_bucket(id) == Bucket::Protected
            || category.is_some_and(|c| rules.cat_bucket(c) == Bucket::Protected)
    }

    pub fn kind_mut(&mut self, kind: ContentKind) -> &mut KindRules {
        match kind {
            ContentKind::Live => &mut self.live,
            ContentKind::Movies => &mut self.movies,
            ContentKind::Series => &mut self.series,
        }
    }

    pub fn has_protected(&self) -> bool {
        self.live.has_protected() || self.movies.has_protected() || self.series.has_protected()
    }

    pub fn set_pin(&mut self, account: &str, pin: Option<&str>) {
        self.pin_hash = pin.map(|p| pin_hash(account, p));
    }

    /// Whether `pin` is right (any input unlocks while no PIN is set).
    pub fn check_pin(&self, account: &str, pin: &str) -> bool {
        self.pin_hash
            .as_ref()
            .is_none_or(|h| *h == pin_hash(account, pin))
    }
}

/// FNV-1a over the account and PIN, iterated: enough to not store the PIN in clear text.
fn pin_hash(account: &str, pin: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for _ in 0..10_000 {
        for b in "ztream-pin\0"
            .bytes()
            .chain(account.bytes())
            .chain([0])
            .chain(pin.trim().bytes())
            .chain(h.to_le_bytes())
        {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

/// All accounts' curation, keyed by `username@server` (like the favorites).
#[derive(Default, Serialize, Deserialize)]
pub struct CurationStore {
    #[serde(default)]
    accounts: BTreeMap<String, AccountCuration>,
}

fn store_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ztream").map(|d| d.config_dir().join("curation.json"))
}

impl CurationStore {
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

    pub fn get(&self, account: &str) -> AccountCuration {
        self.accounts.get(account).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, account: &str, c: &AccountCuration) -> Result<()> {
        self.accounts.insert(account.to_string(), c.clone());
        let path = store_path().context("no config directory")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_puts_listed_first_and_keeps_the_rest() {
        let ids = [10, 20, 30, 40, 50];
        let mut idx: Vec<usize> = (0..ids.len()).collect();
        apply_order(&[40, 10], &mut idx, |i| ids[i]);
        let out: Vec<i64> = idx.iter().map(|&i| ids[i]).collect();
        assert_eq!(out, [40, 10, 20, 30, 50]);
    }

    #[test]
    fn buckets_are_exclusive() {
        let mut r = KindRules::default();
        r.set_item_bucket(1, Bucket::Hidden);
        assert_eq!(r.item_bucket(1), Bucket::Hidden);
        r.set_item_bucket(1, Bucket::Protected);
        assert_eq!(r.item_bucket(1), Bucket::Protected);
        assert!(!r.item_hidden.contains(&1));
        r.set_item_bucket(1, Bucket::Normal);
        assert!(r.is_empty());
        r.set_cat_bucket("7", Bucket::Hidden);
        assert_eq!(r.cat_bucket("7"), Bucket::Hidden);
    }

    #[test]
    fn pin_checks() {
        let mut c = AccountCuration::default();
        assert!(c.check_pin("a", "anything"), "no PIN set");
        c.set_pin("a", Some("1234"));
        assert!(c.check_pin("a", "1234"));
        assert!(!c.check_pin("a", "4321"));
        assert!(!c.check_pin("b", "1234"), "hash depends on the account");
        assert!(!c.pin_hash.as_ref().unwrap().contains("1234"));
    }
}
