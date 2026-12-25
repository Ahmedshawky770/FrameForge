use frameforge_export_engine::CancelToken;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Delete range in a project
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteRange {
    pub start: f64,
    pub end: f64,
}

impl DeleteRange {
    pub fn new(start: f64, end: f64) -> Self {
        Self { start, end }
    }

    pub fn duration(&self) -> f64 {
        self.end - self.start
    }

    pub fn is_valid(&self) -> bool {
        self.end > self.start && self.start >= 0.0
    }
}

/// Project state for managing delete ranges and project metadata
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ProjectState {
    /// Delete ranges marked for removal during export
    pub delete_ranges: Vec<DeleteRange>,
    /// Path to the currently loaded source file
    pub source_path: Option<String>,
    /// Duration of the loaded media in seconds
    pub duration: f64,
}

impl ProjectState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_delete_range(&mut self, start: f64, end: f64) -> Result<(), String> {
        if end <= start {
            return Err("end must be greater than start".into());
        }
        if start < 0.0 {
            return Err("start must be >= 0".into());
        }
        self.delete_ranges.push(DeleteRange::new(start, end));
        self.sort_and_merge();
        Ok(())
    }

    pub fn add_delete_ranges(&mut self, ranges: Vec<(f64, f64)>) -> Result<(), String> {
        for (start, end) in ranges {
            self.add_delete_range(start, end)?;
        }
        Ok(())
    }

    pub fn remove_delete_range(&mut self, index: usize) -> Result<(), String> {
        if index >= self.delete_ranges.len() {
            return Err("index out of bounds".into());
        }
        self.delete_ranges.remove(index);
        Ok(())
    }

    pub fn clear_delete_ranges(&mut self) {
        self.delete_ranges.clear();
    }

    pub fn get_delete_ranges(&self) -> Vec<(f64, f64)> {
        self.delete_ranges
            .iter()
            .map(|r| (r.start, r.end))
            .collect()
    }

    pub fn sort_and_merge(&mut self) {
        self.delete_ranges.sort_by(|a, b| {
            a.start
                .partial_cmp(&b.start)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut merged: Vec<DeleteRange> = Vec::new();
        for range in self.delete_ranges.drain(..) {
            if let Some(last) = merged.last_mut() {
                if range.start <= last.end {
                    last.end = last.end.max(range.end);
                    continue;
                }
            }
            merged.push(range);
        }
        self.delete_ranges = merged;
    }

    pub fn total_deleted_duration(&self) -> f64 {
        self.delete_ranges.iter().map(|r| r.duration()).sum()
    }

    pub fn remaining_duration(&self, total_duration: f64) -> f64 {
        total_duration - self.total_deleted_duration()
    }

    pub fn is_valid_for_export(&self, duration: f64) -> Result<(), String> {
        if duration <= 0.0 {
            return Err("duration must be greater than zero".into());
        }
        if self.delete_ranges.is_empty() {
            return Err("no delete ranges to export".into());
        }
        for range in &self.delete_ranges {
            if range.start < 0.0 || range.end > duration {
                return Err("range out of bounds".into());
            }
        }
        Ok(())
    }
}

/// Window XID state for mpv video embedding
#[derive(Debug, Clone, Default)]
pub struct WindowXidState {
    /// XID of the Tauri WebView main window (mpv `wid` fallback).
    xid: Option<u64>,
    /// XID of a dedicated X11 child window sized to #video-surface.
    /// mpv renders into this child window so it cannot cover the whole app.
    child_xid: Option<u64>,
}

impl WindowXidState {
    pub fn set_xid(&mut self, xid: u64) {
        self.xid = Some(xid);
    }
    pub fn get_xid(&self) -> Option<u64> {
        self.xid
    }
    pub fn set_child_xid(&mut self, xid: u64) {
        self.child_xid = Some(xid);
    }
    pub fn get_child_xid(&self) -> Option<u64> {
        self.child_xid
    }
}

/// Wayland detection state
#[derive(Debug, Clone, Default)]
pub struct WaylandState {
    is_wayland: bool,
}

impl WaylandState {
    pub fn set_wayland(&mut self, is_wayland: bool) {
        self.is_wayland = is_wayland;
    }
    pub fn is_wayland(&self) -> bool {
        self.is_wayland
    }
}

/// ---- i18n / locale ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocaleInfo {
    pub current: String,
    pub available: Vec<String>,
    pub direction: String, // "ltr" | "rtl"
}

pub const AVAILABLE_LOCALES: &[&str] = &["en", "ar"];
pub const LOCALE_DIRECTIONS: &[(&str, &str)] = &[("en", "ltr"), ("ar", "rtl")];

pub fn locale_direction(locale: &str) -> &str {
    LOCALE_DIRECTIONS
        .iter()
        .find(|(l, _)| *l == locale)
        .map(|(_, d)| *d)
        .unwrap_or("ltr")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocaleState {
    pub current: String,
}

impl Default for LocaleState {
    fn default() -> Self {
        Self {
            current: "en".to_string(),
        }
    }
}

/// ---- Theme ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeInfo {
    pub current: String,   // "light" | "dark" | "system"
    pub effective: String, // "light" | "dark"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeState {
    pub current: String,
}

impl Default for ThemeState {
    fn default() -> Self {
        Self {
            current: "system".to_string(),
        }
    }
}

/// ---- Scrubbing (precision frame-accurate preview) ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrubFrameResult {
    pub data_url: String, // data:image/rgba;base64,...
    pub width: u32,
    pub height: u32,
    pub pts_seconds: f64,
    pub latency_ms: u64,
}

/// Latency samples for p50/p95 measurement.
#[derive(Debug, Clone, Default)]
pub struct LatencySamples {
    pub samples: Vec<u64>,
}

impl LatencySamples {
    pub fn record(&mut self, ms: u64) {
        self.samples.push(ms);
        // Keep only last 1000 samples to bound memory.
        if self.samples.len() > 1000 {
            self.samples.drain(..=self.samples.len() - 1001);
        }
    }

    pub fn p50(&self) -> Option<u64> {
        percentile(&self.samples, 50)
    }

    pub fn p95(&self) -> Option<u64> {
        percentile(&self.samples, 95)
    }
}

pub fn percentile(samples: &[u64], p: u64) -> Option<u64> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = (p as f64 / 100.0) * (sorted.len() as f64 - 1.0);
    let idx = rank as usize;
    let frac = rank - idx as f64;
    if idx + 1 < sorted.len() {
        Some(sorted[idx] + ((sorted[idx + 1] - sorted[idx]) as f64 * frac) as u64)
    } else {
        Some(sorted[idx])
    }
}

#[derive(Debug, Default)]
pub struct ScrubState {
    pub latency: LatencySamples,
    pub session: Option<frameforge_scrub_engine::ScrubSession>,
}

/// Latest-wins generation counter for scrub operations.
///
/// Deliberately NOT a field of [`ScrubState`]: the generation must be
/// incremented and read without taking the scrub-session mutex. A counter
/// inside that mutex can only change while no scrub is running (the mutex
/// is held for the whole decode), which makes superseded-work detection
/// useless exactly when it matters — and forces async command handlers to
/// block a runtime worker on the mutex just to bump the counter. Living
/// behind its own `Arc<AtomicU64>` lets a new seek supersede queued and
/// in-flight work immediately, with no locking at all.
#[derive(Debug, Default)]
pub struct ScrubGeneration {
    counter: Arc<AtomicU64>,
}

impl ScrubGeneration {
    /// Allocate the next generation. Returns the NEW counter value, so the
    /// first operation gets generation 1 and `current() == 1` while it is
    /// the latest. (Returning `fetch_add`'s previous value instead would
    /// make every operation compare unequal to the stored counter and be
    /// discarded as stale.)
    pub fn next(&self) -> u64 {
        self.counter.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Current (latest allocated) generation, 0 before any scrub operation.
    pub fn current(&self) -> u64 {
        self.counter.load(Ordering::Relaxed)
    }

    /// Cloneable handle for the blocking scrub task, which must be able to
    /// read the counter without holding the scrub-session mutex.
    pub fn counter_handle(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.counter)
    }
}

/// Best-effort fsync of `path`'s parent directory after an atomic rename,
/// so the directory entry itself is durable (completes the temp+rename
/// pattern used by the JSON stores in `commands::audio_sync` /
/// `commands::locale_theme`). Failures are ignored: some filesystems do
/// not support directory fsync, and durability there degrades to the
/// pre-rename state rather than failing the save.
pub fn sync_parent_dir(path: &std::path::Path) {
    #[cfg(unix)]
    {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            if let Ok(dir) = std::fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Launch arguments handed over from the desktop entry / shell
/// (`--new-project`, `--open-file <path>`, or a positional path). Consumed
/// once by the frontend via `cli_take_pending` during startup.
#[derive(Debug, Default)]
pub struct CliArgsState {
    pub open_path: Option<String>,
    pub new_project: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatencyInfo {
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub count: u32,
}

/// ---- Subtitle management ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackInfoResponse {
    pub index: u32,
    pub kind: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub selected: bool,
}

/// ---- Project management ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompatibilityInfo {
    pub lossless_possible: bool,
    pub reasons: Vec<String>,
    pub alternative: String,
}

/// ---- Export progress / cancellation ----
///
/// Shared between the `project_export` command (runs ffmpeg) and the
/// `project_export_cancel` / `project_export_progress` commands so the
/// frontend can poll progress and abort a long-running export.
#[derive(Debug, Default)]
pub struct ExportState {
    /// 0.0 ..= 1.0 progress of the current export.
    pub progress: AtomicU32,
    /// Cancellation token shared with the export executor.
    pub cancel: CancelToken,
    /// True while an export is running; blocks concurrent export starts
    /// (P1e: prevent double export).
    pub in_flight: bool,
    /// Human-readable description of the encoder the last export actually used
    /// (e.g. `h264_nvenc`, `libx264 (software)`, `copy (lossless stream copy)`).
    /// `None` before the first export or when the export was cancelled.
    pub last_encoder: Option<String>,
}

/// Scope guard that clears `ExportState::in_flight` on drop, ensuring a
/// cancelled or failed export never leaves the state permanently busy.
#[derive(Debug)]
pub struct InFlightGuard {
    state: Arc<Mutex<ExportState>>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut s) = self.state.lock() {
            s.in_flight = false;
        }
    }
}

impl ExportState {
    pub fn reset(&mut self) {
        self.progress.store(0.0f32.to_bits(), Ordering::Relaxed);
        self.cancel = CancelToken::new();
        self.in_flight = false;
        self.last_encoder = None;
    }

    /// Try to start an export: returns an error if one is already in flight,
    /// otherwise marks the state as busy and returns a guard that clears the
    /// flag when it drops.
    ///
    /// Each start also installs a fresh cancellation token and zeroes the
    /// progress counter. `project_export_cancel` cancels the shared token;
    /// without renewal that cancellation would poison every later export
    /// (they clone the same token and observe `is_cancelled()` from the
    /// first frame check). Commands clone the token after calling this, so
    /// a cancel landing between `begin_export` and the clone still aborts
    /// the new export, as intended.
    pub fn begin_export(state: &Arc<Mutex<ExportState>>) -> Result<InFlightGuard, String> {
        let mut s = state.lock().map_err(|e| e.to_string())?;
        if s.in_flight {
            return Err("export already in progress".into());
        }
        s.cancel = CancelToken::new();
        s.progress.store(0.0f32.to_bits(), Ordering::Relaxed);
        s.in_flight = true;
        Ok(InFlightGuard {
            state: Arc::clone(state),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_export_first_succeeds() {
        let state = Arc::new(Mutex::new(ExportState::default()));
        let guard = ExportState::begin_export(&state).expect("first export should start");
        assert!(state.lock().unwrap().in_flight);
        drop(guard);
        assert!(
            !state.lock().unwrap().in_flight,
            "guard clears in_flight on drop"
        );
    }

    #[test]
    fn begin_export_concurrent_rejected() {
        let state = Arc::new(Mutex::new(ExportState::default()));
        let _guard1 = ExportState::begin_export(&state).expect("first export should start");
        let err = ExportState::begin_export(&state)
            .expect_err("second concurrent export should be rejected");
        assert_eq!(err, "export already in progress");
        assert!(state.lock().unwrap().in_flight);
        drop(_guard1);
        assert!(
            !state.lock().unwrap().in_flight,
            "guard clears in_flight on drop"
        );
        // After guard drops, a new export should succeed.
        let _guard2 =
            ExportState::begin_export(&state).expect("export after guard drop should succeed");
        assert!(state.lock().unwrap().in_flight);
    }

    #[test]
    fn begin_export_renews_cancelled_token() {
        let state = Arc::new(Mutex::new(ExportState::default()));
        // Simulate project_export_cancel from a previous export.
        {
            let s = state.lock().unwrap();
            s.cancel.cancel();
            assert!(s.cancel.is_cancelled());
        }
        {
            let mut s = state.lock().unwrap();
            s.progress.store(0.7f32.to_bits(), Ordering::Relaxed);
        }
        let guard = ExportState::begin_export(&state).expect("export should start");
        {
            let s = state.lock().unwrap();
            assert!(
                !s.cancel.is_cancelled(),
                "begin_export must install a fresh cancellation token"
            );
            assert_eq!(
                f32::from_bits(s.progress.load(Ordering::Relaxed)),
                0.0,
                "begin_export must reset progress"
            );
        }
        drop(guard);
        // Cancelling again must not poison the following export either.
        state.lock().unwrap().cancel.cancel();
        let _guard2 = ExportState::begin_export(&state).expect("second export should start");
        assert!(!state.lock().unwrap().cancel.is_cancelled());
    }

    #[test]
    fn scrub_generation_next_returns_new_value() {
        // Pins the latest-wins contract: the value handed to an operation
        // must equal `current()` while it is the newest operation (the
        // previous fetch_add-based code returned the previous value, so
        // every operation self-discarded as stale).
        let gen = ScrubGeneration::default();
        assert_eq!(gen.current(), 0);
        let first = gen.next();
        assert_eq!(first, 1);
        assert_eq!(gen.current(), first);
        let second = gen.next();
        assert_eq!(second, 2);
        assert_ne!(first, gen.current(), "first op must now read as superseded");
    }

    #[test]
    fn reset_clears_in_flight() {
        let mut state = ExportState {
            in_flight: true,
            progress: AtomicU32::new(0.5f32.to_bits()),
            last_encoder: Some("h264_nvenc".into()),
            ..Default::default()
        };
        state.reset();
        assert!(!state.in_flight);
        assert_eq!(f32::from_bits(state.progress.load(Ordering::Relaxed)), 0.0);
        assert!(state.last_encoder.is_none());
    }
}
