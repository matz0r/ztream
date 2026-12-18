//! Installs ztream for the current user so it shows up in the application menu,
//! as in xpaint and battery-state. The self-update (`update.rs`) installs a new
//! version through this as well.
//!
//! Linux: the binary in `~/.local/bin`, plus the icon and a desktop entry.
//! libmpv comes from the system package manager.
//! Windows: `ztream.exe` and the bundled `libmpv-2.dll` in
//! `%LOCALAPPDATA%\Programs\ztream`, and a Start menu shortcut.

use std::fs;
use std::path::Path;
#[cfg(windows)]
use std::process::Command;

#[cfg(unix)]
pub use unix::Location;
#[cfg(windows)]
pub use windows::{BUNDLED, Location};

/// What `ztream --install` / Settings → Install do: installs the running program.
pub fn install_running() -> Result<Location, String> {
    let location = Location::user()?;
    let exe =
        std::env::current_exe().map_err(|e| format!("Could not find the running program: {e}"))?;
    location.install(&exe)?;
    Ok(location)
}

/// Whether the running program is the installed copy, the only one that
/// updates itself.
pub fn is_running_installed() -> bool {
    Location::user().is_ok_and(|l| l.is_running_installed())
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

#[cfg(unix)]
mod unix {
    use super::{create_parent, error, same_file, write};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const DESKTOP_ENTRY: &str = include_str!("../assets/ztream.desktop");
    const ICONS: [(&str, &[u8]); 1] = [("scalable/apps/ztream.svg", crate::ICON_SVG)];

    /// Where an installation lives.
    pub struct Location {
        pub binary: PathBuf,
        applications: PathBuf,
        pub(super) icons: PathBuf,
    }

    impl Location {
        /// The standard per-user location: `~/.local/bin` and `$XDG_DATA_HOME`
        /// (`~/.local/share` by default).
        pub fn user() -> Result<Self, String> {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or("HOME is not set")?;
            let data = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".local/share"));
            Ok(Self::new(&home.join(".local/bin"), &data))
        }

        pub(super) fn new(bin: &Path, data: &Path) -> Self {
            Self {
                binary: bin.join("ztream"),
                applications: data.join("applications"),
                icons: data.join("icons/hicolor"),
            }
        }

        pub(super) fn desktop_entry(&self) -> PathBuf {
            self.applications.join("ztream.desktop")
        }

        pub fn is_installed(&self) -> bool {
            self.binary.exists() && self.desktop_entry().exists()
        }

        /// Whether the running program is the installed binary.
        pub fn is_running_installed(&self) -> bool {
            std::env::current_exe().is_ok_and(|exe| same_file(&exe, &self.binary))
        }

        /// Installs `binary` (normally the running program) with icon and desktop
        /// entry. Replaces an existing installation.
        pub fn install(&self, binary: &Path) -> Result<(), String> {
            if !same_file(binary, &self.binary) {
                // Copy next to the target and rename over it, which also works while
                // the old installed binary is running.
                let partial = self.binary.with_extension("partial");
                create_parent(&partial)?;
                fs::copy(binary, &partial).map_err(|e| error("copy", binary, e))?;
                fs::rename(&partial, &self.binary).map_err(|e| error("write", &self.binary, e))?;
            }
            for (path, bytes) in ICONS {
                write(&self.icons.join(path), bytes)?;
            }
            // Use the absolute binary path, since ~/.local/bin is not always on the
            // session's PATH.
            let exec = format!("Exec={}", self.binary.display());
            let entry = DESKTOP_ENTRY.replacen("Exec=ztream", &exec, 1);
            write(&self.desktop_entry(), entry.as_bytes())?;
            self.refresh_caches();
            Ok(())
        }

        /// Removes what `install` added. Missing files are fine.
        pub fn uninstall(&self) -> Result<(), String> {
            let icons = ICONS.iter().map(|(path, _)| self.icons.join(path));
            for path in [self.binary.clone(), self.desktop_entry()]
                .into_iter()
                .chain(icons)
            {
                match fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(error("remove", &path, e));
                    }
                    _ => {}
                }
            }
            self.refresh_caches();
            Ok(())
        }

        /// Lets the desktop pick up the changes right away. The tools are optional.
        fn refresh_caches(&self) {
            let _ = Command::new("gtk-update-icon-cache")
                .args(["-q", "-t"])
                .arg(&self.icons)
                .output();
            let _ = Command::new("update-desktop-database")
                .arg("-q")
                .arg(&self.applications)
                .output();
        }
    }
} // mod unix

#[cfg(windows)]
mod windows {
    use super::{create_parent, error, hidden, same_file};
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Files of the release bundle that are installed next to `ztream.exe`.
    /// ztream loads libmpv from its own folder first.
    pub const BUNDLED: [&str; 1] = ["libmpv-2.dll"];

    /// Where an installation lives.
    pub struct Location {
        pub binary: PathBuf,
        shortcut: PathBuf,
    }

    impl Location {
        /// The standard per-user location: `%LOCALAPPDATA%\Programs\ztream` and the
        /// user's Start menu.
        pub fn user() -> Result<Self, String> {
            let local = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .ok_or("LOCALAPPDATA is not set")?;
            let roaming = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .ok_or("APPDATA is not set")?;
            let start_menu = roaming.join(r"Microsoft\Windows\Start Menu\Programs");
            Ok(Self::new(&local.join(r"Programs\ztream"), &start_menu))
        }

        pub(super) fn new(dir: &Path, start_menu: &Path) -> Self {
            Self {
                binary: dir.join("ztream.exe"),
                shortcut: start_menu.join("ztream.lnk"),
            }
        }

        fn dir(&self) -> &Path {
            self.binary.parent().expect("install paths have a parent")
        }

        /// `ztream.exe` and the bundled DLLs, in the installation folder.
        fn files(&self) -> impl Iterator<Item = PathBuf> + '_ {
            std::iter::once(self.binary.clone()).chain(BUNDLED.iter().map(|f| self.dir().join(f)))
        }

        pub fn is_installed(&self) -> bool {
            self.binary.exists() && self.shortcut.exists()
        }

        /// Whether the running program is the installed binary.
        pub fn is_running_installed(&self) -> bool {
            std::env::current_exe().is_ok_and(|exe| same_file(&exe, &self.binary))
        }

        /// Installs `binary` (normally the running program) and the DLLs next to
        /// it, with a Start menu shortcut. Replaces an existing installation.
        pub fn install(&self, binary: &Path) -> Result<(), String> {
            if !same_file(binary, &self.binary) {
                let source = binary.parent().unwrap_or(Path::new("."));
                replace(binary, &self.binary)?;
                for name in BUNDLED {
                    let from = source.join(name);
                    if from.exists() {
                        replace(&from, &self.dir().join(name))?;
                    } else if !self.dir().join(name).exists() {
                        // Own builds may come without it; playback then reports the
                        // missing library.
                        eprintln!("ztream: {name} is not next to {}", binary.display());
                    }
                }
            }
            create_parent(&self.shortcut)?;
            let script = "$ErrorActionPreference = 'Stop'\n\
                 $s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:ZTREAM_LNK)\n\
                 $s.TargetPath = $env:ZTREAM_EXE\n\
                 $s.WorkingDirectory = [IO.Path]::GetDirectoryName($env:ZTREAM_EXE)\n\
                 $s.IconLocation = \"$env:ZTREAM_EXE,0\"\n\
                 $s.Description = 'Xtream Codes IPTV player'\n\
                 $s.Save()\n";
            self.powershell(script)
        }

        /// Removes what `install` added. Missing files are fine.
        pub fn uninstall(&self) -> Result<(), String> {
            let _ = fs::remove_file(&self.shortcut);
            for file in self.files().collect::<Vec<_>>() {
                let _ = fs::remove_file(old(&file));
                match fs::remove_file(&file) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    // In use: move it aside, to the temp folder if it is on the same
                    // drive, so the program folder can go.
                    Err(_) => {
                        let name = file.file_name().unwrap_or_default().to_string_lossy();
                        let temp = std::env::temp_dir()
                            .join(format!("ztream-uninstalled-{}-{name}", std::process::id()));
                        if fs::rename(&file, &temp).is_err() {
                            fs::rename(&file, old(&file)).map_err(|e| error("remove", &file, e))?;
                        }
                    }
                }
            }
            // Only succeeds when empty
            let _ = fs::remove_dir(self.dir());
            Ok(())
        }

        /// Runs `script` with the paths in environment variables, which avoids
        /// quoting them.
        fn powershell(&self, script: &str) -> Result<(), String> {
            let output = hidden("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                ])
                .args(["-Command", script])
                .env("ZTREAM_EXE", &self.binary)
                .env("ZTREAM_LNK", &self.shortcut)
                .output()
                .map_err(|e| format!("Could not start PowerShell: {e}"))?;
            if output.status.success() {
                return Ok(());
            }
            let message = String::from_utf8_lossy(&output.stderr);
            Err(format!(
                "Could not add ztream to the Start menu: {}",
                message.trim()
            ))
        }
    }

    /// Where a replaced file goes: a running exe or a loaded DLL can't be deleted
    /// or overwritten on Windows, but it can be renamed.
    fn old(path: &Path) -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(".old");
        PathBuf::from(name)
    }

    /// Copies `from` over `to`, moving a file in use aside.
    fn replace(from: &Path, to: &Path) -> Result<(), String> {
        let mut partial = to.as_os_str().to_owned();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        create_parent(&partial)?;
        fs::copy(from, &partial).map_err(|e| error("copy", from, e))?;
        // Left over from the last update; fails harmlessly while that program
        // still runs.
        let _ = fs::remove_file(old(to));
        if to.exists() {
            fs::rename(to, old(to)).map_err(|e| error("replace", to, e))?;
        }
        fs::rename(&partial, to).map_err(|e| error("write", to, e))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn replaces_files_in_place() {
            let dir = std::env::temp_dir().join(format!("ztream-replace-{}", std::process::id()));
            let source = dir.join("build/libmpv-2.dll");
            super::super::write(&source, b"new").unwrap();
            let target = dir.join("app/libmpv-2.dll");
            super::super::write(&target, b"old").unwrap();
            replace(&source, &target).unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"new");
            assert_eq!(fs::read(old(&target)).unwrap(), b"old");
            replace(&source, &target).unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"new");
            fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn install_and_uninstall() {
            let dir = std::env::temp_dir().join(format!("ztream-install-{}", std::process::id()));
            let location = Location::new(&dir.join("app"), &dir.join("menu"));
            let source = dir.join("build/ztream.exe");
            super::super::write(&source, b"binary").unwrap();
            super::super::write(&dir.join("build/libmpv-2.dll"), b"mpv").unwrap();
            assert!(!location.is_installed());

            location.install(&source).unwrap();
            assert!(location.is_installed());
            assert_eq!(fs::read(&location.binary).unwrap(), b"binary");
            assert_eq!(fs::read(dir.join("app/libmpv-2.dll")).unwrap(), b"mpv");

            // Replacing it keeps working while the old files exist.
            location.install(&source).unwrap();
            location.install(&location.binary).unwrap();
            assert_eq!(fs::read(&location.binary).unwrap(), b"binary");

            location.uninstall().unwrap();
            assert!(!location.is_installed());
            assert!(!dir.join("app").exists());
            location.uninstall().unwrap();
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}

/// A command that opens no console window when started from the GUI.
#[cfg(windows)]
fn hidden(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn create_parent(path: &Path) -> Result<(), String> {
    let dir = path.parent().expect("install paths have a parent");
    fs::create_dir_all(dir).map_err(|e| error("create", dir, e))
}

#[cfg_attr(not(any(unix, test)), allow(dead_code))]
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    create_parent(path)?;
    fs::write(path, bytes).map_err(|e| error("write", path, e))
}

fn error(action: &str, path: &Path, e: std::io::Error) -> String {
    format!("Could not {action} {}: {e}", path.display())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn install_and_uninstall() {
        let dir = std::env::temp_dir().join(format!("ztream-install-{}", std::process::id()));
        let location = Location::new(&dir.join("bin"), &dir.join("share"));
        let source = dir.join("build/ztream");
        write(&source, b"binary").unwrap();
        assert!(!location.is_installed());

        location.install(&source).unwrap();
        assert!(location.is_installed());
        assert_eq!(fs::read(&location.binary).unwrap(), b"binary");
        let entry = fs::read_to_string(location.desktop_entry()).unwrap();
        let exec = format!("Exec={}", location.binary.display());
        assert!(entry.lines().any(|l| l == exec), "{entry}");
        let icon = fs::read(location.icons.join("scalable/apps/ztream.svg")).unwrap();
        let image = egui_extras::image::load_svg_bytes_with_size(
            &icon,
            eframe::egui::load::SizeHint::Width(64),
            &Default::default(),
        )
        .unwrap();
        assert_eq!(image.size, [64, 64]);
        assert_eq!(image[(32, 0)].a(), 0);
        assert_eq!(image[(32, 63)].a(), 0);

        // Installing the installed binary again leaves it intact.
        location.install(&location.binary).unwrap();
        assert_eq!(fs::read(&location.binary).unwrap(), b"binary");

        location.uninstall().unwrap();
        assert!(!location.is_installed());
        assert!(!location.icons.join("scalable/apps/ztream.svg").exists());
        location.uninstall().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
