//! Embedded mpv player: mpv decodes/streams, we render its frames into an
//! OpenGL FBO and blit them into the egui frame via a paint callback.

mod ffi;

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use eframe::egui;
use eframe::egui_glow;
use eframe::glow::{self, HasContext as _};

use ffi::*;

type ProcAddressFn = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

/// Snapshot of the player state, refreshed by [`Player::poll`] every frame.
#[derive(Default, Clone, Debug)]
pub struct PlayerState {
    /// A file is loaded (or loading).
    pub active: bool,
    pub paused: bool,
    pub buffering: bool,
    pub cache_percent: Option<i64>,
    pub time_pos: Option<f64>,
    pub duration: Option<f64>,
    pub seekable: bool,
    pub volume: f64,
    pub muted: bool,
    pub video_size: Option<(i64, i64)>,
    pub video_codec: Option<String>,
    pub hwdec: Option<String>,
    /// Audio and subtitle tracks of the current stream.
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

impl TrackKind {
    fn property(self) -> &'static str {
        match self {
            TrackKind::Audio => "aid",
            TrackKind::Subtitle => "sid",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub id: i64,
    pub kind: TrackKind,
    pub label: String,
    pub selected: bool,
}

pub enum PlayerEvent {
    FileLoaded,
    /// Playback ended; `Some` carries an error description.
    Ended(Option<String>),
}

pub struct Player {
    api: &'static Api,
    handle: *mut mpv_handle,
    video: Arc<Mutex<VideoTarget>>,
    ctx_ptr: *mut egui::Context,
    proc_ptr: *mut ProcAddressFn,
    last_error_log: Option<String>,
    last_track_refresh: std::time::Instant,
    pub state: PlayerState,
}

/// GL-side state, only touched from the paint callback (GL thread).
struct VideoTarget {
    render_ctx: *mut mpv_render_context,
    fbo: Option<glow::Framebuffer>,
    texture: Option<glow::Texture>,
    size: (i32, i32),
    software_pixels: Option<Vec<u32>>,
}

// SAFETY: the render context and GL objects are only used on the GL thread
// (inside paint callbacks and `Player::shutdown`), serialized by the mutex.
unsafe impl Send for VideoTarget {}

unsafe extern "C" fn wakeup(d: *mut c_void) {
    let ctx = unsafe { &*(d as *const egui::Context) };
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

unsafe extern "C" fn get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    let f = unsafe { &*(ctx as *const ProcAddressFn) };
    f(unsafe { CStr::from_ptr(name) }) as *mut c_void
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

impl Player {
    /// Create mpv and its OpenGL render context. Must be called while the
    /// eframe GL context is current (i.e. from the app creator).
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        volume: f64,
        settings: &crate::config::PlaybackSettings,
    ) -> Result<Self> {
        let api = ffi::api()?;
        let Some(proc_fn) = cc.get_proc_address.clone() else {
            bail!("eframe must run with the glow (OpenGL) renderer");
        };
        // Keep video out of libmpv's OpenGL renderer when Mesa is running on the CPU.
        let software = cfg!(target_os = "linux")
            && std::env::var("LIBGL_ALWAYS_SOFTWARE").as_deref() == Ok("1");

        let handle = unsafe { (api.mpv_create)() };
        if handle.is_null() {
            bail!("mpv_create failed");
        }

        let player = Self {
            api,
            handle,
            video: Arc::new(Mutex::new(VideoTarget {
                render_ctx: std::ptr::null_mut(),
                fbo: None,
                texture: None,
                size: (0, 0),
                software_pixels: software.then(Vec::new),
            })),
            ctx_ptr: Box::into_raw(Box::new(cc.egui_ctx.clone())),
            proc_ptr: Box::into_raw(Box::new(proc_fn)),
            last_error_log: None,
            last_track_refresh: std::time::Instant::now(),
            state: PlayerState {
                volume,
                ..Default::default()
            },
        };

        let volume_str = format!("{volume}");
        let buffer_str = format!("{}MiB", settings.buffer_mib.max(1));
        let options: &[(&str, &str)] = &[
            ("vo", "libmpv"),
            ("hwdec", if software { "no" } else { "auto-safe" }),
            ("idle", "yes"),
            ("keep-open", "no"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("cache", "yes"),
            ("demuxer-max-bytes", &buffer_str),
            ("demuxer-max-back-bytes", "50MiB"),
            ("demuxer-readahead-secs", "20"),
            ("network-timeout", "20"),
            ("user-agent", settings.user_agent()),
            (
                "stream-lavf-o",
                "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=5",
            ),
            ("volume", &volume_str),
            ("volume-max", "150"),
        ];
        for (k, v) in options {
            let r =
                unsafe { (api.mpv_set_option_string)(handle, cstr(k).as_ptr(), cstr(v).as_ptr()) };
            if r < 0 {
                eprintln!("mpv: option {k}={v} rejected: {}", error_string(api, r));
            }
        }

        let r = unsafe { (api.mpv_initialize)(handle) };
        if r < 0 {
            bail!("mpv_initialize failed: {}", error_string(api, r));
        }
        unsafe {
            (api.mpv_request_log_messages)(handle, c"error".as_ptr());
            (api.mpv_set_wakeup_callback)(handle, Some(wakeup), player.ctx_ptr as *mut c_void);
        }

        // Render context.
        let mut init = mpv_opengl_init_params {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: player.proc_ptr as *mut c_void,
        };
        let mut opengl_params = [
            mpv_render_param {
                type_: MPV_RENDER_PARAM_API_TYPE,
                data: MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: &mut init as *mut _ as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let mut software_params = [
            mpv_render_param {
                type_: MPV_RENDER_PARAM_API_TYPE,
                data: MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let params = if software {
            &mut software_params[..]
        } else {
            &mut opengl_params[..]
        };
        let mut render_ctx: *mut mpv_render_context = std::ptr::null_mut();
        let r = unsafe {
            (api.mpv_render_context_create)(&mut render_ctx, handle, params.as_mut_ptr())
        };
        if r < 0 {
            bail!("mpv_render_context_create failed: {}", error_string(api, r));
        }
        unsafe {
            (api.mpv_render_context_set_update_callback)(
                render_ctx,
                Some(wakeup),
                player.ctx_ptr as *mut c_void,
            );
        }
        player.video.lock().unwrap().render_ctx = render_ctx;
        Ok(player)
    }

    fn command(&self, args: &[&str]) {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let r = unsafe { (self.api.mpv_command)(self.handle, ptrs.as_mut_ptr()) };
        if r < 0 {
            eprintln!(
                "mpv: command {:?} failed: {}",
                args.first(),
                error_string(self.api, r)
            );
        }
    }

    fn set_flag(&self, name: &CStr, value: bool) {
        let mut v: c_int = value.into();
        unsafe {
            (self.api.mpv_set_property)(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_FLAG,
                &mut v as *mut _ as *mut c_void,
            );
        }
    }

    fn set_f64(&self, name: &CStr, value: f64) {
        let mut v = value;
        unsafe {
            (self.api.mpv_set_property)(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_DOUBLE,
                &mut v as *mut _ as *mut c_void,
            );
        }
    }

    fn get_f64(&self, name: &CStr) -> Option<f64> {
        let mut v = 0f64;
        let r = unsafe {
            (self.api.mpv_get_property)(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_DOUBLE,
                &mut v as *mut _ as *mut c_void,
            )
        };
        (r >= 0).then_some(v)
    }

    fn get_i64(&self, name: &CStr) -> Option<i64> {
        let mut v = 0i64;
        let r = unsafe {
            (self.api.mpv_get_property)(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_INT64,
                &mut v as *mut _ as *mut c_void,
            )
        };
        (r >= 0).then_some(v)
    }

    fn get_flag(&self, name: &CStr) -> Option<bool> {
        let mut v: c_int = 0;
        let r = unsafe {
            (self.api.mpv_get_property)(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_FLAG,
                &mut v as *mut _ as *mut c_void,
            )
        };
        (r >= 0).then_some(v != 0)
    }

    fn get_string(&self, name: &CStr) -> Option<String> {
        unsafe {
            let p = (self.api.mpv_get_property_string)(self.handle, name.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.mpv_free)(p as *mut c_void);
            Some(s).filter(|s| !s.is_empty())
        }
    }

    /// Apply changed playback settings at runtime (effective for the next stream).
    pub fn apply_settings(&mut self, settings: &crate::config::PlaybackSettings) {
        let set = |name: &str, value: &str| unsafe {
            (self.api.mpv_set_property_string)(
                self.handle,
                cstr(name).as_ptr(),
                cstr(value).as_ptr(),
            );
        };
        set(
            "demuxer-max-bytes",
            &format!("{}MiB", settings.buffer_mib.max(1)),
        );
        set("user-agent", settings.user_agent());
    }

    pub fn load(&mut self, url: &str) {
        self.last_error_log = None;
        self.command(&["loadfile", url, "replace"]);
        self.set_flag(c"pause", false);
        self.state.active = true;
    }

    pub fn stop(&mut self) {
        self.command(&["stop"]);
        self.state.active = false;
    }

    pub fn toggle_pause(&mut self) {
        self.command(&["cycle", "pause"]);
    }

    pub fn seek_relative(&mut self, secs: f64) {
        self.command(&["seek", &format!("{secs}"), "relative"]);
    }

    pub fn seek_absolute(&mut self, secs: f64) {
        self.command(&["seek", &format!("{secs}"), "absolute"]);
    }

    pub fn set_volume(&mut self, volume: f64) {
        let v = volume.clamp(0.0, 150.0);
        self.set_f64(c"volume", v);
        self.state.volume = v;
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.set_flag(c"mute", muted);
        self.state.muted = muted;
    }

    /// Drain mpv events and refresh [`Self::state`]. Call once per frame.
    pub fn poll(&mut self) -> Vec<PlayerEvent> {
        let mut events = Vec::new();
        loop {
            let ev = unsafe { &*(self.api.mpv_wait_event)(self.handle, 0.0) };
            match ev.event_id {
                MPV_EVENT_NONE => break,
                MPV_EVENT_FILE_LOADED => {
                    events.push(PlayerEvent::FileLoaded);
                    self.state.tracks.clear();
                    self.last_track_refresh =
                        std::time::Instant::now() - std::time::Duration::from_secs(10);
                }
                MPV_EVENT_LOG_MESSAGE if !ev.data.is_null() => {
                    let msg = unsafe { &*(ev.data as *const mpv_event_log_message) };
                    let text = unsafe { CStr::from_ptr(msg.text) }
                        .to_string_lossy()
                        .trim()
                        .to_string();
                    if !text.is_empty() {
                        self.last_error_log = Some(text);
                    }
                }
                MPV_EVENT_END_FILE if !ev.data.is_null() => {
                    let end = unsafe { &*(ev.data as *const mpv_event_end_file) };
                    match end.reason {
                        MPV_END_FILE_REASON_ERROR => {
                            let mut msg = error_string(self.api, end.error);
                            if let Some(log) = self.last_error_log.take() {
                                msg = format!("{msg} ({log})");
                            }
                            self.state.active = false;
                            events.push(PlayerEvent::Ended(Some(msg)));
                        }
                        MPV_END_FILE_REASON_EOF => {
                            self.state.active = false;
                            events.push(PlayerEvent::Ended(None));
                        }
                        // STOP/REDIRECT happen when we replace the file; not an end of playback.
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        let mut s = self.state.clone();
        s.paused = self.get_flag(c"pause").unwrap_or(false);
        s.buffering = self.get_flag(c"paused-for-cache").unwrap_or(false)
            || (s.active && self.get_flag(c"core-idle").unwrap_or(false) && !s.paused);
        s.cache_percent = self.get_i64(c"cache-buffering-state");
        s.time_pos = self.get_f64(c"time-pos");
        s.duration = self.get_f64(c"duration").filter(|d| *d > 0.0);
        s.seekable = self.get_flag(c"seekable").unwrap_or(false);
        if let Some(v) = self.get_f64(c"volume") {
            s.volume = v;
        }
        s.muted = self.get_flag(c"mute").unwrap_or(false);
        s.video_size = match (
            self.get_i64(c"video-params/w"),
            self.get_i64(c"video-params/h"),
        ) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };
        s.video_codec = self.get_string(c"video-codec");
        s.hwdec = self.get_string(c"hwdec-current").filter(|h| h != "no");
        if !s.active {
            s.tracks.clear();
        } else if self.last_track_refresh.elapsed() > std::time::Duration::from_secs(1) {
            // Live streams can announce tracks late, so keep refreshing (cheap property reads).
            s.tracks = self.read_tracks();
            self.last_track_refresh = std::time::Instant::now();
        }
        self.state = s;
        events
    }

    fn read_tracks(&self) -> Vec<Track> {
        let count = self.get_i64(c"track-list/count").unwrap_or(0);
        let mut tracks = Vec::new();
        for i in 0..count {
            let prop = |name: &str| cstr(&format!("track-list/{i}/{name}"));
            let kind = match self.get_string(&prop("type")).as_deref() {
                Some("audio") => TrackKind::Audio,
                Some("sub") => TrackKind::Subtitle,
                _ => continue,
            };
            let Some(id) = self.get_i64(&prop("id")) else {
                continue;
            };
            let mut parts: Vec<String> = Vec::new();
            if let Some(l) = self.get_string(&prop("lang")) {
                parts.push(l.to_uppercase());
            }
            if let Some(t) = self.get_string(&prop("title")) {
                parts.push(t);
            }
            if kind == TrackKind::Audio
                && let Some(ch) = self.get_i64(&prop("demux-channel-count"))
            {
                parts.push(match ch {
                    1 => "mono".into(),
                    2 => "stereo".into(),
                    6 => "5.1".into(),
                    8 => "7.1".into(),
                    n => format!("{n} ch"),
                });
            }
            let mut label = if parts.is_empty() {
                format!("Track {id}")
            } else {
                parts.join(" · ")
            };
            if let Some(c) = self.get_string(&prop("codec")) {
                label.push_str(&format!("  ({c})"));
            }
            tracks.push(Track {
                id,
                kind,
                label,
                selected: self.get_flag(&prop("selected")).unwrap_or(false),
            });
        }
        tracks
    }

    /// Select a track, or turn the kind off with `None` (subtitles).
    pub fn select_track(&mut self, kind: TrackKind, id: Option<i64>) {
        let value = id.map_or_else(|| "no".to_string(), |i| i.to_string());
        unsafe {
            (self.api.mpv_set_property_string)(
                self.handle,
                cstr(kind.property()).as_ptr(),
                cstr(&value).as_ptr(),
            );
        }
        // Reflect the change right away instead of waiting for the next refresh.
        for t in self.state.tracks.iter_mut().filter(|t| t.kind == kind) {
            t.selected = Some(t.id) == id;
        }
    }

    /// A paint callback that draws the current video frame into `rect`.
    pub fn paint_callback(&self, rect: egui::Rect) -> egui::PaintCallback {
        let target = self.video.clone();
        let api = self.api;
        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut t) = target.lock() {
                    unsafe { t.paint(api, painter.gl(), &info, painter.intermediate_fbo()) };
                }
            })),
        }
    }

    /// Tear down the render context (needs the GL context) and mpv itself.
    pub fn shutdown(&mut self, gl: Option<&glow::Context>) {
        if self.handle.is_null() {
            return;
        }
        unsafe {
            if let Ok(mut t) = self.video.lock() {
                if !t.render_ctx.is_null() {
                    (self.api.mpv_render_context_free)(t.render_ctx);
                    t.render_ctx = std::ptr::null_mut();
                }
                if let Some(gl) = gl {
                    t.delete_gl(gl);
                }
            }
            (self.api.mpv_set_wakeup_callback)(self.handle, None, std::ptr::null_mut());
            (self.api.mpv_terminate_destroy)(self.handle);
            self.handle = std::ptr::null_mut();
            drop(Box::from_raw(self.ctx_ptr));
            drop(Box::from_raw(self.proc_ptr));
        }
    }
}

impl VideoTarget {
    unsafe fn delete_gl(&mut self, gl: &glow::Context) {
        unsafe {
            if let Some(f) = self.fbo.take() {
                gl.delete_framebuffer(f);
            }
            if let Some(t) = self.texture.take() {
                gl.delete_texture(t);
            }
        }
        self.size = (0, 0);
    }

    unsafe fn ensure_size(
        &mut self,
        gl: &glow::Context,
        w: i32,
        h: i32,
    ) -> Option<glow::Framebuffer> {
        if self.size == (w, h) && self.fbo.is_some() {
            return self.fbo;
        }
        unsafe {
            self.delete_gl(gl);
            let tex = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                if self.software_pixels.is_some() {
                    glow::RGB8 as i32
                } else {
                    glow::RGBA8 as i32
                },
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            let fbo = gl.create_framebuffer().ok()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            self.fbo = Some(fbo);
            self.texture = Some(tex);
            self.size = (w, h);
            Some(fbo)
        }
    }

    unsafe fn paint(
        &mut self,
        api: &Api,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        target: Option<glow::Framebuffer>,
    ) {
        if self.render_ctx.is_null() {
            return;
        }
        let vp = info.viewport_in_pixels();
        let (w, h) = (vp.width_px, vp.height_px);
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let resized = self.size != (w, h);
            let Some(fbo) = self.ensure_size(gl, w, h) else {
                return;
            };

            let flags = (api.mpv_render_context_update)(self.render_ctx);
            const MPV_RENDER_UPDATE_FRAME: u64 = 1;
            if resized || flags & MPV_RENDER_UPDATE_FRAME != 0 {
                if let Some(pixels) = &mut self.software_pixels {
                    Self::render_software(api, self.render_ctx, gl, self.texture, [w, h], pixels);
                } else {
                    // egui clips in window coordinates, while mpv draws into a local FBO.
                    // The render API expects scissor and blending to be disabled on entry.
                    gl.disable(glow::SCISSOR_TEST);
                    gl.disable(glow::BLEND);
                    let mut fbo_param = mpv_opengl_fbo {
                        fbo: fbo.0.get() as c_int,
                        w,
                        h,
                        internal_format: 0,
                    };
                    let mut flip: c_int = 1;
                    let mut block: c_int = 0;
                    let mut params = [
                        mpv_render_param {
                            type_: MPV_RENDER_PARAM_OPENGL_FBO,
                            data: &mut fbo_param as *mut _ as *mut c_void,
                        },
                        mpv_render_param {
                            type_: MPV_RENDER_PARAM_FLIP_Y,
                            data: &mut flip as *mut _ as *mut c_void,
                        },
                        mpv_render_param {
                            type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                            data: &mut block as *mut _ as *mut c_void,
                        },
                        mpv_render_param {
                            type_: MPV_RENDER_PARAM_INVALID,
                            data: std::ptr::null_mut(),
                        },
                    ];
                    (api.mpv_render_context_render)(self.render_ctx, params.as_mut_ptr());
                }
            }

            // Copy our FBO into egui's framebuffer, clipped to the clip rect.
            let clip = info.clip_rect_in_pixels();
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
            // mpv's software rows start at the top, while OpenGL uploads start at the bottom.
            let (source_bottom, source_top) = if self.software_pixels.is_some() {
                (h, 0)
            } else {
                (0, h)
            };
            gl.blit_framebuffer(
                0,
                source_bottom,
                w,
                source_top,
                vp.left_px,
                vp.from_bottom_px,
                vp.left_px + w,
                vp.from_bottom_px + h,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
    }

    unsafe fn render_software(
        api: &Api,
        render_ctx: *mut mpv_render_context,
        gl: &glow::Context,
        texture: Option<glow::Texture>,
        mut size: [c_int; 2],
        buffer: &mut Vec<u32>,
    ) {
        // Align the buffer start and every row for libmpv's SIMD conversions.
        const ALIGNMENT: usize = 64;
        const PIXEL_BYTES: usize = size_of::<u32>();
        let [w, h] = size;
        let row_pixels = (w as usize).next_multiple_of(ALIGNMENT / PIXEL_BYTES);
        let frame_pixels = row_pixels * h as usize;
        buffer.resize(frame_pixels + ALIGNMENT / PIXEL_BYTES - 1, 0);
        let offset = buffer.as_ptr().align_offset(ALIGNMENT);
        let pixels = &mut buffer[offset..offset + frame_pixels];
        let mut stride = row_pixels * PIXEL_BYTES;
        let mut block: c_int = 0;
        let mut params = [
            mpv_render_param {
                type_: MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_SW_FORMAT,
                data: c"rgb0".as_ptr().cast_mut().cast(),
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_SW_STRIDE,
                data: std::ptr::from_mut(&mut stride).cast(),
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_SW_POINTER,
                data: pixels.as_mut_ptr().cast(),
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: std::ptr::from_mut(&mut block).cast(),
            },
            mpv_render_param {
                type_: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];

        unsafe {
            if (api.mpv_render_context_render)(render_ctx, params.as_mut_ptr()) < 0 {
                return;
            }
            let bytes = std::slice::from_raw_parts(pixels.as_ptr().cast(), size_of_val(pixels));
            gl.bind_texture(glow::TEXTURE_2D, texture);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, row_pixels as i32);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(bytes)),
            );
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }
}
