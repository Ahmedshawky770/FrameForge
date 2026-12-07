//! A/V sync (audio-delay) commands and per-file persistence.
//!
//! Playback-only: the source file is never modified. The manual control is the
//! primary mechanism; `media_detect_av_offset` only *suggests* a starting value
//! and is never applied automatically (mpv already applies container start
//! offsets, so auto-applying would double-correct in-sync files).
//!
//! Persistence stores a per-file **global** offset plus a list of per-range
//! *additional* offsets. The effective live value (`global + active_range`) is
//! computed in the frontend and applied via `player_set_audio_delay`.

use frameforge_mpv_adapter::MpvPlayer;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{command, AppHandle, Manager, State};

/// Identity of a media file for per-file persistence: path + size + mtime.
/// A changed file (new size or mtime) gets a fresh key so a stale offset is
/// never applied to a different file that shares the same path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSignature {
    pub size: u64,
    pub mtime_nanos: u64,
}

/// A per-range additional audio-delay (seconds). Applied only while the playhead
/// is within `[start, end)`. The offset adds on top of the file's global value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRegion {
    pub start: f64,
    pub end: f64,
    pub offset: f64,
}

/// Per-file sync state: a global offset plus non-overlapping range offsets.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileSync {
    /// Global audio-delay applied to the whole file (seconds; + = audio later).
    pub global: f64,
    /// Additional per-range offsets; must not overlap. Adds on top of `global`.
    pub ranges: Vec<SyncRegion>,
}

/// Persistent store of per-file sync state keyed by `path|size|mtime`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SyncStore {
    entries: HashMap<String, FileSync>,
}

fn store_path(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    dir.join("audio_sync.json")
}

fn load_store(app: &AppHandle) -> SyncStore {
    std::fs::read_to_string(store_path(app))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_store(app: &AppHandle, store: &SyncStore) {
    let path = store_path(app);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(store) {
        let _ = std::fs::write(path, json);
    }
}

fn signature(path: &str) -> Option<FileSignature> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    Some(FileSignature {
        size: meta.len(),
        mtime_nanos,
    })
}

fn key(path: &str, sig: &FileSignature) -> String {
    format!("{}|{}|{}", path, sig.size, sig.mtime_nanos)
}

/// Return the file's identity (size + mtime) so a changed file is treated as new.
#[command]
pub async fn media_file_signature(path: String) -> Option<FileSignature> {
    signature(&path)
}

/// Load the saved sync state (global offset + range offsets) for a file.
/// Returns a default (zero) state when nothing is saved.
#[command]
pub async fn audio_sync_get(app: AppHandle, path: String) -> FileSync {
    let Some(sig) = signature(&path) else {
        return FileSync::default();
    };
    load_store(&app)
        .entries
        .get(&key(&path, &sig))
        .cloned()
        .unwrap_or_default()
}

/// Persist the sync state (global offset + range offsets) for a file.
#[command]
pub async fn audio_sync_set(
    app: AppHandle,
    path: String,
    global: f64,
    ranges: Vec<SyncRegion>,
) -> Result<(), String> {
    let sig = signature(&path).ok_or_else(|| format!("cannot stat file: {path}"))?;
    let mut store = load_store(&app);
    store.entries.insert(
        key(&path, &sig),
        FileSync {
            global,
            ranges,
        },
    );
    save_store(&app, &store);
    Ok(())
}

/// Apply an A/V sync offset to the live player (mpv `audio-delay`, seconds).
/// Positive = audio later (use when the audio leads the picture).
#[command]
pub async fn player_set_audio_delay(
    handle: State<'_, Arc<Mutex<MpvPlayer>>>,
    seconds: f64,
) -> Result<(), String> {
    let mut p = handle.lock().map_err(|e| e.to_string())?;
    frameforge_tauri_plugin_player::player_set_audio_delay_inner(&mut p, seconds);
    Ok(())
}

/// Get the live player's current A/V sync offset (seconds).
#[command]
pub async fn player_get_audio_delay(
    handle: State<'_, Arc<Mutex<MpvPlayer>>>,
) -> Result<Option<f64>, String> {
    let p = handle.lock().map_err(|e| e.to_string())?;
    Ok(frameforge_tauri_plugin_player::player_get_audio_delay_inner(&p))
}

/// Suggest an A/V sync offset (seconds) from the container's stream start
/// times. HINT only: never apply silently — mpv already applies container start
/// offsets, so this can double-correct an in-sync file. The returned value is
/// negated so it can be used directly as an `audio-delay` suggestion
/// (positive = delay audio = correct when audio leads).
#[command]
pub async fn media_detect_av_offset(path: String) -> Option<f64> {
    frameforge_media_probe::detect_av_offset(std::path::Path::new(&path))
        .map(|audio_minus_video| -audio_minus_video)
}

use std::sync::Arc;