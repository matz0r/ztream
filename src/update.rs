//! Update of the installed copy from GitHub releases, as in xpaint and
//! battery-state. Checking is off until the user turns on **Check for updates
//! once a day** (Settings → Install & updates); then the installed copy looks up
//! the latest release tag at start, at most once per `CHECK_INTERVAL`. The
//! **Update** button downloads that release, unpacks it to a temporary folder,
//! checks the new binary's `--version` and runs it with `--install`. The new
//! version is used from the next start; the app offers to restart right away.
//!
//! The Windows archive also carries `libmpv-2.dll`, which is unpacked next to
//! the new exe so `--install` copies it into the installation as well.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui;

const REPO: &str = "https://github.com/matz0r/ztream";
const TEMP_PREFIX: &str = "ztream-update-";
const BINARY: &str = if cfg!(windows) {
    "ztream.exe"
} else {
    "ztream"
};
/// Files taken from the archive: the binary, and on Windows the bundled DLLs.
#[cfg(windows)]
const UNPACK: [&str; 2] = [BINARY, crate::install::BUNDLED[0]];
#[cfg(not(windows))]
const UNPACK: [&str; 1] = [BINARY];
/// Must match the archive names in `.github/workflows/release.yml`.
const ASSET_SUFFIX: &str = if cfg!(windows) {
    "x86_64-windows.zip"
} else {
    "x86_64-linux.tar.gz"
};
/// Release archives are tens of MB (libmpv on Windows); this only guards
/// against a broken response.
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;
/// Minimum time between two automatic checks
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

pub enum Msg {
    /// GitHub answered: the latest release, if it is newer than this program
    Checked(Option<semver::Version>),
    /// The update was installed
    Installed(semver::Version),
    Failed(String),
}

/// Saved update state, in the file `update` next to `config.toml`. Only the
/// installed copy reads and writes it.
#[derive(Default, PartialEq, Debug)]
pub struct Settings {
    /// "Check for updates" toggle, off by default
    pub check: bool,
    /// Unix seconds of the last successful check
    pub last_check: u64,
    /// Newest release found by the last check, if newer than that program
    pub latest: Option<semver::Version>,
}

impl Settings {
    fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "ztream").map(|d| d.config_dir().join("update"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key.trim() {
                "check" => settings.check = value.trim() == "1",
                "last_check" => settings.last_check = value.trim().parse().unwrap_or(0),
                "latest" => settings.latest = semver::Version::parse(value.trim()).ok(),
                _ => {}
            }
        }
        settings
    }

    fn format(&self) -> String {
        format!(
            "check={}\nlast_check={}\nlatest={}\n",
            self.check as u8,
            self.last_check,
            self.latest
                .as_ref()
                .map_or(String::new(), ToString::to_string)
        )
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        let result = std::fs::create_dir_all(path.parent().expect("path has a parent"))
            .and_then(|()| std::fs::write(&path, self.format()));
        if let Err(e) = result {
            eprintln!("ztream: can't save {}: {e}", path.display());
        }
    }

    /// The release the Update button offers
    pub fn offered(&self) -> Option<&semver::Version> {
        self.latest.as_ref().filter(|v| self.check && is_newer(v))
    }
}

/// Releases are only built for x86_64 Linux and Windows, and only the
/// installed copy updates itself: a download is updated by downloading again.
pub fn eligible() -> bool {
    cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", windows)
    )) && crate::install::is_running_installed()
}

/// Seconds since the Unix epoch, for the stored time of the last check
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether the last successful check at `last` (Unix seconds) is old enough.
/// A last check in the future (clock changed) also counts as due.
pub fn due(last: u64, now: u64) -> bool {
    now < last || now - last >= CHECK_INTERVAL.as_secs()
}

/// Looks for a newer release in the background. Reports nothing when GitHub
/// can't be reached; offline use is normal and the next start tries again.
pub fn check(ctx: &egui::Context) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        remove_leftovers();
        match latest() {
            Ok(latest) => {
                let _ = tx.send(Msg::Checked(is_newer(&latest).then_some(latest)));
                ctx.request_repaint();
            }
            Err(e) => eprintln!("ztream: update check failed: {e}"),
        }
    });
    rx
}

/// Downloads and installs `version` in the background.
pub fn install(ctx: &egui::Context, version: semver::Version) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(match download_and_install(&version) {
            Ok(()) => Msg::Installed(version),
            Err(e) => Msg::Failed(e),
        });
        ctx.request_repaint();
    });
    rx
}

/// `ztream --update`: installs the latest release if it is newer than this
/// program. Returns the installed version, or None when up to date.
pub fn update_now() -> Result<Option<semver::Version>, String> {
    let version = latest()?;
    if !is_newer(&version) {
        return Ok(None);
    }
    download_and_install(&version)?;
    Ok(Some(version))
}

/// Starts the installed copy, after an install or update.
pub fn restart() -> Result<(), String> {
    let binary = crate::install::Location::user()?.binary;
    let mut child = Command::new(&binary)
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", binary.display()))?;
    std::thread::sleep(Duration::from_millis(500));
    match child.try_wait() {
        Ok(Some(status)) => Err(format!("The updated ztream exited right away ({status})")),
        _ => Ok(()),
    }
}

/// rustls with bundled roots: no OpenSSL needed at runtime.
fn client(timeout: Duration, follow_redirects: bool) -> Result<reqwest::blocking::Client, String> {
    let policy = if follow_redirects {
        reqwest::redirect::Policy::limited(10)
    } else {
        reqwest::redirect::Policy::none()
    };
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent(concat!("ztream/", env!("CARGO_PKG_VERSION")))
        .redirect(policy)
        .build()
        .map_err(|e| e.to_string())
}

/// GitHub redirects /releases/latest to /releases/tag/<tag>. Reading the
/// redirect avoids the rate-limited API and any JSON parsing.
fn latest() -> Result<semver::Version, String> {
    let response = client(Duration::from_secs(10), false)?
        .get(format!("{REPO}/releases/latest"))
        .send()
        .map_err(|e| e.to_string())?;
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            format!(
                "GitHub did not name the latest release (HTTP {})",
                response.status().as_u16()
            )
        })?;
    if location.trim_end_matches('/').ends_with("/releases") {
        return Err("No release of ztream has been published yet".to_owned());
    }
    parse_tag_url(location).ok_or_else(|| format!("unexpected release address {location}"))
}

fn parse_tag_url(url: &str) -> Option<semver::Version> {
    let tag = url.rsplit_once("/releases/tag/")?.1;
    semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

pub fn is_newer(version: &semver::Version) -> bool {
    *version > semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap()
}

fn asset_url(version: &semver::Version) -> String {
    format!("{REPO}/releases/download/v{version}/ztream-v{version}-{ASSET_SUFFIX}")
}

fn download(version: &semver::Version) -> Result<Vec<u8>, String> {
    let response = client(Duration::from_secs(300), true)?
        .get(asset_url(version))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Can't download version {version}: {e}"))?;
    let mut archive = Vec::new();
    response
        .take(MAX_DOWNLOAD + 1)
        .read_to_end(&mut archive)
        .map_err(|e| format!("Download interrupted: {e}"))?;
    if archive.len() as u64 > MAX_DOWNLOAD {
        return Err("The download is unexpectedly large".to_owned());
    }
    Ok(archive)
}

fn download_and_install(version: &semver::Version) -> Result<(), String> {
    let archive = download(version)?;
    // A fresh folder per attempt; create_dir fails instead of reusing a
    // folder someone else prepared.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!("{TEMP_PREFIX}{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    let result = unpack_and_install(&archive, &dir, version);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn unpack_and_install(archive: &[u8], dir: &Path, version: &semver::Version) -> Result<(), String> {
    unpack(archive, dir)?;
    let exe = dir.join(BINARY);

    // Make sure the download is the announced version before it replaces
    // anything.
    let output = hidden(&exe)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Can't start the downloaded program: {e}"))?;
    let reported = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || reported.trim() != version.to_string() {
        return Err(format!(
            "The download reports version {:?} instead of {version}",
            reported.trim()
        ));
    }

    let output = hidden(&exe)
        .arg("--install")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Can't start the installer: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    Err(message
        .lines()
        .last()
        .unwrap_or("Installation failed")
        .to_owned())
}

/// A command that opens no console window when started from the GUI.
fn hidden(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The file name an archive entry is unpacked to, if it is one of `UNPACK`.
/// Archives hold the files in a top-level folder; only the name counts.
fn wanted(path: &str) -> Option<&'static str> {
    let name = path.replace('\\', "/");
    let name = name.rsplit('/').next()?;
    UNPACK.into_iter().find(|f| *f == name)
}

/// Creates `path` for writing; never reuses an existing file.
fn create(path: &Path) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    options
        .open(path)
        .map_err(|e| format!("Can't write {}: {e}", path.display()))
}

#[cfg(windows)]
fn unpack(archive: &[u8], dir: &Path) -> Result<(), String> {
    let broken = |e: &dyn std::fmt::Display| format!("Broken archive: {e}");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|e| broken(&e))?;
    let mut found = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| broken(&e))?;
        let name = entry.name().map_err(|e| broken(&e))?.into_owned();
        if let Some(file) = wanted(&name).filter(|f| entry.is_file() && !found.contains(f)) {
            let mut out = create(&dir.join(file))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| broken(&e))?;
            found.push(file);
        }
    }
    check_unpacked(&found)
}

#[cfg(not(windows))]
fn unpack(archive: &[u8], dir: &Path) -> Result<(), String> {
    let broken = |e: std::io::Error| format!("Broken archive: {e}");
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let mut found = Vec::new();
    for entry in tar.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        let path = entry.path().map_err(broken)?.to_string_lossy().into_owned();
        let is_file = entry.header().entry_type().is_file();
        if let Some(file) = wanted(&path).filter(|f| is_file && !found.contains(f)) {
            let mut out = create(&dir.join(file))?;
            std::io::copy(&mut entry, &mut out).map_err(broken)?;
            found.push(file);
        }
    }
    check_unpacked(&found)
}

/// All files of the bundle must be there: an exe without its DLL would install
/// a ztream that can't play.
fn check_unpacked(found: &[&str]) -> Result<(), String> {
    match UNPACK.iter().find(|f| !found.contains(f)) {
        Some(missing) => Err(format!("{missing} is missing from the download")),
        None => Ok(()),
    }
}

/// Folders of earlier updates that could not be cleaned up.
fn remove_leftovers() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let own = format!("{TEMP_PREFIX}{}-", std::process::id());
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(TEMP_PREFIX) && !name.starts_with(&own) {
            // Fails harmlessly for other users' folders
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_redirect() {
        assert_eq!(
            parse_tag_url("https://github.com/matz0r/ztream/releases/tag/v0.3.0"),
            Some(semver::Version::new(0, 3, 0))
        );
        assert_eq!(
            parse_tag_url("https://github.com/matz0r/ztream/releases"),
            None
        );
        assert_eq!(
            parse_tag_url("https://github.com/x/releases/tag/nightly"),
            None
        );
    }

    #[test]
    fn names_release_asset() {
        let url = asset_url(&semver::Version::new(1, 2, 3));
        let expected = if cfg!(windows) {
            "https://github.com/matz0r/ztream/releases/download/v1.2.3/ztream-v1.2.3-x86_64-windows.zip"
        } else {
            "https://github.com/matz0r/ztream/releases/download/v1.2.3/ztream-v1.2.3-x86_64-linux.tar.gz"
        };
        assert_eq!(url, expected);
    }

    #[test]
    fn checks_once_per_interval() {
        let day = CHECK_INTERVAL.as_secs();
        assert!(due(0, 1_000_000));
        assert!(!due(1_000_000, 1_000_000));
        assert!(!due(1_000_000, 1_000_000 + day - 1));
        assert!(due(1_000_000, 1_000_000 + day));
        assert!(due(1_000_000 + 60, 1_000_000));
    }

    #[test]
    fn only_newer_versions_are_updates() {
        let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert!(!is_newer(&current));
        assert!(is_newer(&semver::Version::new(current.major + 1, 0, 0)));
    }

    #[test]
    fn settings_round_trip() {
        let settings = Settings {
            check: true,
            last_check: 1_700_000_000,
            latest: Some(semver::Version::new(9, 1, 0)),
        };
        assert_eq!(Settings::parse(&settings.format()), settings);
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("check=0\nlatest=\n"), Settings::default());
    }

    #[test]
    fn picks_bundle_files_from_archive() {
        assert_eq!(wanted(&format!("ztream-v1.0.0-x/{BINARY}")), Some(BINARY));
        assert_eq!(wanted(&format!("ztream-v1.0.0-x\\{BINARY}")), Some(BINARY));
        assert_eq!(wanted("ztream-v1.0.0-x/README.md"), None);
        assert_eq!(
            wanted("ztream-v1.0.0-x/libmpv-2.dll").is_some(),
            cfg!(windows)
        );
        assert!(check_unpacked(&UNPACK).is_ok());
        assert!(check_unpacked(&[]).is_err());
    }

    /// A `.tar.gz` like the one the release workflow builds.
    #[cfg(not(windows))]
    fn tarball(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        for (path, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder.append_data(&mut header, path, *data).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    #[cfg(not(windows))]
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ztream-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(not(windows))]
    #[test]
    fn unpacks_release_archive() {
        let dir = temp_dir("unpack-test");
        let archive = tarball(&[
            ("ztream-v1.0.0-x86_64-linux/README.md", b"readme"),
            ("ztream-v1.0.0-x86_64-linux/ztream", b"binary"),
        ]);
        unpack(&archive, &dir).unwrap();
        assert_eq!(std::fs::read(dir.join("ztream")).unwrap(), b"binary");
        assert!(!dir.join("README.md").exists());
        std::fs::remove_dir_all(&dir).unwrap();

        let dir = temp_dir("unpack-missing-test");
        let archive = tarball(&[("ztream-v1.0.0-x86_64-linux/README.md", b"readme")]);
        assert!(unpack(&archive, &dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Installs only after the download reports the announced version. The
    /// "binary" is a script that answers like ztream.
    #[cfg(not(windows))]
    #[test]
    fn installs_only_the_announced_version() {
        let script = b"#!/bin/sh\ncase \"$1\" in\n--version) echo 9.9.9 ;;\n--install) echo installed > \"$(dirname \"$0\")/../installed\" ;;\nesac\n";
        let archive = tarball(&[("ztream-v9.9.9-x86_64-linux/ztream", script)]);

        let root = temp_dir("install-test");
        let dir = root.join("unpacked");
        std::fs::create_dir(&dir).unwrap();
        let err = unpack_and_install(&archive, &dir, &semver::Version::new(9, 9, 8)).unwrap_err();
        assert!(err.contains("9.9.9"), "{err}");
        assert!(!root.join("installed").exists());

        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::create_dir(&dir).unwrap();
        unpack_and_install(&archive, &dir, &semver::Version::new(9, 9, 9)).unwrap();
        assert!(root.join("installed").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Talks to GitHub: `cargo test -- --ignored downloads_latest_release`.
    /// Installs nothing. Needs a published release.
    #[test]
    #[ignore]
    fn downloads_latest_release() {
        let version = latest().unwrap();
        let archive = download(&version).unwrap();
        let dir = std::env::temp_dir().join(format!("ztream-download-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unpack(&archive, &dir).unwrap();
        let output = Command::new(dir.join(BINARY))
            .arg("--version")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            version.to_string()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
