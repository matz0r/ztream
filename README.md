# ztream

A small desktop player for **Xtream Codes IPTV**, written in Rust:
[egui](https://github.com/emilk/egui) for the UI and an embedded **libmpv** for playback.

- Live TV with categories, search, short EPG (now/next) and channel zapping
- Movies (VOD) with info, seeking
- Series → seasons → episodes
- Downloads of movies and episodes (download button on Movies X posters, right-click an episode, or "Download season"); saved to the system download folder by default, configurable under Settings → Downloads
- Several saved provider profiles (`~/.config/ztream/config.toml`, mode 0600; on Windows `%APPDATA%\ztream\config\config.toml`; passwords are stored in plain text)

## Requirements

- Rust (edition 2024)
- libmpv at runtime (`libmpv.so.2`; on Debian/Ubuntu/Mint: `sudo apt install libmpv2`).
  libmpv is loaded with `dlopen`, so **no `-dev` package is needed to build**.
- OpenGL (ztream uses eframe's glow backend)

```sh
cargo run --release
```

### Windows

ztream builds and runs on Windows 10/11 (x86_64). It needs `libmpv-2.dll` next to
`ztream.exe` (or on `PATH`): take it from the `mpv-dev-x86_64-*.7z` archive of
[shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake/releases).
CI builds a ready-to-run bundle (exe + DLL) as the `ztream-windows-x86_64` artifact.

Building needs the MSVC toolchain (`rustup default stable-msvc`); if the TLS library (aws-lc) fails to build, install CMake and NASM.
Debug builds keep a console window for log output; release builds don't.

## Shortcuts

| Key | Action |
| --- | --- |
| Space | Play / pause |
| F, F11, double-click | Toggle fullscreen (Esc leaves) |
| ← / → | Seek ±10 s (movies/episodes) |
| ↑ / ↓ | Volume |
| PgUp / PgDn | Previous / next channel |
| M | Mute |
| Tab | Show / hide the lists |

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
