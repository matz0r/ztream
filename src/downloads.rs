//! Downloads of movies and episodes into a local folder.
//!
//! Downloads run one at a time (providers often allow only one or two connections) on the
//! shared tokio runtime. Data is written to `<name>.part` and renamed once complete.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use tokio::io::AsyncWriteExt as _;

#[derive(Debug, Clone, PartialEq)]
pub enum DlState {
    Queued,
    Running,
    Done,
    Failed(String),
    Cancelled,
}

impl DlState {
    pub fn is_active(&self) -> bool {
        matches!(self, DlState::Queued | DlState::Running)
    }
}

/// Progress shared between the download task and the UI.
struct Shared {
    state: Mutex<DlState>,
    received: AtomicU64,
    /// 0 = unknown.
    total: AtomicU64,
    cancel: AtomicBool,
}

impl Shared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(DlState::Queued),
            received: AtomicU64::new(0),
            total: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
        })
    }

    fn set(&self, state: DlState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = state;
    }
}

/// What the UI shows for a download.
#[derive(Debug, Clone, Default)]
pub struct DownloadInfo {
    pub title: String,
    /// Secondary line, e.g. `Series · S01E02` (may be empty).
    pub subtitle: String,
    /// Poster/cover URL.
    pub image: Option<String>,
}

pub struct Download {
    pub id: u64,
    pub info: DownloadInfo,
    pub dest: PathBuf,
    url: String,
    shared: Arc<Shared>,
    /// Smoothed transfer rate in bytes/s (updated by [`Downloads::update_speeds`]).
    speed: f64,
    sample: Option<(Instant, u64)>,
}

impl Download {
    pub fn state(&self) -> DlState {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Smoothed transfer rate in bytes per second (0 when unknown).
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Bytes received and total size (if the server sent one).
    pub fn progress(&self) -> (u64, Option<u64>) {
        let total = self.shared.total.load(Ordering::Relaxed);
        (
            self.shared.received.load(Ordering::Relaxed),
            (total > 0).then_some(total),
        )
    }
}

/// A queued download, handed to the worker.
struct Job {
    http: reqwest::Client,
    url: String,
    dest: PathBuf,
    shared: Arc<Shared>,
}

pub struct Downloads {
    items: Vec<Download>,
    next_id: u64,
    http: reqwest::Client,
    /// Jobs go to a single worker task, which runs them one at a time in order.
    queue: tokio::sync::mpsc::UnboundedSender<Job>,
}

fn http_client(user_agent: &str) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(user_agent)
        .connect_timeout(Duration::from_secs(15))
        // No total timeout (files are large), but give up on a stalled connection.
        .read_timeout(Duration::from_secs(60))
        .build()
        .unwrap_or_default()
}

impl Downloads {
    pub fn new(ctx: egui::Context, rt: tokio::runtime::Handle, user_agent: &str) -> Self {
        let (queue, mut jobs) = tokio::sync::mpsc::unbounded_channel::<Job>();
        rt.spawn(async move {
            while let Some(job) = jobs.recv().await {
                run(job, &ctx).await;
            }
        });
        Self {
            items: Vec::new(),
            next_id: 1,
            http: http_client(user_agent),
            queue,
        }
    }

    pub fn set_user_agent(&mut self, user_agent: &str) {
        self.http = http_client(user_agent);
    }

    pub fn items(&self) -> &[Download] {
        &self.items
    }

    pub fn active_count(&self) -> usize {
        self.items.iter().filter(|d| d.state().is_active()).count()
    }

    /// Queue `url` to be saved as `dir/rel_path` (a unique name is picked if it exists).
    /// Returns the final path, or an error if the same stream is already being downloaded.
    pub fn enqueue(
        &mut self,
        info: DownloadInfo,
        url: String,
        dir: &Path,
        rel_path: &Path,
    ) -> Result<PathBuf, String> {
        if self
            .items
            .iter()
            .any(|d| d.url == url && d.state().is_active())
        {
            return Err(format!("{} is already being downloaded", info.title));
        }
        let dest = self.unique_dest(&dir.join(rel_path));
        self.start(info, url, dest.clone());
        Ok(dest)
    }

    /// Try a failed or cancelled download again (same file name).
    pub fn retry(&mut self, id: u64) {
        let Some(i) = self.items.iter().position(|d| d.id == id) else {
            return;
        };
        if self.items[i].state().is_active() {
            return;
        }
        let d = self.items.remove(i);
        self.start(d.info, d.url, d.dest);
    }

    /// Sample the received bytes of running downloads to estimate their speed.
    pub fn update_speeds(&mut self) {
        let now = Instant::now();
        for d in &mut self.items {
            if d.state() != DlState::Running {
                d.speed = 0.0;
                d.sample = None;
                continue;
            }
            let bytes = d.shared.received.load(Ordering::Relaxed);
            match d.sample {
                None => d.sample = Some((now, bytes)),
                Some((t, b)) => {
                    let dt = now.duration_since(t).as_secs_f64();
                    if dt >= 0.5 {
                        let rate = bytes.saturating_sub(b) as f64 / dt;
                        d.speed = if d.speed == 0.0 {
                            rate
                        } else {
                            0.7 * d.speed + 0.3 * rate
                        };
                        d.sample = Some((now, bytes));
                    }
                }
            }
        }
    }

    pub fn cancel(&self, id: u64) {
        if let Some(d) = self.items.iter().find(|d| d.id == id) {
            d.shared.cancel.store(true, Ordering::Relaxed);
            // Queued ones never got a permit: mark them right away.
            let mut state = d.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if *state == DlState::Queued {
                *state = DlState::Cancelled;
            }
        }
    }

    /// Remove an entry from the list (finished ones only; the file stays).
    pub fn remove(&mut self, id: u64) {
        self.items.retain(|d| d.id != id || d.state().is_active());
    }

    pub fn clear_finished(&mut self) {
        self.items.retain(|d| d.state().is_active());
    }

    /// Cancel everything and remove partial files (on exit).
    pub fn shutdown(&self) {
        for d in &self.items {
            if d.state().is_active() {
                d.shared.cancel.store(true, Ordering::Relaxed);
                let _ = std::fs::remove_file(part_path(&d.dest));
            }
        }
    }

    fn start(&mut self, info: DownloadInfo, url: String, dest: PathBuf) {
        let shared = Shared::new();
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Download {
            id,
            info,
            dest: dest.clone(),
            url: url.clone(),
            shared: shared.clone(),
            speed: 0.0,
            sample: None,
        });
        let job = Job {
            http: self.http.clone(),
            url,
            dest,
            shared,
        };
        if let Err(e) = self.queue.send(job) {
            e.0.shared
                .set(DlState::Failed("download worker stopped".into()));
        }
    }

    /// `path`, or `name (1).ext`, `name (2).ext`, … if a file or another download uses it.
    fn unique_dest(&self, path: &Path) -> PathBuf {
        let taken = |p: &Path| {
            p.exists()
                || self
                    .items
                    .iter()
                    .any(|d| d.dest == p && d.state().is_active())
        };
        if !taken(path) {
            return path.to_path_buf();
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        (1..)
            .map(|n| path.with_file_name(format!("{stem} ({n}){ext}")))
            .find(|p| !taken(p))
            .expect("unbounded range")
    }
}

/// Run one job to completion and record the outcome.
async fn run(job: Job, ctx: &egui::Context) {
    let Job {
        http,
        url,
        dest,
        shared,
    } = job;
    if shared.cancel.load(Ordering::Relaxed) {
        shared.set(DlState::Cancelled);
        return;
    }
    shared.set(DlState::Running);
    ctx.request_repaint();
    let result = fetch(&http, &url, &dest, &shared).await;
    let part = part_path(&dest);
    let state = match result {
        Ok(()) => DlState::Done,
        Err(_) if shared.cancel.load(Ordering::Relaxed) => {
            let _ = tokio::fs::remove_file(&part).await;
            DlState::Cancelled
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            DlState::Failed(e)
        }
    };
    shared.set(state);
    ctx.request_repaint();
}

async fn fetch(
    http: &reqwest::Client,
    url: &str,
    dest: &Path,
    shared: &Shared,
) -> Result<(), String> {
    // Errors must not show the URL: it contains the username and password.
    let net = |e: reqwest::Error| e.without_url().to_string();
    let io = |e: std::io::Error| e.to_string();

    if let Some(dir) = dest.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    let mut resp = http.get(url).send().await.map_err(net)?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("server returned HTTP {status}"));
    }
    shared
        .total
        .store(resp.content_length().unwrap_or(0), Ordering::Relaxed);

    let part = part_path(dest);
    let file = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("could not write {}: {e}", part.display()))?;
    let mut out = tokio::io::BufWriter::with_capacity(1 << 20, file);
    while let Some(chunk) = resp.chunk().await.map_err(net)? {
        if shared.cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        out.write_all(&chunk).await.map_err(io)?;
        shared
            .received
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    out.flush().await.map_err(io)?;
    drop(out);

    let total = shared.total.load(Ordering::Relaxed);
    let received = shared.received.load(Ordering::Relaxed);
    if total > 0 && received < total {
        return Err(format!(
            "connection closed early ({} of {})",
            fmt_size(received),
            fmt_size(total)
        ));
    }
    tokio::fs::rename(&part, dest).await.map_err(io)
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// The OS download folder (e.g. `~/Downloads`), falling back to the home directory.
pub fn default_dir() -> PathBuf {
    directories::UserDirs::new()
        .map(|d| {
            d.download_dir()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| d.home_dir().join("Downloads"))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Make a title safe to use as a file name on all platforms.
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let mut s: String = cleaned
        .trim()
        .trim_matches('.')
        .trim()
        .chars()
        .take(150)
        .collect();
    s = s.trim_end().to_string();
    if s.is_empty() { "download".into() } else { s }
}

/// The container extension from the server if it looks sane, else `mp4`.
pub fn file_ext(ext: Option<&str>) -> String {
    match ext.map(str::trim) {
        Some(e)
            if !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            e.to_ascii_lowercase()
        }
        _ => "mp4".into(),
    }
}

/// `Movie title.mkv`
pub fn movie_path(name: &str, ext: Option<&str>) -> PathBuf {
    PathBuf::from(format!("{}.{}", sanitize_file_name(name), file_ext(ext)))
}

/// `Series/Series - S01E02 - Title.mkv` (or the episode title alone if it already has SxxEyy).
pub fn episode_path(
    series: &str,
    season: i64,
    episode: Option<i64>,
    title: &str,
    ext: Option<&str>,
) -> PathBuf {
    let code = match episode {
        Some(n) => format!("S{season:02}E{n:02}"),
        None => format!("S{season:02}"),
    };
    let title = title.trim();
    let name = if episode.is_some() && title.to_uppercase().contains(&code) {
        title.to_string()
    } else if title.is_empty() {
        format!("{series} - {code}")
    } else {
        format!("{series} - {code} - {title}")
    };
    PathBuf::from(sanitize_file_name(series)).join(format!(
        "{}.{}",
        sanitize_file_name(&name),
        file_ext(ext)
    ))
}

/// Remaining time as `45 s`, `12 min` or `1 h 05 min`.
pub fn fmt_eta(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min", s.div_ceil(60))
    } else {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    }
}

pub fn fmt_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[unit])
    }
}

/// Open a folder in the system file manager.
pub fn open_folder(path: &Path) -> std::io::Result<()> {
    let cmd = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(cmd)
        .arg(path)
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_file_name("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(sanitize_file_name("  ..hidden.. "), "hidden");
        assert_eq!(sanitize_file_name("\t"), "download");
    }

    #[test]
    fn builds_paths() {
        assert_eq!(
            movie_path("Heat (1995)", Some("MKV")),
            PathBuf::from("Heat (1995).mkv")
        );
        assert_eq!(movie_path("X", Some("../x")), PathBuf::from("X.mp4"));
        assert_eq!(
            episode_path("Show", 1, Some(2), "Pilot", None),
            PathBuf::from("Show").join("Show - S01E02 - Pilot.mp4")
        );
        assert_eq!(
            episode_path("Show", 1, Some(2), "Show - S01E02 - Pilot", Some("mkv")),
            PathBuf::from("Show").join("Show - S01E02 - Pilot.mkv")
        );
    }

    #[test]
    fn picks_part_path() {
        assert_eq!(
            part_path(Path::new("/a/b.mkv")),
            PathBuf::from("/a/b.mkv.part")
        );
    }
}
