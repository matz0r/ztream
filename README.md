# ztream

A small desktop player for **Xtream Codes IPTV**, written in Rust:
[egui](https://github.com/emilk/egui) for the UI and an embedded **libmpv** for playback.

- Live TV, Movies and Series share one browse window, opened and switched from the tabs at the top: categories on the left, search and sort on the right
- Live TV with short EPG (now/next) and channel zapping; favorite channels in the Favorites list (order them under Sort & filter → Favorites)
- Movies (VOD) as a poster grid with info, seeking
- Series as a cover grid → seasons → episodes
- Downloads of movies and episodes (download button on movie posters, right-click an episode, or "Download season"); saved to the system download folder by default, configurable under Settings → Downloads
- Sort & filter (sliders button, top right): drag categories, channels, movies or series into your own order, or into Hidden / Protected; protected entries only show after entering a PIN (🔒 in the category column). Stored per account in `curation.json` next to the favorites
- Several saved provider profiles (`~/.config/ztream/config.toml`, mode 0600; on Windows `%APPDATA%\ztream\config\config.toml`; passwords are stored in plain text)

## Requirements

- Rust (edition 2024)
- libmpv at runtime (`libmpv.so.2`; on Debian/Ubuntu/Mint: `sudo apt install libmpv2`).
  libmpv is loaded with `dlopen`, so **no `-dev` package is needed to build**.
- OpenGL (ztream uses eframe's glow backend)

```sh
cargo run --release
```

### Linux

GitHub Actions builds `ztream-linux-x86_64.tar.gz` as a CI artifact on Ubuntu
24.04. Extract the archive and run `./ztream` from the extracted directory.
See [Install and updates](#install-and-updates) for versioned releases.

If OpenGL initialization fails, ztream automatically retries once with Mesa
software rendering.

### Windows

ztream builds and runs on Windows 10/11 (x86_64). It needs `libmpv-2.dll` next to
`ztream.exe` (or on `PATH`): take it from the `mpv-dev-x86_64-*.7z` archive of
[shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake/releases).
CI builds a ready-to-run bundle (exe + DLL) as the `ztream-windows-x86_64` artifact.

Building needs the MSVC toolchain (`rustup default stable-msvc`); if the TLS library (aws-lc) fails to build, install CMake and NASM.
Debug builds keep a console window for log output; release builds don't.

## Install and updates

Releases for Linux (`ztream-vX.Y.Z-x86_64-linux.tar.gz`) and Windows
(`ztream-vX.Y.Z-x86_64-windows.zip`, with `libmpv-2.dll`) are on the
[releases page](https://github.com/matz0r/ztream/releases). Unpack one, start ztream and use
**Settings → Install & updates → Install for this user**: that copies ztream to
`~/.local/bin` with a desktop entry (Windows: `%LOCALAPPDATA%\Programs\ztream`, together with
`libmpv-2.dll`, and a Start menu shortcut). No root/admin rights are needed.

The installed copy can update itself: turn on **Check for updates once a day** in the same
section. ztream then looks for a newer release on GitHub at start (at most once a day) and shows
an **Update to x.y.z** button in the top bar. Nothing is downloaded or installed without a click.
The update downloads the release archive, checks the new binary's version, installs it (on
Windows including the bundled libmpv) and offers to restart.

The same from the command line: `ztream --install`, `ztream --uninstall`, `ztream --update`,
`ztream --version`.

## Shortcuts

| Key | Action |
| --- | --- |
| Space | Play / pause |
| F, F11, double-click | Toggle fullscreen (Esc leaves) |
| ← / → | Seek ±10 s (movies/episodes) |
| ↑ / ↓ | Volume |
| PgUp / PgDn | Previous / next channel |
| M | Mute |
| Tab | Show / hide the favorite channels |

## Development

`dev/mock_server.py` is a tiny Xtream mock server (user `demo`, password `secret`) for testing without a real provider:

```sh
mkdir -p dev/media
ffmpeg -f lavfi -i testsrc2=size=1280x720:rate=25 -f lavfi -i sine -t 60 -c:v libx264 -c:a aac -f mpegts dev/media/live1.ts
ffmpeg -f lavfi -i smptebars=size=1280x720:rate=25 -f lavfi -i sine=frequency=660 -t 60 -c:v libx264 -c:a aac -f mpegts dev/media/live2.ts
ffmpeg -f lavfi -i testsrc=size=1280x720:rate=25 -f lavfi -i sine -t 120 -c:v libx264 -c:a aac -movflags +faststart dev/media/movie.mp4
python3 dev/mock_server.py 8899   # then add a profile with server 127.0.0.1:8899
```

Tests: `cargo test` (deserialization of messy provider JSON, URL building).

### Releasing

Bump `version` in `Cargo.toml`, commit, then `git tag vX.Y.Z && git push origin main vX.Y.Z`.
`.github/workflows/release.yml` builds on the `v*` tag and publishes the Linux `.tar.gz` and the
Windows `.zip` (exe + `libmpv-2.dll`). The in-app updater (`src/update.rs`) downloads exactly these
archive names, so keep them in sync. It reads the latest version from the redirect of
`github.com/matz0r/ztream/releases/latest` (no API), and only the installed copy offers updates.
Network test against the latest release: `cargo test -- --ignored downloads_latest_release`.

## Local builds and disk usage

On Linux (or a POSIX shell with the native Rust toolchain), use:

```sh
./build-local.sh
./target/release/ztream
```

This builds a native release with the lockfile and keeps only the executable in
`target/release/`. Its private temporary build directory is removed on success,
failure or a handled interruption. Each invocation recompiles dependencies, so
it trades build speed for disk space. Forced termination (SIGKILL) or power loss
can leave `target/local-build.*` directories; remove those when no build is running.

For frequent development, `cargo run`, `cargo build` and `cargo test` still cache
artifacts. Dev/test builds disable debug symbols and incremental compilation to
reduce their size. For debugging, use `CARGO_PROFILE_DEV_DEBUG=2 cargo build`.
Cargo keeps separate outputs for profiles, targets, dependency versions and
compiler/settings changes; those cached outputs can accumulate across builds.
Use `cargo clean` when done with development to remove them (including binaries
under `target/`). Plain Cargo commands do not run the script's automatic cleanup.
