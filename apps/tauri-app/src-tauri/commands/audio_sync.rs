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

use crate::state::sync_parent_dir;
use frameforge_mpv_adapter::MpvPlayer;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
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

/// Static mutex to serialize all audio_sync store writes.
static STORE_MUTEX: Mutex<()> = Mutex::new(());

/// Tracks whether we've already backed up a corrupt file in this process
/// to avoid repeated backup attempts.
static CORRUPT_BACKED_UP: AtomicBool = AtomicBool::new(false);

fn store_path(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    dir.join("audio_sync.json")
}

fn load_store(app: &AppHandle) -> SyncStore {
    let path = store_path(app);
    // Distinguish "no file yet" from "file exists but is corrupt": only the
    // latter consumes the backup-once flag and renames the file aside.
    // Treating a missing file (first run) as corruption would burn the
    // one-time backup and leave a later real corruption unbacked-up.
    match std::fs::read_to_string(&path) {
        Ok(contents) => match serde_json::from_str(&contents) {
            Ok(store) => store,
            Err(_) => {
                if !CORRUPT_BACKED_UP.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    let corrupt_path = path.with_extension("json.corrupt");
                    let _ = std::fs::rename(&path, &corrupt_path);
                }
                SyncStore::default()
            }
        },
        Err(_) => SyncStore::default(),
    }
}

/// Persist `store` to `path`, creating parent directories as needed.
/// Uses atomic write: write to temp file, then rename over target.
/// Every failure (directory creation, serialization, write, rename) is returned
/// with context so callers can surface it instead of reporting success
/// for a sync offset that was never saved.
fn save_store_to_path(path: &std::path::Path, store: &SyncStore) -> Result<(), String> {
    let _guard = STORE_MUTEX.lock().map_err(|e| e.to_string())?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!(
                "cannot create audio-sync directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let json = serde_json::to_string(store)
        .map_err(|e| format!("cannot serialize audio-sync store: {e}"))?;

    // Atomic write: temp file + fsync + rename (+ directory fsync where
    // supported), so a crash/power loss cannot leave a half-written or
    // zero-length store behind the rename.
    let tmp_path = path.with_extension("json.tmp");
    std::fs::write(&tmp_path, json)
        .map_err(|e| format!("cannot write audio-sync temp file: {e}"))?;
    let tmp_file = std::fs::File::open(&tmp_path)
        .map_err(|e| format!("cannot open audio-sync temp file: {e}"))?;
    tmp_file
        .sync_all()
        .map_err(|e| format!("cannot sync audio-sync temp file: {e}"))?;
    drop(tmp_file);
    std::fs::rename(&tmp_path, path)
        .map_err(|e| format!("cannot rename audio-sync temp file: {e}"))?;
    sync_parent_dir(path);
    Ok(())
}

fn save_store(app: &AppHandle, store: &SyncStore) -> Result<(), String> {
    save_store_to_path(&store_path(app), store)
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

fn validate_sync(global: f64, ranges: &[SyncRegion]) -> Result<(), String> {
    if !global.is_finite() {
        return Err(format!("global audio delay must be finite, got {global}"));
    }
    let mut sorted: Vec<&SyncRegion> = ranges.iter().collect();
    sorted.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for (i, r) in sorted.iter().enumerate() {
        if !r.start.is_finite() || !r.end.is_finite() || !r.offset.is_finite() {
            return Err("sync range bounds and offset must be finite".into());
        }
        if r.start < 0.0 || r.end <= r.start {
            return Err(format!(
                "sync range must satisfy 0 <= start < end, got [{}, {})",
                r.start, r.end
            ));
        }
        if let Some(prev) = sorted.get(i.wrapping_sub(1)).filter(|_| i > 0) {
            if r.start < prev.end {
                return Err(format!(
                    "sync ranges must not overlap: [{}, {}) overlaps [{}, {})",
                    prev.start, prev.end, r.start, r.end
                ));
            }
        }
    }
    Ok(())
}

/// Persist the sync state (global offset + range offsets) for a file.
/// Save failures are propagated: reporting success for an offset that was
/// never written would silently lose the user's A/V correction on restart.
#[command]
pub async fn audio_sync_set(
    app: AppHandle,
    path: String,
    global: f64,
    ranges: Vec<SyncRegion>,
) -> Result<(), String> {
    validate_sync(global, &ranges)?;
    let sig = signature(&path).ok_or_else(|| format!("cannot stat file: {path}"))?;
    let mut store = load_store(&app);
    // Prune stale signatures for the same path (file changed size/mtime):
    // only the current signature's entry is meaningful.
    let stale_prefix = format!("{path}|");
    store.entries.retain(|k, _| !k.starts_with(&stale_prefix));
    store
        .entries
        .insert(key(&path, &sig), FileSync { global, ranges });
    save_store(&app, &store)?;
    Ok(())
}

/// Apply an A/V sync offset to the live player (mpv `audio-delay`, seconds).
/// Positive = audio later (use when the audio leads the picture).
#[command]
pub async fn player_set_audio_delay(
    handle: State<'_, Arc<Mutex<MpvPlayer>>>,
    seconds: f64,
) -> Result<(), String> {
    if !seconds.is_finite() {
        return Err(format!("audio delay must be finite, got {seconds}"));
    }
    let mut p = handle.lock().map_err(|e| e.to_string())?;
    frameforge_tauri_plugin_player::player_set_audio_delay_inner(&mut p, seconds)
        .map_err(|e| format!("failed to apply audio delay: {e}"))?;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("frameforge_audiosync_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_store_to_path_writes_serialized_store() {
        let dir = temp_store_dir("ok");
        let path = dir.join("nested").join("audio_sync.json");
        let mut store = SyncStore::default();
        store.entries.insert(
            "clip.mp4|10|20".to_string(),
            FileSync {
                global: 0.25,
                ranges: vec![SyncRegion {
                    start: 1.0,
                    end: 2.0,
                    offset: -0.1,
                }],
            },
        );
        save_store_to_path(&path, &store).expect("save must succeed");
        let text = std::fs::read_to_string(&path).expect("store file must exist");
        let loaded: SyncStore = serde_json::from_str(&text).expect("store must parse");
        assert_eq!(loaded.entries["clip.mp4|10|20"].global, 0.25);
        assert_eq!(loaded.entries["clip.mp4|10|20"].ranges.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_store_to_path_parent_is_file_errors() {
        let dir = temp_store_dir("blocker");
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let path = blocker.join("audio_sync.json");
        let err = save_store_to_path(&path, &SyncStore::default())
            .expect_err("parent path is a file: directory creation must fail");
        assert!(
            err.contains("cannot create audio-sync directory"),
            "unexpected error: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_sync_rejects_non_finite_and_overlap() {
        assert!(validate_sync(f64::NAN, &[]).is_err());
        assert!(validate_sync(f64::INFINITY, &[]).is_err());
        assert!(validate_sync(
            0.0,
            &[SyncRegion {
                start: 2.0,
                end: 1.0,
                offset: 0.1
            }]
        )
        .is_err());
        assert!(validate_sync(
            0.0,
            &[
                SyncRegion {
                    start: 0.0,
                    end: 5.0,
                    offset: 0.1
                },
                SyncRegion {
                    start: 4.0,
                    end: 6.0,
                    offset: 0.2
                },
            ]
        )
        .is_err());
        assert!(validate_sync(
            0.1,
            &[SyncRegion {
                start: 1.0,
                end: 2.0,
                offset: f64::NAN
            }]
        )
        .is_err());
        assert!(validate_sync(
            0.1,
            &[SyncRegion {
                start: 1.0,
                end: 2.0,
                offset: 0.2
            }]
        )
        .is_ok());
    }
}
