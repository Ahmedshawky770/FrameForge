# Public API

## 7.1 Rust core — crates (pub types/traits, complete)

### core-types
```rust
// Rational timebase and timestamps
pub type Rational = num_rational::Ratio<i64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Timebase { pub num: i64, pub den: i64 }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Timestamp { pub value: i64, pub tb: Timebase }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TimeRange { pub start: Timestamp, pub end: Timestamp } // end exclusive

// Identifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemId(pub u64);

// Cut/segment
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CutMode { KeepSegments, RemoveSegments }

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Segment { pub range: TimeRange, pub source_id: SourceId }

// Transitions (for future multi-track)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Transition {
    CrossDissolve { duration: f64 },
    DipToColor { duration: f64, color: String },
    Push { duration: f64, direction: PushDirection },
    Wipe { duration: f64, angle: f64 },
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PushDirection { Left, Right, Up, Down }

// Timeline item (clip instance on a track)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineItem {
    pub id: ItemId,
    pub source_id: SourceId,
    pub name: String,
    pub path: PathBuf,
    pub source_range: TimeRange,
    pub timeline_start: Timestamp,
    pub track_index: u32,
    pub transition_in: Option<Transition>,
    pub transition_out: Option<Transition>,
    pub volume: f32,
    pub opacity: f32,
    pub enabled: bool,
    pub locked: bool,
}

// Tracks
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackKind { Video, Audio, Subtitle }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub kind: TrackKind,
    pub enabled: bool,
    pub index: Option<u32>,
    pub name: String,
    pub height: f32,
    pub muted: bool,
    pub solo: bool,
    pub locked: bool,
    pub items: Vec<TimelineItem>,
}

// Clips (source media with segments)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Clip {
    pub id: SourceId,
    pub path: PathBuf,
    pub segments: Vec<Segment>,
}

// Export
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExportMode { StreamCopy, Reencode }

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Container { Mp4, Mkv, Ts }

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExportSettings {
    pub mode: ExportMode,
    pub preset: String,
    pub container: Container,
    pub vcodec: Option<String>, pub acodec: Option<String>,
    pub width: Option<u32>, pub height: Option<u32>,
    pub fps_num: Option<u32>, pub fps_den: Option<u32>,
    pub audio_sample_rate: Option<u32>, pub audio_channels: Option<u32>,
    pub destination: PathBuf,
}

// EDL (project file)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edl {
    pub version: u32,
    pub clips: Vec<Clip>,
    pub tracks: Vec<Track>,
    pub export: ExportSettings,
}

// Errors
#[derive(Debug, Error)]
pub enum FrameForgeError {
    #[error("IO error: {0}")] Io(#[from] std::io::Error),
    #[error("Serde error: {0}")] Serde(#[from] serde_json::Error),
    #[error("Probe error: {0}")] Probe(String),
    #[error("Seek error: {0}")] Seek(String),
    #[error("Export error: {0}")] Export(String),
    #[error("Smart render unsupported: {0}")] SmartRenderUnsupported(String),
    #[error("Compatibility error: {0}")] Compatibility(String),
    #[error("Invalid EDL: {0}")] InvalidEdl(String),
    #[error("Hardware not available: {0}")] HwNotAvailable(String),
}
pub type Result<T> = std::result::Result<T, FrameForgeError>;
```

### media-probe
```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamKind { Video, Audio, Subtitle, Other }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamInfo {
    pub index: u32,
    pub kind: StreamKind,
    pub codec: String,
    pub codec_type: String,
    pub width: Option<u32>, pub height: Option<u32>,
    pub fps_num: Option<u32>, pub fps_den: Option<u32>,
    pub timebase_num: i64, pub timebase_den: i64,
    pub pix_fmt: Option<String>,
    pub sample_rate: Option<u32>, pub channels: Option<u32>,
    pub profile: Option<String>,
    pub start_time: Option<f64>, // seconds; None if AV_NOPTS_VALUE
    pub extradata: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormatInfo {
    pub format_name: String,
    pub duration_sec: Option<f64>,
    pub bit_rate: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeResult { pub streams: Vec<StreamInfo>, pub format: FormatInfo }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyframeEntry { pub pts: Timestamp, pub file_offset: u64 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct KeyframeIndex { pub entries: Vec<KeyframeEntry> }

impl KeyframeIndex {
    pub fn new() -> Self;
    pub fn latest_keyframe_at_or_before(&self, target: &Timestamp) -> Option<&KeyframeEntry>;
    pub fn first_keyframe_at_or_after(&self, target: &Timestamp) -> Option<&KeyframeEntry>;
    pub fn first_keyframe_after(&self, target: &Timestamp) -> Option<&KeyframeEntry>;
    pub fn last_keyframe_before(&self, target: &Timestamp) -> Option<&KeyframeEntry>;
}

pub fn probe(path: &Path) -> Result<ProbeResult>;
pub fn build_keyframe_index(path: &Path) -> Result<KeyframeIndex>;
pub fn build_keyframe_index_until(path: &Path, max_seconds: f64) -> Result<KeyframeIndex>;
pub fn build_keyframe_index_cached(path: &Path, max_seconds: Option<f64>) -> Result<Arc<KeyframeIndex>>;
pub fn clear_keyframe_index_cache();

/// A/V sync hint (never applied automatically). Returns
/// `audio_start - video_start` in seconds, or None when either stream is
/// missing / has no declared start time. See `specs/13-av-sync.md`.
pub fn detect_av_offset(path: &Path) -> Option<f64>;
```

### scrub-engine
```rust
#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub pts: Timestamp,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>, // RGBA
}

#[derive(Debug, Clone, Default)]
pub struct CancelToken { /* Arc<AtomicBool> */ }
impl CancelToken {
    pub fn new() -> Self;
    pub fn cancel(&self);
    pub fn reset(&self);
    pub fn is_cancelled(&self) -> bool;
}

#[derive(Debug, Clone)]
pub struct ScrubResult {
    pub target: Timestamp,
    pub frame: Option<DecodedFrame>,
    pub cancelled: bool,
}

pub struct ScrubSession { /* token, ictx, decoder, ... — internal */ }
impl ScrubSession {
    pub fn new() -> Self;
    pub fn cancel(&self);
    pub fn current_path(&self) -> Option<&Path>;
    pub fn current_pts(&self) -> Option<i64>;
    pub fn open_file(&mut self, path: &Path) -> Result<()>;
    pub fn seek(&mut self, target: Timestamp) -> Result<ScrubResult>;
    pub fn seek_to_file(&mut self, path: &Path, target: Timestamp) -> Result<ScrubResult>;
    pub fn close(&mut self);
    pub fn next_frame(&mut self) -> Result<Option<DecodedFrame>>;
    pub fn prev_frame(&mut self) -> Result<Option<DecodedFrame>>;
}
```

### edit-engine
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapMode { Keyframe, Exact }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedSegment {
    pub source_id: SourceId,
    pub item_id: Option<u64>,
    pub range: TimeRange,
    pub cut_points: Vec<Timestamp>, // keyframe-aligned for copy; exact for re-encode
    pub timeline_start: Timestamp,
    pub track_index: u32,
    pub transition_in: Option<Transition>,
    pub transition_out: Option<Transition>,
    pub volume: f32,
    pub opacity: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergePlan {
    pub order: Vec<SourceId>,
    pub lossless: bool,
    #[serde(default)]
    pub copy_compatible: bool,
    pub reasons: Vec<String>,
    pub alternative: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackPlan {
    pub kind: TrackKind,
    pub index: u32,
    pub name: String,
    pub enabled: bool,
    pub muted: bool,
    pub solo: bool,
    pub items: Vec<PlannedSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPlan {
    pub segments: Vec<PlannedSegment>,
    pub merge_plan: MergePlan,
    pub tracks: Vec<TrackPlan>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub lossless_possible: bool,
    pub reasons: Vec<String>,
    pub alternative: String,
}

pub fn plan_export(edl: &Edl) -> Result<ExportPlan>;
pub fn analyze_compatibility(tracks: &[Track]) -> Result<CompatibilityReport>;
pub fn analyze_compatibility_paths(paths: &[PathBuf]) -> Result<CompatibilityReport>;
pub fn validate_edl(edl: &Edl) -> Result<()>;
pub fn ripple_edit(track: &mut Track, after_time: Timestamp, delta_seconds: f64);
pub fn insert_item_ripple(track: &mut Track, item: TimelineItem, at_time: Timestamp) -> Result<()>;
pub fn remove_item_ripple(track: &mut Track, item_id: u64) -> Result<()>;
pub fn trim_item(track: &mut Track, item_id: u64, new_start: Option<Timestamp>, new_end: Option<Timestamp>, ripple: bool) -> Result<()>;
```

### export-engine
```rust
pub type ProgressCallback = dyn Fn(f32) + Send + Sync;

#[derive(Debug, Clone, Default)]
pub struct CancelToken { /* Arc<AtomicBool> */ }
impl CancelToken {
    pub fn new() -> Self;
    pub fn cancel(&self);
    pub fn is_cancelled(&self) -> bool;
}

pub trait ExportExecutor {
    fn run(&mut self, plan: &ExportPlan, progress: &ProgressCallback, cancel: &CancelToken) -> Result<()>;
}

pub struct StreamCopyExecutor;
impl StreamCopyExecutor { pub fn new(clips: Vec<Clip>, destination: PathBuf) -> Self; }

pub struct ReencodeExecutor;
impl ReencodeExecutor {
    pub fn new(clips: Vec<Clip>, destination: PathBuf, encoder_pref: String, quality_preset: String) -> Self;
    pub fn with_normalization(self, width: Option<u32>, height: Option<u32>, fps_num: Option<u32>, fps_den: Option<u32>, pix_fmt: Option<String>, audio_sample_rate: Option<u32>, audio_channels: Option<u32>) -> Self;
}

pub struct SmartRenderExecutor;
impl SmartRenderExecutor {
    pub fn new(clips: Vec<Clip>, destination: PathBuf, encoder_pref: String, quality_preset: String) -> Self;
    pub fn with_normalization(self, width: Option<u32>, height: Option<u32>, fps_num: Option<u32>, fps_den: Option<u32>, pix_fmt: Option<String>, audio_sample_rate: Option<u32>, audio_channels: Option<u32>) -> Self;
    pub fn with_force_reencode(self, force: bool) -> Self;
    pub fn with_avc3(self, allow: bool) -> Self;
    /// Bake an audio-sync plan (global + per-range offsets) into the export.
    pub fn with_audio_sync(self, sync: Option<SyncPlan>) -> Self;
}

/// Audio-sync plan baked into an export (see specs/13-av-sync.md).
/// The effective audio-delay at source time `t` is `global + active_range.offset`;
/// the engine maps ranges onto the output timeline through the export plan's segments.
pub struct SyncRange { pub start: f64, pub end: f64, pub offset: f64 } // seconds; + = audio later
pub struct SyncPlan { pub global: f64, pub ranges: Vec<SyncRange> }
impl SyncPlan {
    /// True when the plan would actually change the audio (any non-zero offset).
    pub fn is_active(&self) -> bool;
}

pub struct EncoderReport {
    pub requested: String,
    pub encoder: String,
    pub hardware: bool,
    pub fallback_reason: Option<String>,
}

pub fn disk_space_free(destination: &Path) -> Result<u64>;
pub fn ensure_disk_space(destination: &Path, estimated_bytes: u64) -> Result<()>;
pub fn estimate_output_bytes(plan: &ExportPlan, clip_map: &HashMap<SourceId, PathBuf>) -> Result<u64>;
pub fn output_format_from_extension(path: &Path) -> Option<&'static str>;
pub fn atomic_write<F>(destination: &Path, write: F) -> Result<()> where F: FnMut(&Path, Option<&'static str>) -> Result<()>;

// UI-facing helpers
pub mod ui {
    pub enum ExportPath { CopyLossless, SmartCopy, FullReencode }
    pub fn export_reason(plan: &ExportPlan, path: ExportPath) -> String;
    pub fn lossless_badge_visible(plan: &ExportPlan) -> bool;
    pub fn estimate_export_seconds(plan: &ExportPlan, path: ExportPath, hardware: bool) -> u64;
}
```

### mpv-adapter
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackInfo {
    pub index: u32, // positional index in mpv track-list (used for selection)
    #[serde(default)]
    pub id: u32, // real mpv track id (diagnostics; 0 for legacy JSON)
    pub kind: String, // "video", "audio", "subtitle"
    pub title: Option<String>,
    pub lang: Option<String>,
    pub selected: bool,
}

pub struct MpvPlayer { /* libmpv handle */ }
impl MpvPlayer {
    pub fn new() -> Result<Self>;
    pub fn load(&mut self, path: &Path) -> Result<()>;
    pub fn current_path(&self) -> Option<&str>;
    pub fn last_error(&self) -> String;
    pub fn play_pause(&mut self) -> Result<()>;
    pub fn seek_absolute(&mut self, seconds: f64) -> Result<()>;
    pub fn set_speed(&mut self, f: f64) -> Result<()>; // 0.01..=100
    pub fn set_volume(&mut self, f: f64) -> Result<()>; // 0.0-1.0
    pub fn set_muted(&mut self, muted: bool) -> Result<()>;
    pub fn step_frame(&mut self) -> Result<()>;
    pub fn toggle_fullscreen(&mut self) -> Result<()>;
    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<()>;
    pub fn load_subtitle(&mut self, path: &Path) -> Result<()>;
    pub fn get_tracks(&self) -> Result<Vec<TrackInfo>>;
    pub fn select_track(&mut self, index: u32, selected: bool) -> Result<()>;
    pub fn select_subtitle_track(&mut self, index: u32) -> Result<()>;
    pub fn disable_subtitles(&mut self) -> Result<()>;
    pub fn set_subtitle_visibility(&mut self, visible: bool) -> Result<()>;
    pub fn set_subtitle_delay(&mut self, seconds: f64) -> Result<()>;
    pub fn set_audio_delay(&mut self, seconds: f64) -> Result<()>; // + = audio later
    pub fn get_audio_delay(&self) -> Option<f64>;
    pub fn set_wid(&mut self, wid: u64) -> Result<()>; // X11 embedding
    pub fn set_wayland_mode(&mut self) -> Result<()>; // Wayland native window
    pub fn time_position(&self) -> Option<f64>;
    pub fn duration(&self) -> Option<f64>;
    pub fn paused(&self) -> bool;
    pub fn volume(&self) -> Option<f64>;
    pub fn speed(&self) -> Option<f64>;
    pub fn command(&mut self, name: &str, args: &[&str]) -> Result<()>;
    pub fn set_property<T: libmpv::SetData>(&mut self, name: &str, value: T) -> Result<()>;
    pub fn get_property<T: libmpv::GetData>(&self, name: &str) -> Result<T>;
    pub fn set_hwdec(&mut self, mode: &str) -> Result<()>;
    pub fn get_hwdec(&self) -> Option<String>;
    pub fn set_vo(&mut self, vo: &str) -> Result<()>;
    pub fn get_vo(&self) -> Option<String>;
    pub fn set_app_handle(&mut self, app: tauri::AppHandle);
    pub fn play_window(&mut self, start: f64, end: f64) -> Result<u64>;
    pub fn clear_window(&mut self);
}
```

### hw-diagnostics
```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostics {
    pub decoder: String,
    pub encoder: String,
    pub interop: String,
    pub copy_back: bool,
    pub hw_rejected_reason: Option<String>,
}
pub fn probe_hw() -> Diagnostics;
```

### tauri-plugin-player (inner functions, called from commands)
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerState {
    pub paused: bool,
    pub current_time: f64,
    pub duration: f64,
    pub volume: f64,
    pub playback_rate: f64,
}

pub type PlayerHandle = std::sync::Mutex<MpvPlayer>;

pub fn player_load_inner(p: &mut MpvPlayer, src: &str, wid: Option<u64>, is_wayland: bool) -> Result<()>;
pub fn player_play_pause_inner(p: &mut MpvPlayer) -> Result<()>;
pub fn player_seek_inner(p: &mut MpvPlayer, seconds: f64) -> Result<()>;
pub fn player_set_speed_inner(p: &mut MpvPlayer, rate: f64) -> Result<()>;
pub fn player_set_volume_inner(p: &mut MpvPlayer, volume: f64) -> Result<()>;
pub fn player_set_muted_inner(p: &mut MpvPlayer, muted: bool) -> Result<()>;
pub fn player_step_frame_inner(p: &mut MpvPlayer) -> Result<()>;
pub fn player_toggle_fullscreen_inner(p: &mut MpvPlayer) -> Result<()>;
pub fn player_get_tracks_inner(p: &MpvPlayer) -> Result<Vec<TrackInfo>>;
pub fn player_select_track_inner(p: &mut MpvPlayer, index: u32, selected: bool) -> Result<()>;
pub fn player_select_subtitle_track_inner(p: &mut MpvPlayer, index: u32) -> Result<()>;
pub fn player_disable_subtitles_inner(p: &mut MpvPlayer) -> Result<()>;
pub fn player_set_subtitle_visibility_inner(p: &mut MpvPlayer, visible: bool) -> Result<()>;
pub fn player_set_subtitle_delay_inner(p: &mut MpvPlayer, seconds: f64) -> Result<()>;
pub fn player_set_audio_delay_inner(p: &mut MpvPlayer, seconds: f64) -> Result<()>;
pub fn player_get_audio_delay_inner(p: &MpvPlayer) -> Option<f64>;
pub fn player_load_subtitle_inner(p: &mut MpvPlayer, path: &str) -> Result<()>;
pub fn player_last_error(p: &MpvPlayer) -> String;
pub fn player_set_hwdec(p: &mut MpvPlayer, mode: &str) -> Result<()>;
pub fn player_get_hwdec(p: &MpvPlayer) -> Option<String>;
pub fn player_set_vo(p: &mut MpvPlayer, vo: &str) -> Result<()>;
pub fn player_get_vo(p: &MpvPlayer) -> Option<String>;
pub fn player_get_volume(p: &MpvPlayer) -> Option<f64>;
pub fn player_get_speed(p: &MpvPlayer) -> Option<f64>;
pub fn extract_thumbnail(path: &str, timestamp_sec: f64, width: u32, height: u32) -> Result<String, FrameForgeError>;
```

### ad-detector (TV ad-break detection)
```rust
pub enum SignalType { Black, SceneChange, AudioSilence, LoudnessJump, AspectChange, LogoChange, CcAbsence }

pub struct SignalEvent {
    pub signal_type: SignalType,
    pub start_sec: f64,
    pub end_sec: f64,
    pub strength: f32,
}

pub struct AdBlock {
    pub start_sec: f64,
    pub end_sec: f64,
    pub signal_events: Vec<SignalEvent>,
    pub fingerprint_match: bool,
}

pub struct AdCandidate {
    pub start_sec: f64,
    pub end_sec: f64,
    pub confidence: f32,
    pub signals: Vec<SignalType>,
}

pub struct AdDetectorConfig { /* min/max duration, confidence threshold, weights, thresholds, fingerprint options */ }

pub struct EvaluationResult { pub hits, total_gt, hit_rate, false_alarms, fa_per_hour, precision, recall, f1, total_candidates, duration_sec, ... }

pub fn detect_ads(path: &Path, config: &AdDetectorConfig, progress: Option<&dyn Fn(f64)>) -> Result<Vec<AdCandidate>, AdDetectorError>;
pub fn load_truth(path: &Path) -> Result<Vec<(f64, f64, String)>, AdDetectorError>;
pub fn evaluate_iou(candidates: &[AdCandidate], truth: &[(f64, f64, String)], iou_threshold: f64, duration_sec: f64) -> EvaluationResult;
pub fn score_blocks(blocks: &[AdBlock], config: &AdDetectorConfig) -> Vec<AdCandidate>;
```

## 7.2 Tauri Commands (exact list from main.rs)
```rust
// i18n
locale_get() -> LocaleInfo
locale_set(locale: String) -> LocaleInfo
theme_get() -> ThemeInfo
theme_set(theme: String) -> ThemeInfo

// Scrubbing
player_scrub_seek(path: String, seconds: f64) -> ScrubFrameResult
player_scrub_next_frame(path: String, seconds: f64) -> ScrubFrameResult
player_scrub_prev_frame(path: String, seconds: f64) -> ScrubFrameResult
scrub_latency() -> LatencyInfo

// Player
player_load(src: String) -> PlayerState
player_play_pause() -> PlayerState
player_seek(seconds: f64) -> PlayerState
player_play_window(start: f64, end: f64) -> u64
player_clear_window() -> ()
player_set_speed(rate: f64) -> PlayerState
player_set_volume(volume: f64) -> PlayerState
player_set_muted(muted: bool) -> PlayerState
player_step_frame() -> PlayerState
player_toggle_fullscreen() -> bool
player_state() -> PlayerState
player_get_last_error() -> String
player_set_hwdec(mode: String) -> ()
player_get_hwdec() -> Option<String>
player_set_vo(vo: String) -> ()
player_get_vo() -> Option<String>
player_get_volume() -> Option<f64>
player_get_speed() -> Option<f64>
player_is_wayland() -> bool
player_resize_child_window(x: i32, y: i32, width: u32, height: u32) -> ()
player_set_child_window_visible(visible: bool) -> ()

// Subtitles
player_get_tracks() -> Vec<TrackInfoResponse>
player_select_subtitle_track(index: u32) -> ()
player_disable_subtitles() -> ()
player_set_subtitle_visibility(visible: bool) -> ()
player_set_subtitle_delay(seconds: f64) -> ()
player_load_subtitle(path: String) -> ()
open_subtitle_dialog() -> Option<String>

// Project
project_compatibility(clip_paths: Vec<String>) -> CompatibilityInfo
project_save(edl_json: String, path: String) -> ()
project_load(path: String) -> String
project_export(edl_json: String, output_path: String, encoder_pref: String, quality_preset: String) -> ()
project_export_with_sync(edl_json: String, output_path: String, encoder_pref: String, quality_preset: String, sync_global: f64, sync_ranges: Vec<SyncRangeDto>) -> ()
project_export_cancel() -> ()
project_export_progress() -> f32
save_file_dialog() -> Option<String>
save_project_dialog() -> Option<String>
load_project_dialog() -> Option<String>
open_file_dialog() -> Option<String>
open_video_files_dialog() -> Option<Vec<String>>
project_export_delete_ranges(source_path: String, duration: f64, delete_ranges: Vec<(f64, f64)>, output_path: String, encoder_pref: String, quality_preset: String) -> ()
split_video(source_path: String, segments: Vec<SplitSegment>) -> ()
project_export_encoder() -> Option<String>
media_probe_duration(path: String) -> Option<f64>

// A/V sync (see specs/13-av-sync.md)
media_file_signature(path: String) -> Option<FileSignature>          // { size: u64, mtime_nanos: u64 }
audio_sync_get(path: String) -> FileSync                             // { global: f64, ranges: Vec<SyncRegion> }
audio_sync_set(path: String, global: f64, ranges: Vec<SyncRegion>) -> ()
player_set_audio_delay(seconds: f64) -> ()
player_get_audio_delay() -> Option<f64>
media_detect_av_offset(path: String) -> Option<f64>                  // suggestion only

// Desktop-entry launch arguments (consumed once at startup)
cli_take_pending() -> CliPending                                     // { open_path, new_project }

// Ad detection (see crates/ad-detector)
detect_ads(source_path: String, config: AdDetectConfig) -> AdDetectionResult
fingerprint_add(input: FingerprintAddInput) -> FingerprintAddResult
fingerprint_get_all(input: FingerprintGetAllInput) -> Vec<AdFingerprint>
fingerprint_delete(input: FingerprintDeleteInput) -> bool
fingerprint_confirm(input: FingerprintConfirmInput) -> bool
ad_detect_export(input: AdExportInput) -> AdExportResult
ad_detect_evaluate(input: AdEvaluateInput) -> AdEvaluateResult
ad_detect_load_truth(input: AdLoadTruthInput) -> AdLoadTruthResult
```

## 7.3 TypeScript — `PlayerBackend` interface (web component)
```ts
export interface TimeRange { start: number; end: number } // seconds
export interface Track { kind: 'video'|'audio'|'subtitle'; enabled: boolean; index?: number }
export interface ExportSettings { mode: 'stream-copy'|'reencode'; preset: string; container: 'mp4'|'mkv'|'ts'; destination: string }

export interface PlayerBackend {
  // lifecycle
  load(src: string): Promise<void>;
  play(): Promise<void>; pause(): Promise<void>; togglePlay(): Promise<void>;
  seek(seconds: number): Promise<void>;
  setPlaybackRate(rate: number): Promise<void>;
  setVolume(volume: number): Promise<void>;
  setMuted(muted: boolean): Promise<void>;
  requestFullscreen(): Promise<void>; exitFullscreen(): Promise<void>;
  stepFrame(): Promise<void>; // frame step forward

  // tracks
  getTracks(): Promise<Track[]>; selectTrack(kind: Track['kind'], index: number): Promise<void>;

  // events (EventTarget-style)
  addEventListener(type: 'play'|'pause'|'seeked'|'ended'|'error'|'timeupdate'|'loadedmetadata', cb: (ev: Event) => void): void;
  removeEventListener(type: string, cb: (ev: Event) => void): void;

  // read-only state
  readonly duration: number;
  readonly currentTime: number;
  readonly paused: boolean;
  readonly readyState: number;
  readonly supportsLosslessCut: boolean;
  readonly locale: string; // 'en' | 'ar', runtime switchable
  setLocale(locale: string): void;
}

// PLANNED — not implemented in v1: no MediaPlayerElement exists in this repo.
export class MediaPlayerElement extends HTMLElement implements PlayerBackend { /* ... */ }
customElements.define('media-player', MediaPlayerElement);
```

## 7.4 Usage examples

### (a) Website — playback only (PLANNED — not implemented in v1; there is no `@frameforge/media-player` package)
```html
<media-player src="clip.mp4" locale="ar"></media-player>
<script>
  const player = document.querySelector('media-player');
  player.addEventListener('loadedmetadata', () => {
    console.log('duration', player.duration);
  });
  await player.play();
</script>
```
Capability tier: native `<video>` -> MSE remux -> WebCodecs+WASM demuxer -> "unsupported, use desktop app". No cut/merge in browser.

### (b) Third-party desktop app embedding the library
```rust
use frameforge_core_types::{Edl, ExportSettings, ExportMode};
use frameforge_edit_engine::{plan_export, analyze_compatibility};
use frameforge_export_engine::{StreamCopyExecutor, ReencodeExecutor, ExportExecutor};
use frameforge_mpv_adapter::MpvPlayer;

let mut mpv = MpvPlayer::new()?;
mpv.load(std::path::Path::new("video.mp4"))?;
mpv.play();

// plan an export
let edl: Edl = serde_json::from_str(&project_json)?;
let plan = plan_export(&edl)?;
if !plan.merge_plan.lossless {
    println!("re-encode needed: {:?}", plan.merge_plan.reasons);
}

let mut exec: Box<dyn ExportExecutor> = if plan.merge_plan.lossless {
    Box::new(StreamCopyExecutor::new(edl.clips, output_path))
} else {
    Box::new(ReencodeExecutor::new(edl.clips, output_path, "x264".into(), "medium".into()))
};
exec.run(&plan, |p| println!("{:.1}%", p), cancel_token)?;
```

### (c) Headless CLI
```bash
# Probe a file
frameforge-cli probe input.mp4

# Build keyframe index
frameforge-cli build-index input.mp4

# Diagnose hardware
frameforge-cli diagnose-hw

# Export with segments
frameforge-cli export --input input.mp4 --output out.mp4 --segments "0,5 10,15"

# Validate EDL
frameforge-cli validate-edl project.json

# Detect ads
frameforge-cli detect-ads input.mp4 --output ranges.json
```

## 7.5 EDL JSON schema (complete)
```json
{
  "version": 1,
  "clips": [
    {
      "id": 1,
      "path": "/home/user/video.mp4",
      "segments": [{"start": 0.0, "end": 5.0}, {"start": 10.0, "end": 15.0}]
    }
  ],
  "tracks": [
    {"kind":"video","enabled":true,"index":0,"name":"Video 1","height":80,"muted":false,"solo":false,"locked":false,"items":[]},
    {"kind":"audio","enabled":true,"index":1,"name":"Audio 1","height":60,"muted":false,"solo":false,"locked":false,"items":[]}
  ],
  "export": {
    "mode": "stream-copy",
    "preset": "fast",
    "container": "mp4",
    "vcodec": null,
    "acodec": null,
    "width": null,
    "height": null,
    "fps_num": null,
    "fps_den": null,
    "audio_sample_rate": null,
    "audio_channels": null,
    "destination": "/home/user/out.mp4"
  }
}
```
Times are seconds (display); internally stored as rational timebase timestamps. `start` inclusive, `end` exclusive.

## Assumptions
- serde + serde_json used for EDL serialization.
- i18n: neither Fluent nor ICU4X was adopted. The UI ships a hand-rolled string table (`STRINGS` in `apps/tauri-app/src/lib/i18n.js`) with `{param}` substitution, a runtime en/ar toggle, RTL mirroring, and an Arabic-Indic digits option. There are no `.ftl` files, and Arabic's six plural forms are **not** handled (strings are written to avoid plural-sensitive phrasing). Revisit Fluent/ICU4X only if pluralization or externalized-string tooling becomes a hard requirement.
- `frameforge_*` crate names are the published crate names (not placeholders).
