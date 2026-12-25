//! mpv-adapter: libmpv playback wrapper (play/pause/seek/speed/volume/tracks/subtitles).
//!
//! Uses the `libmpv` crate (safe binding to libmpv). Video rendering into a
//! Tauri widget uses mpv's `wid` property on X11/XWayland for embedding.

use frameforge_core_types::{FrameForgeError, Result};
use libmpv::{FileState, Mpv, MpvNode};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::Emitter;

/// Handle to a libmpv player instance.
///
/// Field order matters for C1: `event_ctx` is declared before `inner`, so
/// when `Drop` finishes (after joining the event thread) fields drop in
/// declaration order — the event context (which borrows the `Mpv` handle)
/// is released before `inner` itself is dropped.
pub struct MpvPlayer {
    // Held (never read directly) for drop order: see struct doc. The event
    // thread owns a clone; this field keeps the context alive until Drop
    // has joined that thread.
    #[allow(dead_code)]
    event_ctx: Arc<std::sync::Mutex<Option<libmpv::events::EventContext<'static>>>>,
    event_thread: Option<std::thread::JoinHandle<()>>,
    event_stop: Arc<AtomicBool>,
    inner: Mpv,
    /// Window ID for X11 embedding (set via set_wid before load)
    wid: Option<u64>,
    /// Last error message for diagnostics
    last_error: Arc<std::sync::Mutex<String>>,
    /// Last loaded media path (for windowed playback)
    current_path: Option<String>,
    /// Tauri app handle for emitting events
    app_handle: Arc<std::sync::Mutex<Option<tauri::AppHandle>>>,
    /// Whether a preview window sequence is active
    window_active: Arc<AtomicBool>,
    /// Generation counter for stale event filtering
    window_generation: Arc<std::sync::Mutex<u64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackInfo {
    /// Positional index into mpv's `track-list` array. This is what
    /// `select_track` passes to `track-list/{index}/selected`, which mpv
    /// treats positionally — the frontend round-trips this value back to
    /// select a track, so it must never hold the raw mpv track `id`.
    pub index: u32,
    /// Real mpv track id (`track-list/{n}/id`), kept for diagnostics.
    /// `#[serde(default)]` keeps pre-field JSON deserializable (id = 0).
    #[serde(default)]
    pub id: u32,
    pub kind: String, // "video", "audio", "subtitle"
    pub title: Option<String>,
    pub lang: Option<String>,
    pub selected: bool,
}

/// Log a failed mpv call instead of swallowing it. Transport/control
/// methods return `()` (their signatures are frozen), so `eprintln!` with
/// the `mpv-adapter:` prefix is the observable channel (this crate has no
/// `log` dependency; subtitle/delay APIs already propagate errors).
fn log_mpv_failure<E: std::fmt::Display>(what: &str, result: std::result::Result<(), E>) {
    if let Err(e) = result {
        eprintln!("mpv-adapter: {what} failed: {e}");
    }
}

impl MpvPlayer {
    pub fn new() -> Result<Self> {
        // `Mpv::new()` internally calls mpv_create + mpv_initialize; a null /
        // failed handle surfaces here as Err and MUST abort construction
        // (C1: never silently discard create failure). The option sets below
        // are nonessential tunables and stay best-effort (`let _ =`).
        let inner = Mpv::new().map_err(|e| {
            FrameForgeError::HwNotAvailable(format!("libmpv::Mpv::new failed: {e}"))
        })?;

        // Disable hardware decode by default to avoid black screen issues
        // User can enable via set_hwdec if needed
        let _ = inner.set_property("hwdec", "no");

        // Enable subtitle rendering via libass (Arabic shaping + RTL support)
        let _ = inner.set_property("sub-auto", "all");
        let _ = inner.set_property("sub-codepage", "utf8");

        // Use gpu (OpenGL/Vulkan) for video output - most reliable on modern Linux
        // Will be switched to gpu with x11 context when wid is provided via set_wid()
        let _ = inner.set_property("vo", "gpu");
        let _ = inner.set_property("gpu-context", "auto");

        // Audio output - try pipewire, then pulse, then alsa, then auto
        let _ = inner.set_property("ao", "pipewire,pulse,alsa,auto");

        // Keep mpv diagnostics but suppress noisy ffmpeg decoder warnings
        let _ = inner.set_property("msg-level", "all=warn,ffmpeg=fatal");

        // Ensure mpv doesn't create its own window when we want embedding
        let _ = inner.set_property("fullscreen", "no");
        let _ = inner.set_property("keep-open", "yes");
        let _ = inner.set_property("border", "no");
        let _ = inner.set_property("ontop", "no");
        let _ = inner.set_property("force-window", "no");
        let _ = inner.set_property("keep-aspect", "yes");
        let _ = inner.set_property("panscan", "0.0");
        let _ = inner.set_property("video-aspect", "");

        // Keep cursor visible
        let _ = inner.set_property("cursor-autohide", "no");
        // Disable all default mpv key bindings
        let _ = inner.set_property("input-default-bindings", "no");
        // Don't hide cursor
        let _ = inner.set_property("input-cursor", "no");
        // Bind ESC to "ignore" so mpv doesn't toggle fullscreen on ESC
        let _ = inner.command("add-key-binding", &["ESC", "ignore"]);
        // Prevent mpv from capturing terminal input
        let _ = inner.set_property("input-terminal", "no");

        // Event context for EndFile events (windowed playback).
        //
        // The context borrows `inner`, hence the transmute to 'static. This
        // is sound only because of C1's lifetime discipline: the event
        // thread is joined in Drop BEFORE any field drops, and `event_ctx`
        // (declared before `inner`) drops before `inner`. No thread touches
        // the context after the join, and the context is gone before the
        // handle it borrows from.
        let event_ctx_inner = inner.create_event_context();
        let _ = event_ctx_inner.enable_event(libmpv::events::mpv_event_id::EndFile);
        // Observe live playback properties so the frontend can render from
        // "player://property" events instead of polling player_state at
        // 2 Hz. Best-effort like the other option sets: EndFile handling
        // above does not depend on these succeeding.
        let _ = event_ctx_inner.observe_property("time-pos", libmpv::Format::Double, 1001);
        let _ = event_ctx_inner.observe_property("pause", libmpv::Format::Flag, 1002);
        let _ = event_ctx_inner.observe_property("duration", libmpv::Format::Double, 1003);
        let event_ctx_inner = unsafe {
            std::mem::transmute::<
                libmpv::events::EventContext<'_>,
                libmpv::events::EventContext<'static>,
            >(event_ctx_inner)
        };
        let event_ctx = Arc::new(std::sync::Mutex::new(Some(event_ctx_inner)));
        let event_stop = Arc::new(AtomicBool::new(false));
        let app_handle: Arc<std::sync::Mutex<Option<tauri::AppHandle>>> =
            Arc::new(std::sync::Mutex::new(None));
        let window_active = Arc::new(AtomicBool::new(false));
        let window_generation = Arc::new(std::sync::Mutex::new(0u64));

        // Background thread: emit Tauri event on EndFile (eof) when a window is active.
        // C1: the loop checks `event_stop` every iteration and the JoinHandle
        // is stored so Drop can stop + join it. wait_event times out after
        // 0.5s while holding the ctx lock, so the join completes promptly.
        let ctx_t = event_ctx.clone();
        let stop_t = event_stop.clone();
        let active_t = window_active.clone();
        let gen_t = window_generation.clone();
        let app_t = app_handle.clone();
        let event_thread = std::thread::spawn(move || {
            use std::sync::atomic::Ordering;
            use std::time::{Duration, Instant};
            // time-pos property changes fire per frame; coalesce emits to
            // at most 10/s (still 5x fresher than the old 500 ms poll).
            let mut last_timepos_emit = Instant::now() - Duration::from_secs(1);
            loop {
                if stop_t.load(Ordering::SeqCst) {
                    break;
                }
                let mut guard = ctx_t
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let ev = match guard.as_mut() {
                    Some(e) => e,
                    None => {
                        drop(guard);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        continue;
                    }
                };
                let stop_after_wait = stop_t.load(Ordering::SeqCst);
                match ev.wait_event(0.5) {
                    Some(Ok(libmpv::events::Event::PropertyChange { name, change, .. })) => {
                        let name = name.to_string();
                        let value = match &change {
                            libmpv::events::PropertyData::Double(v) => serde_json::json!(*v),
                            libmpv::events::PropertyData::Flag(b) => serde_json::json!(*b),
                            _ => serde_json::Value::Null,
                        };
                        drop(guard);
                        if name == "time-pos" {
                            let now = Instant::now();
                            if now.duration_since(last_timepos_emit) < Duration::from_millis(100) {
                                // Coalesced: the next change emits again.
                            } else {
                                last_timepos_emit = now;
                                if let Some(app) =
                                    app_t.lock().unwrap_or_else(|p| p.into_inner()).clone()
                                {
                                    let _ = app.emit(
                                        "player://property",
                                        serde_json::json!({ "name": name, "value": value }),
                                    );
                                }
                            }
                        } else if let Some(app) =
                            app_t.lock().unwrap_or_else(|p| p.into_inner()).clone()
                        {
                            let _ = app.emit(
                                "player://property",
                                serde_json::json!({ "name": name, "value": value }),
                            );
                        }
                    }
                    Some(Ok(libmpv::events::Event::EndFile(reason))) => {
                        drop(guard);
                        if reason == 0 && active_t.load(Ordering::SeqCst) {
                            active_t.store(false, Ordering::SeqCst);
                            let g = *gen_t.lock().unwrap_or_else(|p| p.into_inner());
                            if let Some(app) =
                                app_t.lock().unwrap_or_else(|p| p.into_inner()).clone()
                            {
                                let _ = app.emit("preview-window-ended", g);
                            }
                        }
                    }
                    _ => {
                        drop(guard);
                    }
                }
                if stop_after_wait || stop_t.load(Ordering::SeqCst) {
                    break;
                }
            }
        });

        Ok(Self {
            event_ctx,
            event_thread: Some(event_thread),
            event_stop,
            inner,
            wid: None,
            last_error: Arc::new(std::sync::Mutex::new(String::new())),
            current_path: None,
            app_handle,
            window_active,
            window_generation,
        })
    }

    /// Convert a path to a string that mpv can handle, including non-ASCII paths
    /// mpv accepts UTF-8 paths natively, so we just return the path as-is.
    /// Non-UTF8 paths are an explicit error instead of a lossy mangle that
    /// silently loads the wrong (or a nonexistent) file (M9).
    fn path_to_mpv_string(path: &Path) -> Result<String> {
        path.to_str()
            .map(|s| s.to_string())
            .ok_or_else(|| FrameForgeError::Probe(format!("non-UTF8 path: {path:?}")))
    }

    /// Currently loaded media path (as passed to `load`), if any.
    pub fn current_path(&self) -> Option<&str> {
        self.current_path.as_deref()
    }

    /// Load a media file. If `wid` was set via `set_wid`, mpv will embed
    /// into that X11 window. Otherwise, mpv creates its own window.
    pub fn load(&mut self, path: &Path) -> Result<()> {
        let path_str = Self::path_to_mpv_string(path)?;

        // Clear previous error
        if let Ok(mut err) = self.last_error.lock() {
            err.clear();
        }

        // Ensure mpv is not fullscreen before loading
        log_mpv_failure(
            "set fullscreen=no before load",
            self.inner.set_property("fullscreen", "no"),
        );

        // Load with proper error handling
        let result = self
            .inner
            .playlist_load_files(&[(path_str.as_str(), FileState::Replace, None)])
            .map_err(|e| {
                let err_msg = format!("mpv loadfile failed: {e}");
                if let Ok(mut err) = self.last_error.lock() {
                    *err = err_msg.clone();
                }
                FrameForgeError::Probe(err_msg)
            });

        if result.is_ok() {
            // Verify video/audio tracks are loaded - poll with timeout since
            // loading is async. Check BEFORE sleeping (the common case is
            // ready almost immediately and must not pay a fixed 100ms), and
            // allow up to 10 seconds: local SSDs expose tracks in well under
            // a second, but cold HDD spin-up, network shares, and FUSE
            // mounts can need several seconds before mpv's demuxer reports
            // track-list — a hard failure at 5s false-rejected those loads.
            let mut tracks_loaded = false;
            for attempt in 0..100 {
                if let Ok(tracks) = self.get_tracks() {
                    let has_video = tracks.iter().any(|t| t.kind == "video");
                    let has_audio = tracks.iter().any(|t| t.kind == "audio");
                    if has_video || has_audio {
                        tracks_loaded = true;
                        break;
                    }
                }
                if attempt < 99 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }

            if !tracks_loaded {
                // No playable tracks after the poll: the file failed to
                // load (corrupt/unsupported). Propagate Err so the caller
                // (plugin `player_load_inner` via `?`, then the Tauri
                // command) surfaces a load failure instead of an empty
                // "successful" player. `current_path` is only recorded
                // once tracks are confirmed, so it stays unset here.
                let err_msg = "No video or audio tracks found in file after timeout - file may be corrupt, unsupported format, or failed to load".to_string();
                if let Ok(mut err) = self.last_error.lock() {
                    *err = err_msg.clone();
                }
                return Err(FrameForgeError::Probe(err_msg));
            }

            self.current_path = Some(path_str.clone());
            log_mpv_failure(
                "set keep-aspect after load",
                self.inner.set_property("keep-aspect", "yes"),
            );
            log_mpv_failure(
                "set panscan after load",
                self.inner.set_property("panscan", "0.0"),
            );
        }

        result
    }

    /// Get the last error message
    pub fn last_error(&self) -> String {
        self.last_error
            .lock()
            .map(|e| e.clone())
            .unwrap_or_default()
    }

    /// Enable/disable hardware decoding
    pub fn set_hwdec(&mut self, mode: &str) -> Result<()> {
        self.inner
            .set_property("hwdec", mode)
            .map_err(|e| FrameForgeError::Probe(format!("set hwdec failed: {e}")))
    }

    /// Set video output driver
    pub fn set_vo(&mut self, vo: &str) -> Result<()> {
        self.inner
            .set_property("vo", vo)
            .map_err(|e| FrameForgeError::Probe(format!("set vo failed: {e}")))
    }

    /// Get current video output driver
    pub fn get_vo(&self) -> Option<String> {
        self.inner.get_property("vo").ok()
    }

    /// Get current hardware decoding mode
    pub fn get_hwdec(&self) -> Option<String> {
        self.inner.get_property("hwdec").ok()
    }

    pub fn play_pause(&mut self) -> Result<()> {
        let paused: bool = self
            .inner
            .get_property("pause")
            .map_err(|e| FrameForgeError::Probe(format!("get pause failed: {e}")))?;
        self.inner
            .set_property("pause", !paused)
            .map_err(|e| FrameForgeError::Probe(format!("set pause failed: {e}")))
    }

    /// Seek to absolute position (in seconds)
    pub fn seek_absolute(&mut self, seconds: f64) -> Result<()> {
        if !seconds.is_finite() {
            return Err(FrameForgeError::Probe(format!(
                "seek_absolute ignored non-finite position {seconds}"
            )));
        }
        self.inner
            .seek_absolute(seconds)
            .map_err(|e| FrameForgeError::Probe(format!("seek_absolute failed: {e}")))
    }

    pub fn set_speed(&mut self, f: f64) -> Result<()> {
        // M9: ignore non-finite, clamp to a sane positive range.
        if !f.is_finite() {
            return Err(FrameForgeError::Probe(format!(
                "set_speed ignored non-finite rate {f}"
            )));
        }
        self.inner
            .set_property("speed", f.clamp(0.01, 100.0))
            .map_err(|e| FrameForgeError::Probe(format!("set speed failed: {e}")))
    }

    pub fn set_volume(&mut self, f: f64) -> Result<()> {
        // M9: input is 0.0..=1.0; ignore non-finite, clamp to range.
        // mpv volume is 0-100.
        if !f.is_finite() {
            return Err(FrameForgeError::Probe(format!(
                "set_volume ignored non-finite volume {f}"
            )));
        }
        self.inner
            .set_property("volume", f.clamp(0.0, 1.0) * 100.0)
            .map_err(|e| FrameForgeError::Probe(format!("set volume failed: {e}")))
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.inner
            .set_property("mute", muted)
            .map_err(|e| FrameForgeError::Probe(format!("set mute failed: {e}")))
    }

    pub fn step_frame(&mut self) -> Result<()> {
        self.inner
            .command("frame-step", &[])
            .map_err(|e| FrameForgeError::Probe(format!("command frame-step failed: {e}")))
    }

    pub fn toggle_fullscreen(&mut self) -> Result<()> {
        let fs: bool = self
            .inner
            .get_property("fullscreen")
            .map_err(|e| FrameForgeError::Probe(format!("get fullscreen failed: {e}")))?;
        self.inner
            .set_property("fullscreen", !fs)
            .map_err(|e| FrameForgeError::Probe(format!("set fullscreen failed: {e}")))
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<()> {
        self.inner
            .set_property("fullscreen", fullscreen)
            .map_err(|e| FrameForgeError::Probe(format!("set fullscreen failed: {e}")))
    }

    /// Load an external subtitle file (e.g. .srt, .ass) for the current media.
    /// libass handles Arabic shaping + RTL rendering automatically.
    pub fn load_subtitle(&mut self, path: &Path) -> Result<()> {
        let path_str = Self::path_to_mpv_string(path)?;
        self.inner
            .command("sub-add", &[&path_str])
            .map_err(|e| FrameForgeError::Probe(format!("subtitle load failed: {e}")))?;
        Ok(())
    }

    /// Get all available tracks (video, audio, subtitle) with selection status.
    pub fn get_tracks(&self) -> Result<Vec<TrackInfo>> {
        // M9: propagate instead of masquerading failure as "no tracks".
        let node: MpvNode = self
            .inner
            .get_property("track-list")
            .map_err(|e| FrameForgeError::Probe(format!("get track-list failed: {e}")))?;
        let mut tracks = Vec::new();
        if let Some(arr) = node.to_array() {
            // `index` is the POSITIONAL position in track-list (what
            // `track-list/{index}/selected` expects); the mpv track `id`
            // is stored separately in `id`. Enumerating the array (rather
            // than counting pushed entries) keeps positions correct even
            // if an entry were not a map.
            for (position, entry) in arr.into_iter().enumerate() {
                if let Some(map) = entry.to_map() {
                    let mut id: u32 = 0;
                    let mut kind = "unknown".to_string();
                    let mut title: Option<String> = None;
                    let mut lang: Option<String> = None;
                    let mut selected = false;
                    for (key, val) in map {
                        match key {
                            "type" => kind = val.to_str().unwrap_or("unknown").to_string(),
                            "title" => title = val.to_str().map(|s| s.to_string()),
                            "lang" => lang = val.to_str().map(|s| s.to_string()),
                            "selected" => selected = val.to_bool().unwrap_or(false),
                            "id" => id = val.to_i64().unwrap_or(0).max(0) as u32,
                            _ => {}
                        }
                    }
                    tracks.push(TrackInfo {
                        index: position as u32,
                        id,
                        kind,
                        title,
                        lang,
                        selected,
                    });
                }
            }
        }
        Ok(tracks)
    }

    /// Select/deselect a track by index. Set `selected=false` to disable.
    pub fn select_track(&mut self, index: u32, selected: bool) -> Result<()> {
        let prop = format!("track-list/{}/selected", index);
        self.inner
            .set_property(&prop, selected)
            .map_err(|e| FrameForgeError::Probe(format!("track select failed: {e}")))?;
        Ok(())
    }

    /// Select a subtitle track by index.
    pub fn select_subtitle_track(&mut self, index: u32) -> Result<()> {
        self.select_track(index, true)
    }

    /// Disable all subtitle tracks.
    pub fn disable_subtitles(&mut self) -> Result<()> {
        let tracks = self.get_tracks()?;
        for track in tracks.iter() {
            if track.kind == "subtitle" {
                self.select_track(track.index, false)?;
            }
        }
        Ok(())
    }

    /// Set subtitle visibility (show/hide without changing track selection).
    pub fn set_subtitle_visibility(&mut self, visible: bool) -> Result<()> {
        self.inner
            .set_property("sub-visibility", visible)
            .map_err(|e| FrameForgeError::Probe(format!("subtitle visibility failed: {e}")))?;
        Ok(())
    }

    /// Set subtitle delay in seconds (positive = delay, negative = advance).
    pub fn set_subtitle_delay(&mut self, seconds: f64) -> Result<()> {
        if !seconds.is_finite() {
            return Err(FrameForgeError::Probe(format!(
                "subtitle delay must be finite: {seconds}"
            )));
        }
        self.inner
            .set_property("sub-delay", seconds)
            .map_err(|e| FrameForgeError::Probe(format!("subtitle delay failed: {e}")))?;
        Ok(())
    }

    /// Set A/V sync offset via mpv's `audio-delay` property (seconds).
    ///
    /// Per the mpv manual: **positive values delay the audio** (it is heard
    /// later), **negative values delay the video** (audio is heard earlier).
    /// This is the correct lever for a file whose audio leads the picture:
    /// a positive value pushes the audio back to match the video.
    ///
    /// Playback-only: this does not modify the source file.
    pub fn set_audio_delay(&mut self, seconds: f64) -> Result<()> {
        if !seconds.is_finite() {
            return Err(FrameForgeError::Probe(format!(
                "audio delay must be finite: {seconds}"
            )));
        }
        self.inner
            .set_property("audio-delay", seconds)
            .map_err(|e| FrameForgeError::Probe(format!("audio delay failed: {e}")))?;
        Ok(())
    }

    /// Get the current A/V sync offset (mpv `audio-delay`) in seconds.
    pub fn get_audio_delay(&self) -> Option<f64> {
        self.inner.get_property("audio-delay").ok()
    }

    /// Set the X11 window ID that mpv should render into (wid).
    /// Must be called before `load` to embed video in a specific window.
    pub fn set_wid(&mut self, wid: u64) -> Result<()> {
        self.wid = Some(wid);
        // Switch to gpu with x11 context for window embedding
        self.inner
            .set_property("vo", "gpu")
            .map_err(|e| FrameForgeError::Probe(format!("set vo (set_wid) failed: {e}")))?;
        self.inner
            .set_property("wid", wid as i64)
            .map_err(|e| FrameForgeError::Probe(format!("set wid failed: {e}")))?;
        // Best-effort embedding settings: `vo`/`wid` above are the load-
        // bearing properties (without them there is nowhere to render),
        // so they propagate. The rest only tune the embedding; failing
        // the whole load because e.g. a build lacks the x11egl gpu-context
        // would be strictly worse than degrading (mpv then picks a default
        // context, often still functional), so these log instead.
        log_mpv_failure(
            "set gpu-context=x11egl (set_wid)",
            self.inner.set_property("gpu-context", "x11egl"),
        );
        // Ensure bindings stay disabled
        log_mpv_failure(
            "set input-default-bindings (set_wid)",
            self.inner.set_property("input-default-bindings", "no"),
        );
        // Disable force-window since we're embedding
        log_mpv_failure(
            "set force-window=no (set_wid)",
            self.inner.set_property("force-window", "no"),
        );
        // Ensure no fullscreen when embedding
        log_mpv_failure(
            "set fullscreen=no (set_wid)",
            self.inner.set_property("fullscreen", "no"),
        );
        Ok(())
    }

    /// Configure mpv for Wayland native window (separate from Tauri WebView).
    /// Uses gpu-next with wayland context and forces mpv to create its own window.
    pub fn set_wayland_mode(&mut self) -> Result<()> {
        self.wid = None;
        // Use gpu-next (modern VO) with wayland backend
        self.inner.set_property("vo", "gpu-next").map_err(|e| {
            FrameForgeError::Probe(format!("set vo=gpu-next (wayland) failed: {e}"))
        })?;
        self.inner
            .set_property("gpu-context", "wayland")
            .map_err(|e| FrameForgeError::Probe(format!("set gpu-context=wayland failed: {e}")))?;
        // Force mpv to create its own Wayland window
        self.inner
            .set_property("force-window", "yes")
            .map_err(|e| {
                FrameForgeError::Probe(format!("set force-window=yes (wayland) failed: {e}"))
            })?;
        // No wid property on Wayland - mpv manages its own window
        Ok(())
    }

    pub fn time_position(&self) -> Option<f64> {
        self.inner.get_property("time-pos").ok()
    }

    pub fn duration(&self) -> Option<f64> {
        self.inner.get_property("duration").ok()
    }

    pub fn paused(&self) -> bool {
        self.inner.get_property("pause").unwrap_or(true)
    }

    /// Get current volume (0.0 - 1.0)
    pub fn volume(&self) -> Option<f64> {
        self.inner
            .get_property::<f64>("volume")
            .ok()
            .map(|v| v / 100.0)
    }

    /// Get current playback speed
    pub fn speed(&self) -> Option<f64> {
        self.inner.get_property("speed").ok()
    }

    /// Execute an mpv command
    pub fn command(&mut self, name: &str, args: &[&str]) -> Result<()> {
        self.inner
            .command(name, args)
            .map_err(|e| FrameForgeError::Probe(format!("mpv command {} failed: {}", name, e)))
    }

    /// Set an mpv property
    pub fn set_property<T>(&mut self, name: &str, value: T) -> Result<()>
    where
        T: libmpv::SetData,
    {
        self.inner
            .set_property(name, value)
            .map_err(|e| FrameForgeError::Probe(format!("Failed to set property {}: {}", name, e)))
    }

    /// Generic property getter for any mpv property
    pub fn get_property<T>(&self, name: &str) -> Result<T>
    where
        T: libmpv::GetData,
    {
        self.inner
            .get_property(name)
            .map_err(|e| FrameForgeError::Probe(format!("Failed to get property {}: {}", name, e)))
    }

    /// Set the Tauri app handle for event emission.
    pub fn set_app_handle(&mut self, app: tauri::AppHandle) {
        if let Ok(mut h) = self.app_handle.lock() {
            *h = Some(app);
        }
    }

    /// Play a single time window [start, end] from the loaded media.
    /// mpv stops at `end` (EOF) and emits EndFile; the background thread
    /// then emits "preview-window-ended" with the returned generation.
    pub fn play_window(&mut self, start: f64, end: f64) -> Result<u64> {
        use std::sync::atomic::Ordering;
        let path = self
            .current_path
            .clone()
            .ok_or_else(|| FrameForgeError::Probe("no media loaded".to_string()))?;
        let opts = format!("start={},end={}", start, end);
        // Load first: only mutate window state once loadfile has actually
        // succeeded, so a failed load cannot leave a stale `window_active`
        // flag / generation that a later EndFile would misattribute.
        self.inner
            .command("loadfile", &[&path, "replace", &opts])
            .map_err(|e| FrameForgeError::Probe(format!("loadfile window failed: {e}")))?;
        let mut gen = self
            .window_generation
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *gen += 1;
        let g = *gen;
        drop(gen);
        self.window_active.store(true, Ordering::SeqCst);
        log_mpv_failure(
            "set pause=false (play_window)",
            self.inner.set_property("pause", false),
        );
        Ok(g)
    }

    /// Cancel any active preview window.
    pub fn clear_window(&mut self) {
        use std::sync::atomic::Ordering;
        self.window_active.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.window_generation.lock() {
            *g += 1;
        }
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        // C1 order is load-bearing: (1) signal the event thread to stop,
        // (2) join it — the thread borrows `inner` via the event context,
        // (3) only then may fields drop. Field declaration order drops
        // `event_ctx` before `inner`, and Drop::drop runs before all field
        // drops, so the borrowed handle outlives every thread access.
        self.event_stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.event_thread.take() {
            let _ = handle.join();
        }
        let _ = self.inner.command("stop", &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Instantiating MpvPlayer would make the suite depend on libmpv/display
    // availability, so these tests cover the pure logic that carries the
    // track-id-vs-position contract instead.

    #[test]
    fn track_info_serde_round_trip_preserves_position_and_id() {
        let track = TrackInfo {
            index: 2,
            id: 7,
            kind: "subtitle".to_string(),
            title: Some("Arabic".to_string()),
            lang: Some("ar".to_string()),
            selected: true,
        };
        let json = serde_json::to_string(&track).expect("serialize TrackInfo");
        // `index` (positional, round-tripped by the frontend to select)
        // must stay distinct from the real mpv `id`.
        assert!(json.contains("\"index\":2"), "json: {json}");
        assert!(json.contains("\"id\":7"), "json: {json}");
        let back: TrackInfo = serde_json::from_str(&json).expect("deserialize TrackInfo");
        assert_eq!(back.index, 2);
        assert_eq!(back.id, 7);
        assert_eq!(back.kind, "subtitle");
        assert_eq!(back.title.as_deref(), Some("Arabic"));
        assert!(back.selected);
    }

    #[test]
    fn track_info_deserializes_legacy_json_without_id() {
        let legacy = r#"{"index":1,"kind":"audio","title":null,"lang":null,"selected":false}"#;
        let track: TrackInfo = serde_json::from_str(legacy).expect("legacy TrackInfo parses");
        assert_eq!(track.index, 1);
        assert_eq!(track.id, 0, "missing id defaults to 0 for back-compat");
    }

    #[test]
    fn probe_error_display_contains_context() {
        let e = FrameForgeError::Probe("load failed for x".to_string());
        assert!(
            e.to_string().contains("load failed for x"),
            "display lost context: {e}"
        );
    }
}
