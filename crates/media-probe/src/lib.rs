//! media-probe: probe input files and build keyframe indexes using ffmpeg-next.

use ffmpeg_next::Rational;
use frameforge_core_types::{FrameForgeError, Timebase, Timestamp};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Process-wide keyframe-index cache.
///
/// Building an index requires reading the packet table of the whole file, so
/// doing it once per planned segment turns an N-segment timeline into N full
/// file scans. Entries are keyed by path and validated against the file's
/// length + mtime, so an edited/replaced file is rescanned instead of serving
/// a stale index.
static KEYFRAME_CACHE: OnceLock<Mutex<HashMap<PathBuf, CacheEntry>>> = OnceLock::new();

#[derive(Debug)]
struct CacheEntry {
    len: u64,
    mtime_nanos: u128,
    /// Upper bound (seconds) the cached index covers; `None` = whole file.
    limit: Option<f64>,
    index: Arc<KeyframeIndex>,
}

fn keyframe_cache() -> &'static Mutex<HashMap<PathBuf, CacheEntry>> {
    KEYFRAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Maximum number of cached keyframe indexes; the whole cache is cleared
/// when a new entry would exceed this bound (simple, predictable eviction
/// is preferable to retaining indexes for files that may never recur).
const KEYFRAME_CACHE_MAX_ENTRIES: usize = 256;

/// Canonical cache key for `path` (symlinks / `.` / `..` collapsed), falling
/// back to the raw path when canonicalization fails (e.g. file not yet
/// created). This makes the same file reached via different spellings share
/// one cache entry.
fn cache_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Process-wide one-time ffmpeg initialization (init + log level). Calling
/// `ffmpeg_next::init()` per probe/scan is wasteful and racy in principle;
/// run it exactly once and replay the stored outcome afterwards.
static FFMPEG_INIT: OnceLock<std::result::Result<(), String>> = OnceLock::new();

fn ensure_ffmpeg_init() -> Result<(), FrameForgeError> {
    FFMPEG_INIT
        .get_or_init(|| {
            ffmpeg_next::init().map_err(|e| format!("ffmpeg init failed: {e}"))?;
            ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);
            Ok(())
        })
        .clone()
        .map_err(FrameForgeError::Probe)
}

/// Drop all cached keyframe indexes. Useful after batch edits to source media.
pub fn clear_keyframe_index_cache() {
    if let Ok(mut cache) = keyframe_cache().lock() {
        cache.clear();
    }
}

/// `(len, mtime)` fingerprint used to invalidate cache entries.
fn file_fingerprint(path: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamInfo {
    pub index: u32,
    pub kind: StreamKind,
    pub codec: String,
    pub codec_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps_num: Option<u32>,
    pub fps_den: Option<u32>,
    pub timebase_num: i64,
    pub timebase_den: i64,
    pub pix_fmt: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub profile: Option<String>,
    /// Stream start timestamp in seconds, if the container declares one.
    /// `None` when the value is `AV_NOPTS_VALUE`.
    pub start_time: Option<f64>,
    pub extradata: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormatInfo {
    pub format_name: String,
    pub duration_sec: Option<f64>,
    pub bit_rate: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeResult {
    pub streams: Vec<StreamInfo>,
    pub format: FormatInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyframeEntry {
    pub pts: Timestamp,
    pub file_offset: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct KeyframeIndex {
    pub entries: Vec<KeyframeEntry>,
}

impl KeyframeIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Latest keyframe with pts <= target, or None.
    ///
    /// `entries` are kept sorted by pts, so this is an O(log n) binary search
    /// instead of a full scan.
    pub fn latest_keyframe_at_or_before(&self, target: &Timestamp) -> Option<&KeyframeEntry> {
        let t = target.to_seconds();
        let idx = self.entries.partition_point(|e| e.pts.to_seconds() <= t);
        if idx == 0 {
            None
        } else {
            self.entries.get(idx - 1)
        }
    }

    /// First keyframe with pts >= target, or None.
    pub fn first_keyframe_at_or_after(&self, target: &Timestamp) -> Option<&KeyframeEntry> {
        let t = target.to_seconds();
        let idx = self.entries.partition_point(|e| e.pts.to_seconds() < t);
        self.entries.get(idx)
    }

    /// First keyframe strictly after `target` (never returns a keyframe at or
    /// before the target). Useful for finding the end of the GOP that contains
    /// a cut point.
    pub fn first_keyframe_after(&self, target: &Timestamp) -> Option<&KeyframeEntry> {
        let t = target.to_seconds();
        let idx = self.entries.partition_point(|e| e.pts.to_seconds() <= t);
        self.entries.get(idx)
    }

    /// Latest keyframe strictly before `target` (never returns a keyframe at or
    /// after the target). Useful for finding the start of the GOP that contains
    /// a cut point.
    pub fn last_keyframe_before(&self, target: &Timestamp) -> Option<&KeyframeEntry> {
        let t = target.to_seconds();
        let idx = self.entries.partition_point(|e| e.pts.to_seconds() < t);
        if idx == 0 {
            None
        } else {
            self.entries.get(idx - 1)
        }
    }
}

fn stream_kind(codec_type: ffmpeg_next::media::Type) -> StreamKind {
    match codec_type {
        ffmpeg_next::media::Type::Video => StreamKind::Video,
        ffmpeg_next::media::Type::Audio => StreamKind::Audio,
        ffmpeg_next::media::Type::Subtitle => StreamKind::Subtitle,
        _ => StreamKind::Other,
    }
}

fn codec_name(codecpar: &ffmpeg_next::codec::Parameters) -> String {
    codecpar.id().name().to_string()
}

fn probe_stream(stream: &ffmpeg_next::Stream) -> StreamInfo {
    let codecpar = stream.parameters();
    let time_base = stream.time_base();
    // Use the container's declared (real) base frame rate (r_frame_rate)
    // rather than avg_frame_rate, which for MPEG-TS / VFR-ish streams is
    // derived from packet timing and often degenerates into an unreduced,
    // huge rational that compares unequal to a plain 25/1 even when the
    // content is a steady 25 fps. r_frame_rate is the canonical value
    // ffmpeg reports (e.g. 25/1) and is what compatibility / re-encode
    // decisions should be based on.
    let fps = stream.rate();

    // Stream start timestamp (seconds). `start_time()` returns the raw value in
    // the stream time base, or `AV_NOPTS_VALUE` when the container does not
    // declare one. Convert to seconds; treat NOPTS as absent.
    let start_time = {
        let st = stream.start_time();
        if st == ffmpeg_next::ffi::AV_NOPTS_VALUE {
            None
        } else {
            Some(st as f64 * (time_base.0 as f64 / time_base.1 as f64))
        }
    };

    // Read width/height/format/sample_rate/channels via unsafe FFI
    // SAFETY: codecpar is a reference to ffmpeg_next::codec::Parameters obtained from
    // stream.parameters(), which borrows the InputContext (ictx). The InputContext is
    // alive for the duration of this function (it's created at the start of probe() and
    // not dropped until the end). The pointer returned by as_ptr() is guaranteed to be
    // valid (non-null) by ffmpeg-next's API contract for a valid Parameters object.
    // We check for null defensively. The dereference only reads simple integer fields
    // (width, height, format, sample_rate, channels) which are valid for the lifetime
    // of the Parameters object.
    let codec_id = codecpar.id();
    let is_video = matches!(codecpar.medium(), ffmpeg_next::media::Type::Video);
    let (width, height, pix_fmt, sample_rate, channels, profile) = unsafe {
        let params_ptr = codecpar.as_ptr();
        if params_ptr.is_null() {
            (None, None, None, None, None, None)
        } else {
            let p = &*params_ptr;
            // Only strictly positive values are meaningful; a negative
            // field must become `None`, never wrap via `as u32`.
            let w = if p.width > 0 {
                Some(p.width as u32)
            } else {
                None
            };
            let h = if p.height > 0 {
                Some(p.height as u32)
            } else {
                None
            };
            // Pixel format (video only; for audio `format` is a sample
            // format). Representation is the canonical ffmpeg descriptor
            // name (e.g. "yuv420p"), matching what export-engine's
            // `parse_pixel_format` resolves; fall back to the enum-variant
            // debug name lowercased, exactly as export-engine constructs it
            // (`format!("{:?}", pixel).to_lowercase()`).
            // Guard the raw format against the known AVPixelFormat range
            // before transmuting: values at/after AV_PIX_FMT_NB (or negative,
            // handled by `>= 0`) have no variant, and `Pixel::from` panics
            // (`unimplemented!`) on unknown discriminants.
            let fmt = if is_video
                && p.format >= 0
                && p.format < ffmpeg_next::ffi::AVPixelFormat::AV_PIX_FMT_NB as i32
            {
                // SAFETY: mirrors ffmpeg-next's own `frame::Video::format()`,
                // which transmutes the raw `format` c_int from ffmpeg; video
                // parameters produced by libavformat carry a valid
                // AVPixelFormat or AV_PIX_FMT_NONE (-1, handled above).
                let pixel = ffmpeg_next::format::Pixel::from(std::mem::transmute::<
                    i32,
                    ffmpeg_next::ffi::AVPixelFormat,
                >(p.format));
                if pixel == ffmpeg_next::format::Pixel::None {
                    None
                } else {
                    Some(
                        pixel
                            .descriptor()
                            .map(|d| d.name().to_string())
                            .unwrap_or_else(|| format!("{:?}", pixel).to_lowercase()),
                    )
                }
            } else {
                None
            };
            let sr = if p.sample_rate > 0 {
                Some(p.sample_rate as u32)
            } else {
                None
            };
            let ch = if p.channels > 0 {
                Some(p.channels as u32)
            } else {
                None
            };
            // Real codec profile: `Parameters` has no profile getter, but
            // the raw `profile` field plus `codec::Profile::from((id, raw))`
            // is ffmpeg-next's own conversion (as used by opened decoders).
            let profile_obj = ffmpeg_next::codec::Profile::from((codec_id, p.profile));
            let profile = match profile_obj {
                ffmpeg_next::codec::Profile::Unknown | ffmpeg_next::codec::Profile::Reserved => {
                    None
                }
                _ => Some(format!("{:?}", profile_obj)),
            };
            (w, h, fmt, sr, ch, profile)
        }
    };

    StreamInfo {
        index: stream.index() as u32,
        kind: stream_kind(codecpar.medium()),
        codec: codec_name(&codecpar),
        codec_type: format!("{:?}", codecpar.medium()),
        width,
        height,
        fps_num: if fps.numerator() > 0 {
            Some(fps.numerator() as u32)
        } else {
            None
        },
        fps_den: if fps.denominator() > 0 {
            Some(fps.denominator() as u32)
        } else {
            None
        },
        timebase_num: time_base.0 as i64,
        timebase_den: time_base.1 as i64,
        pix_fmt,
        sample_rate,
        channels,
        profile,
        start_time,
        extradata: unsafe {
            let ptr = codecpar.as_ptr();
            if ptr.is_null() || (*ptr).extradata.is_null() || (*ptr).extradata_size <= 0 {
                None
            } else {
                Some(
                    std::slice::from_raw_parts((*ptr).extradata, (*ptr).extradata_size as usize)
                        .to_vec(),
                )
            }
        },
    }
}

/// Probe a media file and return stream + format info.
pub fn probe(path: &Path) -> Result<ProbeResult, FrameForgeError> {
    ensure_ffmpeg_init()?;

    let ictx = ffmpeg_next::format::input(path)
        .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;

    let mut streams = Vec::new();
    for stream in ictx.streams() {
        streams.push(probe_stream(&stream));
    }

    let duration_sec = unsafe {
        let p = ictx.as_ptr();
        if p.is_null() {
            None
        } else {
            let d = (*p).duration;
            if d == ffmpeg_next::ffi::AV_NOPTS_VALUE {
                None
            } else {
                Some(d as f64 / 1_000_000.0)
            }
        }
    };
    let bit_rate = unsafe {
        let p = ictx.as_ptr();
        if p.is_null() {
            None
        } else {
            let br = (*p).bit_rate;
            if br > 0 {
                Some(br as u64)
            } else {
                None
            }
        }
    };

    Ok(ProbeResult {
        streams,
        format: FormatInfo {
            format_name: ictx.format().name().to_string(),
            duration_sec,
            bit_rate,
        },
    })
}

/// Suggest an A/V sync offset (seconds) from the container's per-stream
/// `start_time` values.
///
/// Returns `Some(delta)` where `delta = audio_start - video_start`:
/// - `delta > 0`  -> the audio stream starts *after* the video (audio lags).
/// - `delta < 0`  -> the audio stream starts *before* the video (audio leads).
///
/// IMPORTANT: this is a **hint only**. mpv already applies container start
/// offsets during playback, so feeding this value straight into `audio-delay`
/// can double-correct a file that is actually in sync. Callers must surface it
/// as a *suggestion* for the user to accept or ignore, never apply it silently.
/// Returns `None` when either stream is missing or has no declared start time.
pub fn detect_av_offset(path: &Path) -> Option<f64> {
    let probed = probe(path).ok()?;
    let video = probed
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Video)?;
    let audio = probed
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Audio)?;
    Some(audio.start_time? - video.start_time?)
}

/// Build a keyframe index for the whole file by reading its packet table.
pub fn build_keyframe_index(path: &Path) -> Result<KeyframeIndex, FrameForgeError> {
    scan_keyframes(path, None)
}

/// Build a keyframe index covering `[0, max_seconds]`.
///
/// The scan stops right after the first keyframe at/after `max_seconds`, so
/// trimming a few seconds out of a long file no longer reads the whole file.
pub fn build_keyframe_index_until(
    path: &Path,
    max_seconds: f64,
) -> Result<KeyframeIndex, FrameForgeError> {
    scan_keyframes(path, Some(max_seconds))
}

/// Return a cached index for `path` if it is valid for `max_seconds`.
///
/// A cached entry is usable when the file fingerprint (len + mtime) matches and
/// the index was built to at least the requested limit.
fn cache_get(path: &Path, max_seconds: Option<f64>) -> Option<Arc<KeyframeIndex>> {
    let (len, mtime_nanos) = file_fingerprint(path)?;
    let cache = keyframe_cache().lock().ok()?;
    let key = cache_key(path);
    // Fall back to the raw path key so entries inserted by callers/tests
    // with an uncanonicalized path still hit.
    let entry = cache
        .get(&key)
        .or_else(|| if key != path { cache.get(path) } else { None })?;
    let covers = match (entry.limit, max_seconds) {
        (None, _) => true,
        (Some(have), Some(want)) => have >= want,
        (Some(_), None) => false,
    };
    if entry.len == len && entry.mtime_nanos == mtime_nanos && covers {
        Some(Arc::clone(&entry.index))
    } else {
        None
    }
}

/// Cached variant of [`build_keyframe_index_until`].
///
/// Reuses a previously built index for the same path when the file is unchanged
/// and the cached index already covers `max_seconds`. Returns an `Arc` so
/// callers share one allocation across every segment of a plan.
pub fn build_keyframe_index_cached(
    path: &Path,
    max_seconds: Option<f64>,
) -> Result<Arc<KeyframeIndex>, FrameForgeError> {
    if let Some(index) = cache_get(path, max_seconds) {
        return Ok(index);
    }

    // Fingerprint BEFORE the scan and verify it is unchanged afterwards:
    // a file replaced mid-scan must not be cached under a fingerprint that
    // mixes the old and new versions.
    let fingerprint_before = file_fingerprint(path);
    let index = Arc::new(scan_keyframes(path, max_seconds)?);

    if let Some(fingerprint) = fingerprint_before {
        if file_fingerprint(path) == Some(fingerprint) {
            if let Ok(mut cache) = keyframe_cache().lock() {
                let (len, mtime_nanos) = fingerprint;
                if cache.len() >= KEYFRAME_CACHE_MAX_ENTRIES {
                    cache.clear();
                }
                cache.insert(
                    cache_key(path),
                    CacheEntry {
                        len,
                        mtime_nanos,
                        limit: max_seconds,
                        index: Arc::clone(&index),
                    },
                );
            }
        }
    }

    Ok(index)
}

/// Read packets and collect keyframes for the video stream.
///
/// When `limit` is set the scan stops after the first keyframe at/after the
/// limit, which keeps enough entries for both start- and end-snapping.
fn scan_keyframes(path: &Path, limit: Option<f64>) -> Result<KeyframeIndex, FrameForgeError> {
    ensure_ffmpeg_init()?;

    let mut ictx = ffmpeg_next::format::input(path)
        .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;

    // First pass: find video stream index and its time base
    let mut video_stream_idx: Option<usize> = None;
    let mut time_base: Rational = Rational(1, 1000);
    for stream in ictx.streams() {
        if stream.parameters().medium() == ffmpeg_next::media::Type::Video {
            video_stream_idx = Some(stream.index());
            time_base = stream.time_base();
            break;
        }
    }

    let video_stream_idx =
        video_stream_idx.ok_or_else(|| FrameForgeError::Probe("no video stream found".into()))?;

    let tb_num = time_base.0 as i64;
    let tb_den = time_base.1 as i64;

    let mut entries = Vec::new();
    for (stream, packet) in ictx.packets() {
        if stream.index() != video_stream_idx {
            continue;
        }
        if packet.is_key() {
            // Skip packets whose timestamps are AV_NOPTS_VALUE instead of
            // fabricating PTS 0: `pts()`/`dts()` return None exactly for
            // NOPTS, so a keyframe with neither has no known position.
            let Some(pts) = packet.pts().or_else(|| packet.dts()) else {
                continue;
            };
            // A zero/invalid denominator yields an infinite/NaN factor;
            // skip such entries rather than entering them (Timebase::new
            // would also silently substitute a default scale).
            if tb_den <= 0 || tb_num <= 0 {
                continue;
            }
            let seconds = pts as f64 * (tb_num as f64 / tb_den as f64);
            if !seconds.is_finite() {
                continue;
            }
            entries.push(KeyframeEntry {
                pts: Timestamp::new(pts, Timebase::new(tb_num, tb_den)),
                file_offset: packet.position().max(0) as u64,
            });
            // Keep the first keyframe at/after the limit so end-snapping still
            // has an upper bound, then stop reading.
            if let Some(limit) = limit {
                if seconds > limit {
                    break;
                }
            }
        }
    }

    // Binary search (latest/first) assumes ascending pts. Packets are in decode
    // order, so sort and drop duplicate timestamps defensively.
    entries.sort_by(|a, b| a.pts.to_seconds().total_cmp(&b.pts.to_seconds()));
    entries.dedup_by(|a, b| (a.pts.to_seconds() - b.pts.to_seconds()).abs() < 1e-9);

    Ok(KeyframeIndex { entries })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframe_index_empty() {
        let idx = KeyframeIndex::new();
        assert!(idx.entries.is_empty());
    }

    /// Real-file path for the ignored tests: `FRAMEFORGE_TEST_MEDIA` may
    /// point at the media file itself or at a directory containing
    /// `test-video.mp4`; fallback is the historical `test-media/` default.
    fn ignored_test_media_path() -> PathBuf {
        match std::env::var_os("FRAMEFORGE_TEST_MEDIA") {
            Some(value) if !value.is_empty() => {
                let path = PathBuf::from(value);
                if path.is_dir() {
                    path.join("test-video.mp4")
                } else {
                    path
                }
            }
            _ => PathBuf::from("test-media/test-video.mp4"),
        }
    }

    #[test]
    #[ignore = "requires a real media file (FRAMEFORGE_TEST_MEDIA env var: file or directory containing test-video.mp4; fallback test-media/test-video.mp4); run manually with --ignored"]
    fn probe_real_file() {
        let path = ignored_test_media_path();
        if !path.exists() {
            if std::env::var_os("FRAMEFORGE_TEST_MEDIA").is_some() {
                panic!("FRAMEFORGE_TEST_MEDIA is set but file does not exist: {path:?}");
            }
            return; // env not set, skip silently
        }
        let result = probe(&path).expect("probe should succeed on real file");
        assert!(
            !result.streams.is_empty(),
            "should have at least one stream"
        );
        assert!(!result.format.format_name.is_empty());
        let video = result.streams.iter().find(|s| s.kind == StreamKind::Video);
        assert!(video.is_some(), "should have a video stream");
        let v = video.unwrap();
        assert!(v.width.is_some() && v.height.is_some());
    }

    #[test]
    #[ignore = "requires a real media file (FRAMEFORGE_TEST_MEDIA env var: file or directory containing test-video.mp4; fallback test-media/test-video.mp4); run manually with --ignored"]
    fn build_keyframe_index_real_file() {
        let path = ignored_test_media_path();
        if !path.exists() {
            if std::env::var_os("FRAMEFORGE_TEST_MEDIA").is_some() {
                panic!("FRAMEFORGE_TEST_MEDIA is set but file does not exist: {path:?}");
            }
            return; // env not set, skip silently
        }
        let idx = build_keyframe_index(&path).expect("index build should succeed");
        // Keyframe index may be empty for some files; just ensure it doesn't crash.
        let _ = idx.entries.len();
    }

    fn tb() -> Timebase {
        Timebase::new(1, 1000)
    }

    fn idx_at(seconds: &[i64]) -> KeyframeIndex {
        KeyframeIndex {
            entries: seconds
                .iter()
                .map(|&s| KeyframeEntry {
                    pts: Timestamp::new(s, tb()),
                    file_offset: 0,
                })
                .collect(),
        }
    }

    fn ts(seconds: i64) -> Timestamp {
        Timestamp::new(seconds, tb())
    }

    #[test]
    fn latest_keyframe_at_or_before_binary_search() {
        let idx = idx_at(&[0, 40, 80, 120, 160]);

        // Exact hit.
        assert_eq!(
            idx.latest_keyframe_at_or_before(&ts(80)).map(|k| k.pts),
            Some(ts(80))
        );
        // Between keyframes -> previous keyframe.
        assert_eq!(
            idx.latest_keyframe_at_or_before(&ts(100)).map(|k| k.pts),
            Some(ts(80))
        );
        // Before the first keyframe -> None.
        assert!(idx.latest_keyframe_at_or_before(&ts(-1)).is_none());
        // After the last keyframe -> last keyframe.
        assert_eq!(
            idx.latest_keyframe_at_or_before(&ts(999)).map(|k| k.pts),
            Some(ts(160))
        );
        // Empty index.
        assert!(KeyframeIndex::new()
            .latest_keyframe_at_or_before(&ts(10))
            .is_none());
    }

    #[test]
    fn first_keyframe_at_or_after_binary_search() {
        let idx = idx_at(&[0, 40, 80, 120, 160]);

        assert_eq!(
            idx.first_keyframe_at_or_after(&ts(80)).map(|k| k.pts),
            Some(ts(80))
        );
        assert_eq!(
            idx.first_keyframe_at_or_after(&ts(81)).map(|k| k.pts),
            Some(ts(120))
        );
        assert_eq!(
            idx.first_keyframe_at_or_after(&ts(0)).map(|k| k.pts),
            Some(ts(0))
        );
        // Past the end -> None.
        assert!(idx.first_keyframe_at_or_after(&ts(161)).is_none());
        // Empty index.
        assert!(KeyframeIndex::new()
            .first_keyframe_at_or_after(&ts(0))
            .is_none());
    }

    fn temp_media(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "frameforge_kf_{}_{}_{}.bin",
            name,
            std::process::id(),
            n
        ));
        std::fs::write(&path, b"not a real video").unwrap();
        path
    }

    #[test]
    fn cache_reuses_entry_when_file_unchanged_and_limit_covered() {
        let path = temp_media("reuse");
        let (len, mtime_nanos) = file_fingerprint(&path).expect("fingerprint");
        let shared = Arc::new(idx_at(&[0, 40, 80]));

        keyframe_cache().lock().unwrap().insert(
            path.clone(),
            CacheEntry {
                len,
                mtime_nanos,
                limit: None,
                index: Arc::clone(&shared),
            },
        );

        let cached = cache_get(&path, Some(10.0)).expect("cache hit");
        assert!(Arc::ptr_eq(&cached, &shared));
        // A request for the whole file is also served by a whole-file entry.
        assert!(Arc::ptr_eq(&cache_get(&path, None).unwrap(), &shared));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cache_rejects_entry_built_for_a_shorter_limit() {
        let path = temp_media("limit");
        let (len, mtime_nanos) = file_fingerprint(&path).expect("fingerprint");
        let short = Arc::new(idx_at(&[0, 10]));

        keyframe_cache().lock().unwrap().insert(
            path.clone(),
            CacheEntry {
                len,
                mtime_nanos,
                limit: Some(10.0),
                index: Arc::clone(&short),
            },
        );

        // Requesting more than the cached limit must miss and force a rescan.
        assert!(cache_get(&path, Some(20.0)).is_none());
        // A request within the cached limit is served from cache.
        assert!(Arc::ptr_eq(&cache_get(&path, Some(5.0)).unwrap(), &short));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cache_misses_when_file_changes() {
        let path = temp_media("changed");
        let (len, mtime_nanos) = file_fingerprint(&path).expect("fingerprint");
        let stale = Arc::new(idx_at(&[0]));

        keyframe_cache().lock().unwrap().insert(
            path.clone(),
            CacheEntry {
                len: len + 1,
                mtime_nanos,
                limit: None,
                index: stale,
            },
        );

        // Length mismatch invalidates the entry.
        assert!(cache_get(&path, None).is_none());

        let _ = std::fs::remove_file(&path);
    }
}

/// Validate that `path` is a complete, decodable media file.
pub fn validate_output(
    path: &std::path::Path,
    expected_duration: Option<f64>,
) -> Result<(), FrameForgeError> {
    validate_output_with_audio(path, expected_duration, false)
}

/// Like [`validate_output`] but also requires an audio stream when
/// `require_audio` is true (used to catch exports that silently dropped
/// audio).
pub fn validate_output_with_audio(
    path: &std::path::Path,
    expected_duration: Option<f64>,
    require_audio: bool,
) -> Result<(), FrameForgeError> {
    let meta = std::fs::metadata(path).map_err(FrameForgeError::Io)?;
    if meta.len() < 1024 {
        return Err(FrameForgeError::Probe(format!(
            "output file too small ({} bytes)",
            meta.len()
        )));
    }

    let probe = probe(path)?;
    let has_video = probe
        .streams
        .iter()
        .any(|s| matches!(s.kind, StreamKind::Video));
    if !has_video {
        return Err(FrameForgeError::Probe("output has no video stream".into()));
    }
    if require_audio {
        let has_audio = probe
            .streams
            .iter()
            .any(|s| matches!(s.kind, StreamKind::Audio));
        if !has_audio {
            return Err(FrameForgeError::Probe("output has no audio stream".into()));
        }
    }

    let duration = probe.format.duration_sec.unwrap_or(0.0);
    if !duration.is_finite() || duration <= 0.0 {
        return Err(FrameForgeError::Probe(
            "output duration is not finite".into(),
        ));
    }
    if let Some(expected) = expected_duration {
        if expected > 0.0 {
            let tol = (expected * 0.15).max(1.0);
            if (duration - expected).abs() > tol {
                return Err(FrameForgeError::Probe(format!(
                    "output duration {duration:.3}s differs from expected {expected:.3}s by more than {tol:.3}s"
                )));
            }
        }
    }

    decode_one_frame(path, None)?;
    if duration > 1.0 {
        decode_one_frame(path, Some((duration - 1.0).max(0.0)))?;
    }
    Ok(())
}

fn decode_one_frame(path: &std::path::Path, seek_to: Option<f64>) -> Result<(), FrameForgeError> {
    ensure_ffmpeg_init()?;
    let mut ictx = ffmpeg_next::format::input(path)
        .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;
    let video_stream = ictx
        .streams()
        .best(ffmpeg_next::media::Type::Video)
        .ok_or_else(|| FrameForgeError::Probe("no video stream found".into()))?;
    let stream_index = video_stream.index();
    let dec_ctx = ffmpeg_next::codec::Context::from_parameters(video_stream.parameters())
        .map_err(|e| FrameForgeError::Probe(format!("decoder context failed: {e}")))?;
    let mut decoder = dec_ctx
        .decoder()
        .video()
        .map_err(|e| FrameForgeError::Probe(format!("video decoder failed: {e}")))?;

    if let Some(t) = seek_to {
        let ts = (t * 1_000_000.0) as i64;
        let _ = ictx.seek(ts, i64::MIN..ts);
    }

    for (stream, packet) in ictx.packets() {
        if stream.index() != stream_index {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        let mut frame = ffmpeg_next::frame::Video::empty();
        if decoder.receive_frame(&mut frame).is_ok() {
            return Ok(());
        }
    }
    let _ = decoder.send_eof();
    let mut frame = ffmpeg_next::frame::Video::empty();
    if decoder.receive_frame(&mut frame).is_ok() {
        return Ok(());
    }
    Err(FrameForgeError::Probe("no decodable video frame".into()))
}
