use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use serde::de::DeserializeOwned;

use super::models::*;

/// Output container for live streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveFormat {
    #[default]
    Ts,
    M3u8,
}

impl LiveFormat {
    pub fn ext(self) -> &'static str {
        match self {
            LiveFormat::Ts => "ts",
            LiveFormat::M3u8 => "m3u8",
        }
    }
}

#[derive(Clone)]
pub struct XtreamClient {
    base: String,
    username: String,
    password: String,
    http: reqwest::Client,
}

/// Normalize what the user typed into `scheme://host[:port]` without trailing slash.
pub fn normalize_server(input: &str) -> String {
    let mut s = input.trim().to_string();
    if !s.contains("://") {
        s = format!("http://{s}");
    }
    // Users often paste the full player_api / get.php URL.
    for marker in ["/player_api.php", "/get.php", "/xmltv.php"] {
        if let Some(i) = s.find(marker) {
            s.truncate(i);
        }
    }
    while s.ends_with('/') {
        s.pop();
    }
    s
}

impl XtreamClient {
    pub fn new(server: &str, username: &str, password: &str, user_agent: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self {
            base: normalize_server(server),
            username: username.trim().to_string(),
            password: password.trim().to_string(),
            http,
        })
    }

    async fn api<T: DeserializeOwned>(&self, params: &[(&str, &str)]) -> Result<T> {
        let mut query: Vec<(&str, &str)> =
            vec![("username", &self.username), ("password", &self.password)];
        query.extend_from_slice(params);
        let resp = self
            .http
            .get(format!("{}/player_api.php", self.base))
            .query(&query)
            .send()
            .await
            .with_context(|| format!("could not reach {}", self.base))?;
        let status = resp.status();
        let body = resp.bytes().await.context("failed to read response")?;
        if !status.is_success() {
            bail!("server returned HTTP {status}");
        }
        serde_json::from_slice(&body).with_context(|| {
            let preview: String = String::from_utf8_lossy(&body).chars().take(120).collect();
            format!("unexpected response from server: {preview}")
        })
    }

    pub async fn authenticate(&self) -> Result<AuthResponse> {
        let auth: AuthResponse = self.api(&[]).await?;
        if auth.user_info.auth != 1 {
            bail!(
                "login failed: {}",
                auth.user_info
                    .message
                    .clone()
                    .unwrap_or_else(|| "invalid username or password".into())
            );
        }
        if let Some(status) = &auth.user_info.status
            && !status.eq_ignore_ascii_case("active")
        {
            bail!("account status: {status}");
        }
        Ok(auth)
    }

    fn with_category<'a>(action: &'a str, category: Option<&'a str>) -> Vec<(&'a str, &'a str)> {
        let mut p = vec![("action", action)];
        if let Some(c) = category {
            p.push(("category_id", c));
        }
        p
    }

    pub async fn live_categories(&self) -> Result<Vec<Category>> {
        self.list(&[("action", "get_live_categories")]).await
    }

    pub async fn vod_categories(&self) -> Result<Vec<Category>> {
        self.list(&[("action", "get_vod_categories")]).await
    }

    pub async fn series_categories(&self) -> Result<Vec<Category>> {
        self.list(&[("action", "get_series_categories")]).await
    }

    pub async fn live_streams(&self, category: Option<&str>) -> Result<Vec<LiveStream>> {
        self.list(&Self::with_category("get_live_streams", category))
            .await
    }

    pub async fn vod_streams(&self, category: Option<&str>) -> Result<Vec<VodStream>> {
        self.list(&Self::with_category("get_vod_streams", category))
            .await
    }

    pub async fn series(&self, category: Option<&str>) -> Result<Vec<Series>> {
        self.list(&Self::with_category("get_series", category))
            .await
    }

    pub async fn vod_info(&self, vod_id: i64) -> Result<VodInfo> {
        let id = vod_id.to_string();
        self.api(&[("action", "get_vod_info"), ("vod_id", &id)])
            .await
    }

    pub async fn series_info(&self, series_id: i64) -> Result<SeriesInfo> {
        let id = series_id.to_string();
        self.api(&[("action", "get_series_info"), ("series_id", &id)])
            .await
    }

    pub async fn short_epg(&self, stream_id: i64, limit: u32) -> Result<Vec<EpgListing>> {
        let id = stream_id.to_string();
        let limit = limit.to_string();
        let epg: ShortEpg = self
            .api(&[
                ("action", "get_short_epg"),
                ("stream_id", &id),
                ("limit", &limit),
            ])
            .await?;
        Ok(epg.epg_listings)
    }

    /// Lists: tolerate `null`/objects and skip malformed entries.
    async fn list<T: DeserializeOwned>(&self, params: &[(&str, &str)]) -> Result<Vec<T>> {
        #[derive(serde::Deserialize)]
        struct Wrap<T: DeserializeOwned>(
            #[serde(deserialize_with = "super::de::vec_lenient")] Vec<T>,
        );
        let w: Wrap<T> = self.api(params).await?;
        Ok(w.0)
    }

    pub fn live_url(&self, stream_id: i64, format: LiveFormat) -> String {
        format!(
            "{}/live/{}/{}/{}.{}",
            self.base,
            self.username,
            self.password,
            stream_id,
            format.ext()
        )
    }

    pub fn movie_url(&self, stream_id: i64, ext: Option<&str>) -> String {
        format!(
            "{}/movie/{}/{}/{}.{}",
            self.base,
            self.username,
            self.password,
            stream_id,
            ext.unwrap_or("mp4")
        )
    }

    pub fn episode_url(&self, episode_id: &str, ext: Option<&str>) -> String {
        format!(
            "{}/series/{}/{}/{}.{}",
            self.base,
            self.username,
            self.password,
            episode_id,
            ext.unwrap_or("mp4")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_server() {
        assert_eq!(
            normalize_server("example.com:8080/"),
            "http://example.com:8080"
        );
        assert_eq!(normalize_server(" https://x.tv "), "https://x.tv");
        assert_eq!(
            normalize_server("http://x.tv:80/player_api.php?username=a&password=b"),
            "http://x.tv:80"
        );
        assert_eq!(
            normalize_server("http://x.tv/get.php?username=a"),
            "http://x.tv"
        );
    }

    #[test]
    fn builds_urls() {
        let c = XtreamClient::new("x.tv:8080", "user", "pass", "test").unwrap();
        assert_eq!(
            c.live_url(42, LiveFormat::Ts),
            "http://x.tv:8080/live/user/pass/42.ts"
        );
        assert_eq!(
            c.live_url(42, LiveFormat::M3u8),
            "http://x.tv:8080/live/user/pass/42.m3u8"
        );
        assert_eq!(
            c.movie_url(7, Some("mkv")),
            "http://x.tv:8080/movie/user/pass/7.mkv"
        );
        assert_eq!(
            c.episode_url("99", None),
            "http://x.tv:8080/series/user/pass/99.mp4"
        );
    }
}
