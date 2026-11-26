#![allow(dead_code)] // Full API models; not every field is shown in the UI yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::de;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AuthResponse {
    #[serde(default, deserialize_with = "de::obj_or_default")]
    pub user_info: UserInfo,
    #[serde(default, deserialize_with = "de::obj_or_default")]
    pub server_info: ServerInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UserInfo {
    #[serde(default, deserialize_with = "de::string")]
    pub username: String,
    #[serde(default, deserialize_with = "de::i64_or_zero")]
    pub auth: i64,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub message: Option<String>,
    /// Unix timestamp; `None` = unlimited.
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub exp_date: Option<i64>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub is_trial: Option<String>,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub active_cons: Option<i64>,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub max_connections: Option<i64>,
    #[serde(default, deserialize_with = "de::vec_lenient")]
    pub allowed_output_formats: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ServerInfo {
    #[serde(default, deserialize_with = "de::opt_string")]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub timezone: Option<String>,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub timestamp_now: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Category {
    #[serde(deserialize_with = "de::string")]
    pub category_id: String,
    #[serde(default, deserialize_with = "de::string")]
    pub category_name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
pub struct LiveStream {
    #[serde(deserialize_with = "de::i64_or_zero")]
    pub stream_id: i64,
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub num: Option<i64>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub stream_icon: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub epg_channel_id: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub category_id: Option<String>,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub tv_archive: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
pub struct VodStream {
    #[serde(deserialize_with = "de::i64_or_zero")]
    pub stream_id: i64,
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub stream_icon: Option<String>,
    #[serde(default, deserialize_with = "de::opt_f64")]
    pub rating: Option<f64>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub category_id: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub container_extension: Option<String>,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub added: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct VodInfo {
    #[serde(default, deserialize_with = "de::obj_or_default")]
    pub info: MediaInfo,
    #[serde(default, deserialize_with = "de::obj_or_default")]
    pub movie_data: MovieData,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MovieData {
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub stream_id: Option<i64>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub container_extension: Option<String>,
}

/// Shared descriptive info for movies and series.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MediaInfo {
    #[serde(default, deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(default, alias = "description", deserialize_with = "de::opt_string")]
    pub plot: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub genre: Option<String>,
    #[serde(
        default,
        alias = "releaseDate",
        alias = "releasedate",
        deserialize_with = "de::opt_string"
    )]
    pub release_date: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub rating: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub duration: Option<String>,
    #[serde(default, alias = "actors", deserialize_with = "de::opt_string")]
    pub cast: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub director: Option<String>,
    #[serde(
        default,
        alias = "movie_image",
        alias = "cover_big",
        deserialize_with = "de::opt_string"
    )]
    pub cover: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
pub struct Series {
    #[serde(deserialize_with = "de::i64_or_zero")]
    pub series_id: i64,
    #[serde(default, deserialize_with = "de::string")]
    pub name: String,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub cover: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub plot: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub genre: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub category_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SeriesInfo {
    #[serde(default, deserialize_with = "de::obj_or_default")]
    pub info: MediaInfo,
    /// Season number → episodes, sorted by season.
    #[serde(default, deserialize_with = "episodes_map")]
    pub episodes: BTreeMap<i64, Vec<Episode>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Episode {
    /// The id used in the stream URL.
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub episode_num: Option<i64>,
    #[serde(default, deserialize_with = "de::string")]
    pub title: String,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub container_extension: Option<String>,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub season: Option<i64>,
    #[serde(default, deserialize_with = "de::obj_or_default")]
    pub info: EpisodeInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EpisodeInfo {
    #[serde(default, deserialize_with = "de::opt_string")]
    pub plot: Option<String>,
    #[serde(default, deserialize_with = "de::opt_string")]
    pub duration: Option<String>,
}

/// `episodes` is usually `{"1": [...], "2": [...]}` but some panels send
/// `[[...], [...]]` or a flat list of episodes.
fn episodes_map<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<i64, Vec<Episode>>, D::Error> {
    let v = Value::deserialize(d)?;
    let mut out: BTreeMap<i64, Vec<Episode>> = BTreeMap::new();
    let parse_list = |v: Value| -> Vec<Episode> {
        match v {
            Value::Array(a) => a
                .into_iter()
                .filter_map(|e| serde_json::from_value(e).ok())
                .collect(),
            Value::Object(m) => m
                .into_iter()
                .filter_map(|(_, e)| serde_json::from_value(e).ok())
                .collect(),
            _ => Vec::new(),
        }
    };
    match v {
        Value::Object(m) => {
            for (k, list) in m {
                let eps = parse_list(list);
                let season = k
                    .trim()
                    .parse()
                    .ok()
                    .or_else(|| eps.first().and_then(|e| e.season))
                    .unwrap_or(0);
                out.entry(season).or_default().extend(eps);
            }
        }
        Value::Array(a) => {
            for (i, item) in a.into_iter().enumerate() {
                if item.is_array() {
                    let eps = parse_list(item);
                    let season = eps.first().and_then(|e| e.season).unwrap_or(i as i64 + 1);
                    out.entry(season).or_default().extend(eps);
                } else if let Ok(ep) = serde_json::from_value::<Episode>(item) {
                    out.entry(ep.season.unwrap_or(1)).or_default().push(ep);
                }
            }
        }
        _ => {}
    }
    for eps in out.values_mut() {
        eps.sort_by_key(|e| e.episode_num.unwrap_or(i64::MAX));
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShortEpg {
    #[serde(default, deserialize_with = "de::vec_lenient")]
    pub epg_listings: Vec<EpgListing>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EpgListing {
    #[serde(default, deserialize_with = "de::base64_string")]
    pub title: String,
    #[serde(default, deserialize_with = "de::base64_string")]
    pub description: String,
    #[serde(default, deserialize_with = "de::opt_i64")]
    pub start_timestamp: Option<i64>,
    #[serde(default, alias = "end_timestamp", deserialize_with = "de::opt_i64")]
    pub stop_timestamp: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture<T: serde::de::DeserializeOwned>(name: &str) -> T {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn auth_with_string_numbers() {
        let a: AuthResponse = fixture("auth.json");
        assert_eq!(a.user_info.auth, 1);
        assert_eq!(a.user_info.exp_date, Some(1893456000));
        assert_eq!(a.user_info.max_connections, Some(2));
        assert_eq!(a.user_info.allowed_output_formats.len(), 3);
        assert_eq!(a.server_info.timestamp_now, Some(1700000000));
    }

    #[test]
    fn live_streams_lenient() {
        #[derive(Deserialize)]
        struct W(#[serde(deserialize_with = "de::vec_lenient")] Vec<LiveStream>);
        let W(list) = fixture("live_streams.json");
        assert_eq!(list.len(), 2, "malformed entry is skipped");
        assert_eq!(list[0].stream_id, 101);
        assert_eq!(list[0].stream_icon, None);
        assert_eq!(list[0].epg_channel_id, None);
        assert_eq!(list[1].stream_id, 102);
        assert_eq!(list[1].num, Some(2));
        assert_eq!(list[1].category_id.as_deref(), Some("5"));
        assert_eq!(list[1].tv_archive, Some(1));
    }

    #[test]
    fn series_info_map() {
        let s: SeriesInfo = fixture("series_info.json");
        assert_eq!(s.info.release_date.as_deref(), Some("2020-01-01"));
        assert_eq!(s.episodes.keys().copied().collect::<Vec<_>>(), vec![1, 2]);
        let s2 = &s.episodes[&2];
        assert_eq!(
            s2[0].id, "2000",
            "episodes sorted by number, numeric id accepted"
        );
        assert_eq!(s2[1].container_extension.as_deref(), Some("mkv"));
        assert_eq!(s2[1].info.plot.as_deref(), Some("p"));
    }

    #[test]
    fn series_info_array_of_seasons() {
        let s: SeriesInfo = fixture("series_info_array.json");
        assert_eq!(s.episodes.len(), 2);
        assert_eq!(s.episodes[&2][0].title, "Two");
        assert!(s.info.name.is_none());
    }

    #[test]
    fn short_epg_base64() {
        let e: ShortEpg = fixture("short_epg.json");
        assert_eq!(e.epg_listings[0].title, "Tagesschau");
        assert_eq!(e.epg_listings[0].description, "Nachrichten über alles");
        assert_eq!(e.epg_listings[0].start_timestamp, Some(1699988400));
        assert_eq!(e.epg_listings[1].title, "Plain title");
        assert_eq!(e.epg_listings[1].stop_timestamp, Some(1699992000));
    }
}
