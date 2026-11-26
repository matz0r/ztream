//! Channel logo loading: fetched on demand, thumbnailed off the UI thread,
//! and cached on disk (`~/.cache/ztream/logos`) so they show instantly next time.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime};

use eframe::egui;

/// Thumbnails are stored at most this many pixels on the longer side.
const THUMB: u32 = 128;
const MAX_DOWNLOAD: usize = 4 * 1024 * 1024;
const CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
const CONCURRENT_DOWNLOADS: usize = 6;

enum Entry {
    Pending,
    Ready(egui::TextureHandle),
    Failed,
}

pub struct Logos {
    entries: HashMap<String, Entry>,
    tx: Sender<(String, Option<egui::ColorImage>)>,
    rx: Receiver<(String, Option<egui::ColorImage>)>,
    rt: tokio::runtime::Handle,
    http: reqwest::Client,
    limit: Arc<tokio::sync::Semaphore>,
    cache_dir: Option<PathBuf>,
    ctx: egui::Context,
}

impl Logos {
    pub fn new(ctx: egui::Context, rt: tokio::runtime::Handle, user_agent: &str) -> Self {
        let (tx, rx) = channel();
        let http = http_client(user_agent);
        let cache_dir =
            directories::ProjectDirs::from("", "", "ztream").map(|d| d.cache_dir().join("logos"));
        if let Some(dir) = &cache_dir {
            let _ = std::fs::create_dir_all(dir);
        }
        Self {
            entries: HashMap::new(),
            tx,
            rx,
            rt,
            http,
            limit: Arc::new(tokio::sync::Semaphore::new(CONCURRENT_DOWNLOADS)),
            cache_dir,
            ctx,
        }
    }

    pub fn set_user_agent(&mut self, user_agent: &str) {
        self.http = http_client(user_agent);
    }

    /// Upload finished thumbnails as textures. Call once per frame.
    pub fn poll(&mut self) {
        while let Ok((url, img)) = self.rx.try_recv() {
            let entry = match img {
                Some(img) => {
                    let name = format!("logo:{url}");
                    Entry::Ready(
                        self.ctx
                            .load_texture(name, img, egui::TextureOptions::LINEAR),
                    )
                }
                None => Entry::Failed,
            };
            self.entries.insert(url, entry);
        }
    }

    /// The logo for `url`, starting a fetch the first time it is asked for.
    pub fn get(&mut self, url: Option<&str>) -> Option<&egui::TextureHandle> {
        let url = url.filter(|u| u.starts_with("http://") || u.starts_with("https://"))?;
        if !self.entries.contains_key(url) {
            self.entries.insert(url.to_string(), Entry::Pending);
            self.spawn_fetch(url.to_string());
        }
        match self.entries.get(url) {
            Some(Entry::Ready(tex)) => Some(tex),
            _ => None,
        }
    }

    fn spawn_fetch(&self, url: String) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let http = self.http.clone();
        let limit = self.limit.clone();
        let path = self
            .cache_dir
            .as_ref()
            .map(|d| d.join(format!("{:016x}", fnv1a(&url))));
        self.rt.spawn(async move {
            let img = async {
                let bytes = match path.as_ref().and_then(|p| read_fresh(p)) {
                    Some(b) => b,
                    None => {
                        let _permit = limit.acquire().await.ok()?;
                        let bytes = download(&http, &url).await?;
                        if let Some(p) = &path {
                            let _ = tokio::fs::write(p, &bytes).await;
                        }
                        bytes
                    }
                };
                tokio::task::spawn_blocking(move || decode_thumbnail(&bytes))
                    .await
                    .ok()
                    .flatten()
            }
            .await;
            let _ = tx.send((url, img));
            ctx.request_repaint();
        });
    }
}

fn http_client(user_agent: &str) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

fn read_fresh(path: &std::path::Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    let age = SystemTime::now()
        .duration_since(meta.modified().ok()?)
        .unwrap_or_default();
    if age > CACHE_MAX_AGE {
        return None;
    }
    std::fs::read(path).ok()
}

async fn download(http: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    let resp = http.get(url).send().await.ok()?.error_for_status().ok()?;
    if resp
        .content_length()
        .is_some_and(|l| l as usize > MAX_DOWNLOAD)
    {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    (bytes.len() <= MAX_DOWNLOAD && !bytes.is_empty()).then(|| bytes.to_vec())
}

fn decode_thumbnail(bytes: &[u8]) -> Option<egui::ColorImage> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).to_ascii_lowercase();
    if head.contains("<svg") || head.trim_start().starts_with("<?xml") {
        return egui_extras::image::load_svg_bytes_with_size(
            bytes,
            egui::load::SizeHint::Width(THUMB),
            &Default::default(),
        )
        .ok();
    }
    let img = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(THUMB, THUMB)
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Stable 64-bit FNV-1a, used for cache file names.
fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

/// Paint `tex` into `rect`, scaled to fit while keeping its aspect ratio.
pub fn paint_fitted(p: &egui::Painter, rect: egui::Rect, tex: &egui::TextureHandle) {
    let [w, h] = tex.size().map(|v| v as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let scale = (rect.width() / w).min(rect.height() / h);
    let r = egui::Rect::from_center_size(rect.center(), egui::vec2(w * scale, h * scale));
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    p.image(tex.id(), r, uv, egui::Color32::WHITE);
}

/// Placeholder for items without an image: a rounded badge with the first letter.
/// Wide slots get a compact badge; portrait slots (posters) are filled completely.
pub fn paint_badge(p: &egui::Painter, rect: egui::Rect, name: &str) {
    let side = rect.height().min(rect.width());
    let r = if rect.width() > rect.height() {
        egui::Rect::from_center_size(
            rect.center(),
            egui::vec2((side * 1.3).min(rect.width()), side),
        )
    } else {
        rect
    };
    p.rect_filled(r, 4.0, egui::Color32::from_gray(45));
    let letter: String = name
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    p.text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        letter,
        egui::FontId::proportional(side * 0.6),
        egui::Color32::from_gray(150),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_png_into_thumbnail() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(400, 200, image::Rgba([255, 0, 0, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let thumb = decode_thumbnail(&png).unwrap();
        assert_eq!(
            thumb.size,
            [128, 64],
            "keeps aspect ratio, longer side = THUMB"
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_thumbnail(b"<html>not found</html>").is_none());
    }

    #[test]
    fn cache_key_is_stable() {
        assert_eq!(fnv1a("http://x/logo.png"), fnv1a("http://x/logo.png"));
        assert_ne!(fnv1a("a"), fnv1a("b"));
    }
}
