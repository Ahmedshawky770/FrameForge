use crate::state::{CompatibilityInfo, ExportState, ProjectState};
use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, ItemId, Segment, SourceId, TimeRange,
    Timebase, TimelineItem, Timestamp, Track, TrackKind,
};
use frameforge_edit_engine::{plan_export, validate_edl};
use frameforge_export_engine::{
    clear_last_encoder_report, disk_space_free, last_encoder_report, output_format_from_extension,
    split_segment_internal, ExportExecutor, ReencodeExecutor, SmartRenderExecutor,
    StreamCopyExecutor,
};
use serde::{Deserialize, Serialize};
use serde_json::from_str;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{command, State};

/// Timebase used when importing timestamps from the frontend.
///
/// The frontend sends clip `start`/`end` as plain seconds (f64, e.g. `5.5`).
/// We store them in microsecond timebase so they round-trip losslessly for
/// typical millisecond-precision edits while staying i64-compatible.
const IMPORT_TIMEBASE: Timebase = Timebase::new(1, 1_000_000);

/// Minimum free disk space required before starting an export (10 MiB).
const MIN_FREE_BYTES: u64 = 10 * 1024 * 1024;

/// Estimate the output size of an export from probe metadata instead of the
/// (much larger) source file size, so the disk-space precheck does not reject
/// exports that would comfortably fit.
fn estimate_export_bytes(edl: &Edl) -> u64 {
    let mut total = 0u64;
    for c in &edl.clips {
        let duration: f64 = c
            .segments
            .iter()
            .map(|s| (s.range.end.to_seconds() - s.range.start.to_seconds()).max(0.0))
            .sum();
        let (br, src_size) = frameforge_media_probe::probe(&c.path)
            .map(|p| {
                (
                    p.format.bit_rate.unwrap_or(0) as f64,
                    std::fs::metadata(&c.path).map(|m| m.len()).unwrap_or(0),
                )
            })
            .unwrap_or((
                0.0,
                std::fs::metadata(&c.path).map(|m| m.len()).unwrap_or(0),
            ));
        let est = if br > 0.0 && duration > 0.0 {
            (br / 8.0 * duration * 1.1) as u64
        } else {
            // Fall back to the source size when no bitrate is available.
            src_size
        };
        total += est.max(MIN_FREE_BYTES);
    }
    total.max(MIN_FREE_BYTES)
}

// ---------------------------------------------------------------------------
// Import DTOs
//
// The core `Edl` types use `Timestamp { value: i64, tb: Timebase }` and
// `ExportMode`/`Container` enums whose serde representation is PascalCase
// ("StreamCopy", "Mp4"). The frontend sends plain seconds (f64) and lowercase
// strings ("stream-copy", "mp4"). These DTOs bridge the gap so `project_export`
// accepts the frontend payload directly instead of failing serde deserialization.
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Serialize)]
pub struct ImportEdl {
    pub version: u32,
    pub clips: Vec<ImportClip>,
    pub tracks: Vec<ImportTrack>,
    pub export: ImportExportSettings,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ImportClip {
    pub id: u64,
    pub path: String,
    pub segments: Vec<ImportSegment>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ImportSegment {
    /// Start time in seconds (f64), inclusive.
    pub start: f64,
    /// End time in seconds (f64), exclusive.
    pub end: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ImportTrack {
    pub kind: String, // "video" | "audio" | "subtitle"
    pub enabled: bool,
    pub index: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ImportExportSettings {
    pub mode: String, // "stream-copy" | "reencode"
    pub preset: String,
    pub container: String, // "mp4" | "mkv" | "ts"
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps_num: Option<u32>,
    pub fps_den: Option<u32>,
    pub audio_sample_rate: Option<u32>,
    pub audio_channels: Option<u32>,
    pub destination: String,
}

impl ImportEdl {
    /// Convert the import DTO into a core `Edl`, validating segment ranges.
    pub fn into_edl(self) -> Result<Edl, String> {
        let mut clips = Vec::with_capacity(self.clips.len());
        for (clip_idx, clip) in self.clips.into_iter().enumerate() {
            let mut segments = Vec::with_capacity(clip.segments.len());
            for (seg_idx, seg) in clip.segments.into_iter().enumerate() {
                if seg.end <= seg.start {
                    return Err(format!(
                        "clip {} segment {}: end ({}) must be after start ({})",
                        clip_idx, seg_idx, seg.end, seg.start
                    ));
                }
                segments.push(Segment {
                    range: TimeRange::new(
                        seconds_to_timestamp(seg.start),
                        seconds_to_timestamp(seg.end),
                    ),
                    source_id: SourceId(clip.id),
                });
            }
            clips.push(Clip {
                id: SourceId(clip.id),
                path: PathBuf::from(clip.path),
                segments,
            });
        }

        let mode = match self.export.mode.to_lowercase().as_str() {
            "stream-copy" => ExportMode::StreamCopy,
            "reencode" => ExportMode::Reencode,
            other => return Err(format!("unknown export mode: {other}")),
        };

        let container = match self.export.container.to_lowercase().as_str() {
            "mp4" => Container::Mp4,
            "mkv" => Container::Mkv,
            "ts" => Container::Ts,
            other => return Err(format!("unknown container: {other}")),
        };

        let mut tracks: Vec<Track> = self
            .tracks
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let kind = match t.kind.to_lowercase().as_str() {
                    "video" => TrackKind::Video,
                    "audio" => TrackKind::Audio,
                    "subtitle" => TrackKind::Subtitle,
                    other => return Err(format!("unknown track kind: {other}")),
                };
                Ok(Track {
                    kind: kind.clone(),
                    enabled: t.enabled,
                    index: t.index.or(Some(i as u32)),
                    name: format!("Track {}", i + 1),
                    height: if matches!(kind, TrackKind::Video) {
                        80.0
                    } else {
                        60.0
                    },
                    muted: false,
                    solo: false,
                    locked: false,
                    items: Vec::new(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;

        // Derive video-track timeline items from clip segments.  Each segment
        // becomes one TimelineItem placed back-to-back on the timeline so that
        // validate_edl / plan_export see enabled items and can compute cut
        // points.  The source_range keeps the original source in/out points;
        // timeline_start accumulates so items do not overlap.
        if let Some(video_track) = tracks
            .iter_mut()
            .find(|t| matches!(t.kind, TrackKind::Video))
        {
            let mut timeline_cursor = 0.0f64;
            for clip in &clips {
                for seg in &clip.segments {
                    let dur = seg.range.duration_seconds();
                    video_track.items.push(TimelineItem {
                        id: ItemId::default(),
                        source_id: clip.id,
                        name: clip
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "clip".into()),
                        path: clip.path.clone(),
                        source_range: seg.range,
                        timeline_start: seconds_to_timestamp(timeline_cursor),
                        track_index: video_track.index.unwrap_or(0),
                        transition_in: None,
                        transition_out: None,
                        volume: 1.0,
                        opacity: 1.0,
                        enabled: true,
                        locked: false,
                    });
                    timeline_cursor += dur;
                }
            }
        }

        let export = ExportSettings {
            mode,
            preset: self.export.preset,
            container,
            vcodec: self.export.vcodec,
            acodec: self.export.acodec,
            width: self.export.width,
            height: self.export.height,
            fps_num: self.export.fps_num,
            fps_den: self.export.fps_den,
            audio_sample_rate: self.export.audio_sample_rate,
            audio_channels: self.export.audio_channels,
            destination: PathBuf::from(self.export.destination),
        };

        Ok(Edl {
            version: self.version,
            clips,
            tracks,
            export,
        })
    }
}

/// Convert seconds (f64) to a `Timestamp` in the import timebase.
fn seconds_to_timestamp(seconds: f64) -> Timestamp {
    Timestamp::from_seconds(seconds, IMPORT_TIMEBASE)
}

/// True when the UI encoder preference asks for a pure stream copy.
fn is_copy_pref(pref: &str) -> bool {
    pref.trim().eq_ignore_ascii_case("copy")
}

/// True when the encoder preference can drive smart rendering (copying
/// H.264 GOPs, re-encoding only boundaries). Any H.264 encoder qualifies
/// — the boundary encoder resolves and, when its parameter sets cannot
/// match the source, the engine itself falls back to a full re-encode.
/// Only non-H.264 codecs (HEVC/AV1) are excluded, since copied H.264
/// GOPs cannot share a stream with them. Unknown preferences resolve to
/// software H.264 in the engine, so they qualify as well.
fn is_h264_smart_pref(pref: &str) -> bool {
    !matches!(
        pref.trim().to_lowercase().as_str(),
        "x265" | "h265" | "hevc" | "libx265" | "svtav1" | "av1" | "libsvtav1"
    )
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[command]
pub async fn project_compatibility(clip_paths: Vec<String>) -> Result<CompatibilityInfo, String> {
    // Probe each clip directly (no fabricated 1s durations or placeholder
    // timeline items): analyze_compatibility_paths probes every file once and
    // compares the real video-stream parameters (codec/profile/resolution/fps/
    // timebase/pix_fmt/audio). Missing files or files without a video stream
    // surface as an error naming the offending path.
    // Runs on the blocking thread pool so ffmpeg probing does not starve the
    // async runtime (P1d).
    let paths: Vec<PathBuf> = clip_paths.into_iter().map(PathBuf::from).collect();

    let report = tokio::task::spawn_blocking(move || {
        frameforge_edit_engine::analyze_compatibility_paths(&paths)
    })
    .await
    .map_err(|e| format!("compatibility task failed: {e}"))?
    .map_err(|e| e.to_string())?;

    Ok(CompatibilityInfo {
        lossless_possible: report.lossless_possible,
        reasons: report.reasons,
        alternative: report.alternative,
    })
}

#[command]
pub async fn project_save(edl_json: String, path: String) -> Result<(), String> {
    std::fs::write(&path, edl_json).map_err(|e| e.to_string())
}

#[command]
pub async fn project_load(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|e| e.to_string())
}

/// Robust "same file" check used to prevent an export from overwriting one of
/// its own inputs. Combines canonicalization, normalized (case-insensitive,
/// separator-insensitive) string comparison and, when both paths exist, an
/// inode/device comparison so that hardlinks/aliases are also caught.
fn same_path(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        if ca == cb {
            return true;
        }
    }
    fn norm(p: &Path) -> String {
        p.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    }
    if norm(a) == norm(b) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            if ma.dev() == mb.dev() && ma.ino() == mb.ino() {
                return true;
            }
        }
    }
    false
}

/// Run an export with progress reporting, cancellation support and a
/// disk-space precheck.
///
/// Runs the blocking ffmpeg pipeline on `tokio::task::spawn_blocking` so the
/// async command does not starve the runtime while ffmpeg is working. Progress
/// and cancellation are shared via [`ExportState`] so the frontend can poll
/// [`project_export_progress`] and abort with [`project_export_cancel`].
#[command]
pub async fn project_export(
    export_state: State<'_, Arc<Mutex<ExportState>>>,
    edl_json: String,
    output_path: String,
    encoder_pref: String,
    quality_preset: String,
) -> Result<(), String> {
    // 1. Parse EDL using the import DTO (accepts f64 seconds from the frontend).
    let import_edl: ImportEdl =
        from_str(&edl_json).map_err(|e| format!("edl parse failed: {e}"))?;
    let mut edl = import_edl.into_edl()?;
    // Sync preset/container/destination with the values actually applied by
    // the executors (command parameters / destination extension) so
    // plan_export never sees settings the export would ignore.
    edl.export.preset = quality_preset.clone();
    edl.export.destination = PathBuf::from(&output_path);
    if let Some(c) = Container::from_extension(
        PathBuf::from(&output_path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
    ) {
        edl.export.container = c;
    }

    // 2. Validate the EDL (non-overlapping segments, monotonic times).
    validate_edl(&edl).map_err(|e| e.to_string())?;

    eprintln!(
        "[export] start output={} clips={} encoder={}",
        output_path,
        edl.clips.len(),
        encoder_pref
    );

    let mut dest = PathBuf::from(&output_path);
    if output_format_from_extension(&dest).is_none() {
        dest = dest.with_extension("mp4");
    }

    // Guard: never overwrite an input source file with its own output.
    for c in &edl.clips {
        if same_path(&dest, &c.path) {
            return Err("output path must not overwrite an input source file".into());
        }
    }

    // 3. Disk-space precheck: estimate required free space from the input/output
    // size (sum of source clip sizes) instead of a fixed 10 MiB threshold.
    let estimated_bytes = estimate_export_bytes(&edl);
    let required_bytes = estimated_bytes.max(MIN_FREE_BYTES);
    let free_bytes = disk_space_free(&dest).map_err(|e| format!("disk space check failed: {e}"))?;
    if free_bytes < required_bytes {
        return Err(format!(
            "insufficient disk space: {} bytes free (need at least {})",
            free_bytes, required_bytes
        ));
    }

    // 4-7. Run plan_export (blocking: probe + keyframe index) plus the ffmpeg
    // pipeline on the blocking thread pool so probing never starves the async
    // runtime (P1d). Reject concurrent exports via `begin_export` guard
    // (P1e); the guard clears `in_flight` on drop.
    let state_arc = Arc::clone(&*export_state);
    let _guard = crate::ExportState::begin_export(&state_arc)?;
    let cancel_token = {
        let s = state_arc.lock().map_err(|e| e.to_string())?;
        s.cancel.clone()
    };

    eprintln!(
        "[export-delete-ranges] start output={} encoder={}",
        output_path, encoder_pref
    );

    let encoder_label = tokio::task::spawn_blocking(move || -> Result<String, String> {
        // 4. Plan the export (keyframe snapping + compatibility analysis).
        let plan = plan_export(&edl).map_err(|e| e.to_string())?;
        println!(
            "Export plan: lossless={}, segments={}, clips={}",
            plan.merge_plan.lossless,
            plan.segments.len(),
            edl.clips.len()
        );

        // 5. Reset progress and encoder report for a fresh run.
        clear_last_encoder_report();
        let is_mp4 = matches!(
            output_format_from_extension(&dest),
            Some("mp4") | Some("mov")
        );
        let is_mkv = matches!(output_format_from_extension(&dest), Some("matroska"));
        let is_ts = matches!(output_format_from_extension(&dest), Some("mpegts"));
        // TS sources carry ADTS audio that cannot be stream-copied into MP4/MOV
        // without a bitstream filter; force the smart path (video copy + audio
        // transcode) so audio survives conversion to MP4.
        let source_is_ts = edl.clips.iter().any(|c| {
            c.path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| {
                    e.eq_ignore_ascii_case("ts")
                        || e.eq_ignore_ascii_case("mts")
                        || e.eq_ignore_ascii_case("m2ts")
                })
                .unwrap_or(false)
        });
        let use_smart = plan.merge_plan.video_copy_compatible && is_h264_smart_pref(&encoder_pref);
        let smart_container = is_mp4 || is_mkv || is_ts;
        // Stream-copying non-AAC audio (MP2/AC3/...) into MP4/MOV produces
        // files many players cannot decode; force a transcode in that case.
        let audio_copy_safe = if is_mp4 || is_mkv {
            edl.clips
                .iter()
                .all(|c| match frameforge_media_probe::probe(&c.path) {
                    Ok(p) => p
                        .streams
                        .iter()
                        .filter(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio))
                        .all(|s| {
                            s.codec.eq_ignore_ascii_case("aac")
                                || s.codec.eq_ignore_ascii_case("mp3")
                        }),
                    Err(e) => {
                        eprintln!(
                            "audio probe failed for {}: {e}; forcing transcode",
                            c.path.display()
                        );
                        false
                    }
                })
        } else {
            true
        };

        // 6. Run the blocking ffmpeg pipeline.
        let (
            target_width,
            target_height,
            target_fps_num,
            target_fps_den,
            target_audio_rate,
            target_audio_channels,
        ) = (
            edl.export.width,
            edl.export.height,
            edl.export.fps_num,
            edl.export.fps_den,
            edl.export.audio_sample_rate,
            edl.export.audio_channels,
        );

        let clips = edl.clips.clone();
        let encoder_pref = encoder_pref.clone();
        let quality_preset = quality_preset.clone();

        let progress = move |p: f32| {
            if let Ok(s) = state_arc.lock() {
                s.progress.store(p.to_bits(), Ordering::Relaxed);
            }
        };

        let result = if plan.merge_plan.lossless
            && is_copy_pref(&encoder_pref)
            && edl.clips.len() == 1
            && !(source_is_ts && (is_mp4 || is_mkv))
            && audio_copy_safe
        {
            let mut executor = StreamCopyExecutor::new(clips, dest.clone());
            executor
                .run(&plan, &progress, &cancel_token)
                .map_err(|e| e.to_string())
        } else if smart_container && use_smart {
            frameforge_export_engine::set_last_encoder_report(
                frameforge_export_engine::EncoderReport {
                    requested: encoder_pref.clone(),
                    encoder: "smart copy (copy GOPs + boundary re-encode)".to_string(),
                    hardware: false,
                    fallback_reason: None,
                },
            );
            let mut executor = SmartRenderExecutor::new(
                clips.clone(),
                dest.clone(),
                encoder_pref.clone(),
                quality_preset.clone(),
            )
            .with_avc3(true)
            .with_normalization(
                target_width,
                target_height,
                target_fps_num,
                target_fps_den,
                None,
                target_audio_rate,
                target_audio_channels,
            );
            match executor.run(&plan, &progress, &cancel_token) {
                Ok(()) => Ok(()),
                Err(e) => {
                    // Do not attempt a (doomed) full re-encode when the failure
                    // is a non-recoverable disk-space shortage.
                    if e.to_string().contains("insufficient disk space")
                        || e.to_string().contains("export cancelled")
                    {
                        return Err(e.to_string());
                    }
                    // Honor an explicit "Copy" selection: do not silently
                    // turn a copy failure into a full-video re-encode. Surface
                    // the original cause so the user can act on it.
                    if is_copy_pref(&encoder_pref) {
                        let snapped: Vec<String> = plan
                            .segments
                            .iter()
                            .map(|seg| {
                                if seg.cut_points.len() >= 2 {
                                    format!(
                                        "{:.3}..{:.3}",
                                        seg.cut_points[0].to_seconds(),
                                        seg.cut_points[1].to_seconds()
                                    )
                                } else {
                                    format!(
                                        "{:.3}..{:.3}",
                                        seg.range.start.to_seconds(),
                                        seg.range.end.to_seconds()
                                    )
                                }
                            })
                            .collect();
                        return Err(format!(
                            "smart copy failed (video not re-encoded): {e}; keyframe-snapped cuts: [{}]; try Smart mode",
                            snapped.join(", ")
                        ));
                    }
                    eprintln!("smart render failed ({e}); falling back to full re-encode");
                    clear_last_encoder_report();
                    let mut fallback =
                        SmartRenderExecutor::new(clips, dest.clone(), encoder_pref, quality_preset)
                            .with_avc3(true)
                            .with_normalization(
                                target_width,
                                target_height,
                                target_fps_num,
                                target_fps_den,
                                None,
                                target_audio_rate,
                                target_audio_channels,
                            )
                            .with_force_reencode(true);
                    fallback
                        .run(&plan, &progress, &cancel_token)
                        .map_err(|e2| format!("smart copy failed ({e}); full re-encode fallback also failed ({e2})"))
                }
            }
        } else if smart_container {
            let mut executor =
                SmartRenderExecutor::new(clips, dest.clone(), encoder_pref, quality_preset)
                    .with_avc3(true)
                    .with_normalization(
                        target_width,
                        target_height,
                        target_fps_num,
                        target_fps_den,
                        None,
                        target_audio_rate,
                        target_audio_channels,
                    )
                    .with_force_reencode(true);
            executor
                .run(&plan, &progress, &cancel_token)
                .map_err(|e| e.to_string())
        } else {
            let mut executor =
                ReencodeExecutor::new(clips, dest.clone(), encoder_pref, quality_preset)
                    .with_normalization(
                        target_width,
                        target_height,
                        target_fps_num,
                        target_fps_den,
                        None,
                        target_audio_rate,
                        target_audio_channels,
                    );
            executor
                .run(&plan, &progress, &cancel_token)
                .map_err(|e| e.to_string())
        };

        result?;

        // Post-write integrity gate: never report success for a corrupt/partial file.
        let expected_duration: f64 = plan
            .segments
            .iter()
            .map(|s| (s.range.end.to_seconds() - s.range.start.to_seconds()).max(0.0))
            .sum();
        let require_audio = edl.clips.iter().any(|c| {
            frameforge_media_probe::probe(&c.path)
                .map(|p| {
                    p.streams
                        .iter()
                        .any(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio))
                })
                .unwrap_or(false)
        });
        if let Err(e) = frameforge_media_probe::validate_output_with_audio(
            &dest,
            Some(expected_duration),
            require_audio,
        ) {
            // Keep the output file for inspection instead of silently deleting it;
            // report the validation failure to the caller so the UI can show it.
            eprintln!("[export] validation failed (file kept): {e}");
            return Err(e.to_string());
        }

        // 7. Record which encoder actually ran so the UI can show it.
        match last_encoder_report() {
            Some(report) => match report.fallback_reason {
                Some(reason) => Ok(format!("{} ({reason})", report.encoder)),
                None => Ok(report.encoder),
            },
            None => Ok("copy (lossless stream copy)".to_string()),
        }
    })
    .await
    .map_err(|e| format!("export task failed: {e}"))??;

    eprintln!(
        "[export] done output={} encoder={}",
        output_path, encoder_label
    );
    {
        let mut s = export_state.lock().map_err(|e| e.to_string())?;
        s.last_encoder = Some(encoder_label);
    }

    Ok(())
}

/// A per-range additional audio-delay (seconds) sent from the frontend.
#[derive(Debug, Deserialize, Serialize)]
pub struct SyncRangeDto {
    pub start: f64,
    pub end: f64,
    pub offset: f64,
}

/// Export with the audio-sync plan baked into the output file (global + per-range
/// offsets) via the smart renderer: video GOPs are stream-copied/remuxed
/// and only the audio is re-encoded/shifted to apply the delays (boundary
/// GOPs re-encoded as needed by smart render). Playback is unaffected;
/// only the exported file changes.
#[command]
#[allow(clippy::too_many_arguments)]
pub async fn project_export_with_sync(
    export_state: State<'_, Arc<Mutex<ExportState>>>,
    edl_json: String,
    output_path: String,
    encoder_pref: String,
    quality_preset: String,
    sync_global: f64,
    sync_ranges: Vec<SyncRangeDto>,
    _apply_global_to_export: Option<bool>,
) -> Result<(), String> {
    let import_edl: ImportEdl =
        from_str(&edl_json).map_err(|e| format!("edl parse failed: {e}"))?;
    let mut edl = import_edl.into_edl()?;
    // Sync preset/container/destination with the values actually applied by
    // the executors (command parameters / destination extension) so
    // plan_export never sees settings the export would ignore.
    edl.export.preset = quality_preset.clone();
    edl.export.destination = PathBuf::from(&output_path);
    if let Some(c) = Container::from_extension(
        PathBuf::from(&output_path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
    ) {
        edl.export.container = c;
    }
    validate_edl(&edl).map_err(|e| e.to_string())?;

    eprintln!(
        "[export-sync] start output={} clips={} encoder={}",
        output_path,
        edl.clips.len(),
        encoder_pref
    );

    // Validate sync_global is finite.
    if !sync_global.is_finite() {
        return Err(format!("sync_global must be finite, got {sync_global}"));
    }

    let mut dest = PathBuf::from(&output_path);
    if output_format_from_extension(&dest).is_none() {
        dest = dest.with_extension("mp4");
    }

    // Guard: never overwrite an input source file with its own output.
    for c in &edl.clips {
        if same_path(&dest, &c.path) {
            return Err("output path must not overwrite an input source file".into());
        }
    }

    let estimated_bytes = estimate_export_bytes(&edl);
    let required_bytes = estimated_bytes.max(MIN_FREE_BYTES);
    let free_bytes = disk_space_free(&dest).map_err(|e| format!("disk space check failed: {e}"))?;
    if free_bytes < required_bytes {
        return Err(format!(
            "insufficient disk space: {} bytes free (need at least {})",
            free_bytes, required_bytes
        ));
    }

    // Sync ranges are authored on the source timeline of the file being
    // corrected; the engine maps them through the planned segments onto
    // the output timeline. They therefore cannot describe several source
    // files at once — the same source second in a different file is a
    // different moment. (A global-only plan has no ranges and is fine.)
    if sync_ranges.iter().any(|r| r.offset.abs() > 1e-6) {
        let mut source_paths: Vec<&std::path::PathBuf> = Vec::new();
        for clip in &edl.clips {
            if !source_paths.contains(&&clip.path) {
                source_paths.push(&clip.path);
            }
        }
        if source_paths.len() > 1 {
            return Err(
                "sync ranges apply to a single source file; remove clips from other files \
                 before exporting with sync"
                    .to_string(),
            );
        }
    }

    // Validate sync ranges: start < end, start >= 0, no overlaps. There is
    // deliberately no check against the total *output* duration: with a
    // trimmed export the source and output timelines differ (segment
    // [60, 90] -> output [0, 30]), and the engine intersects each range
    // with the exported segments. A range outside every exported segment
    // applies nowhere.
    let mut sorted_ranges: Vec<(f64, f64, f64)> = sync_ranges
        .iter()
        .map(|r| (r.start, r.end, r.offset))
        .collect();
    sorted_ranges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (i, (start, end, _offset)) in sorted_ranges.iter().enumerate() {
        if start.is_nan() || end.is_nan() || !start.is_finite() || !end.is_finite() {
            return Err(format!(
                "sync range #{}: start/end must be finite numbers",
                i + 1
            ));
        }
        if *start < 0.0 {
            return Err(format!(
                "sync range #{}: start ({}) must be >= 0",
                i + 1,
                start
            ));
        }
        if *end <= *start {
            return Err(format!(
                "sync range #{}: end ({}) must be > start ({})",
                i + 1,
                end,
                start
            ));
        }
        if i > 0 {
            let (prev_start, prev_end, _) = sorted_ranges[i - 1];
            if *start < prev_end - 1e-6 {
                return Err(format!(
                    "sync range #{} [{:.3}, {:.3}] overlaps previous range [{:.3}, {:.3}]",
                    i + 1,
                    start,
                    end,
                    prev_start,
                    prev_end
                ));
            }
        }
    }

    // Apply the global audio sync offset to the exported file only when the
    // "apply global to export" option is enabled; otherwise only per-range
    // offsets are baked in (syncGlobal is set to 0).
    let apply_global = _apply_global_to_export.unwrap_or(false);
    let sync_global_val = if apply_global { sync_global } else { 0.0 };

    let sync_plan = frameforge_export_engine::SyncPlan {
        global: sync_global_val,
        ranges: sync_ranges
            .into_iter()
            .map(|r| frameforge_export_engine::SyncRange {
                start: r.start,
                end: r.end,
                offset: r.offset,
            })
            .collect(),
    };

    // Run plan_export (blocking: probe + keyframe index) plus the ffmpeg
    // pipeline on the blocking thread pool (P1d). Reject concurrent exports
    // via `begin_export` guard (P1e); the guard clears `in_flight` on drop.
    let state_arc = Arc::clone(&*export_state);
    let _guard = crate::ExportState::begin_export(&state_arc)?;
    let cancel_token = {
        let s = state_arc.lock().map_err(|e| e.to_string())?;
        s.cancel.clone()
    };

    let encoder_label = tokio::task::spawn_blocking(move || -> Result<String, String> {
        // Plan the export (keyframe snapping + compatibility analysis).
        let plan = plan_export(&edl).map_err(|e| e.to_string())?;

        clear_last_encoder_report();

        let (
            target_width,
            target_height,
            target_fps_num,
            target_fps_den,
            target_audio_rate,
            target_audio_channels,
        ) = (
            edl.export.width,
            edl.export.height,
            edl.export.fps_num,
            edl.export.fps_den,
            edl.export.audio_sample_rate,
            edl.export.audio_channels,
        );
        let clips = edl.clips.clone();
        let progress = move |p: f32| {
            if let Ok(s) = state_arc.lock() {
                s.progress.store(p.to_bits(), Ordering::Relaxed);
            }
        };
        // Non-H.264 preferences cannot smart-copy H.264 GOPs: go straight
        // to a full re-encode (still with the sync plan applied to the
        // re-encoded audio). H.264 preferences try smart copy first and
        // fall back to full re-encode when the source is unsupported,
        // mirroring `project_export`.
        let force = !is_h264_smart_pref(&encoder_pref);
        let mut executor = SmartRenderExecutor::new(
            clips.clone(),
            dest.clone(),
            encoder_pref.clone(),
            quality_preset.clone(),
        )
        .with_normalization(
            target_width,
            target_height,
            target_fps_num,
            target_fps_den,
            None,
            target_audio_rate,
            target_audio_channels,
        )
        .with_force_reencode(force)
        .with_audio_sync(Some(sync_plan.clone()));
        match executor.run(&plan, &progress, &cancel_token) {
            Ok(()) => {}
            Err(frameforge_core_types::FrameForgeError::SmartRenderUnsupported(reason))
                if !force =>
            {
                eprintln!(
                    "smart render unsupported ({reason}); falling back to full re-encode with sync"
                );
                clear_last_encoder_report();
                let mut fallback =
                    SmartRenderExecutor::new(clips, dest.clone(), encoder_pref, quality_preset)
                        .with_normalization(
                            target_width,
                            target_height,
                            target_fps_num,
                            target_fps_den,
                            None,
                            target_audio_rate,
                            target_audio_channels,
                        )
                        .with_force_reencode(true)
                        .with_audio_sync(Some(sync_plan));
                fallback
                    .run(&plan, &progress, &cancel_token)
                    .map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }

        // Post-write integrity gate.
        let expected_duration: f64 = plan
            .segments
            .iter()
            .map(|s| (s.range.end.to_seconds() - s.range.start.to_seconds()).max(0.0))
            .sum();
        let require_audio = edl.clips.iter().any(|c| {
            frameforge_media_probe::probe(&c.path)
                .map(|p| {
                    p.streams
                        .iter()
                        .any(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio))
                })
                .unwrap_or(false)
        });
        if let Err(e) = frameforge_media_probe::validate_output_with_audio(
            &dest,
            Some(expected_duration),
            require_audio,
        ) {
            let _ = std::fs::remove_file(&dest);
            return Err(e.to_string());
        }

        // Record which encoder actually ran.
        match last_encoder_report() {
            Some(report) => match report.fallback_reason {
                Some(reason) => Ok(format!("{} ({reason})", report.encoder)),
                None => Ok(report.encoder),
            },
            None => Ok("re-encode (audio sync)".to_string()),
        }
    })
    .await
    .map_err(|e| format!("export task failed: {e}"))??;

    eprintln!(
        "[export] done output={} encoder={}",
        output_path, encoder_label
    );
    {
        let mut s = export_state.lock().map_err(|e| e.to_string())?;
        s.last_encoder = Some(encoder_label);
    }

    Ok(())
}

/// Abort the currently running export (if any).
#[command]
pub async fn project_export_cancel(
    export_state: State<'_, Arc<Mutex<ExportState>>>,
) -> Result<(), String> {
    let s = export_state.lock().map_err(|e| e.to_string())?;
    s.cancel.cancel();
    Ok(())
}
#[command]
pub async fn project_export_progress(
    export_state: State<'_, Arc<Mutex<ExportState>>>,
) -> Result<f32, String> {
    let s = export_state.lock().map_err(|e| e.to_string())?;
    Ok(f32::from_bits(s.progress.load(Ordering::Relaxed)))
}

/// Describe the encoder used by the most recent export, if any.
#[command]
pub async fn project_export_encoder(
    export_state: State<'_, Arc<Mutex<ExportState>>>,
) -> Result<Option<String>, String> {
    let s = export_state.lock().map_err(|e| e.to_string())?;
    Ok(s.last_encoder.clone())
}

/// Open a save file dialog for choosing the export destination.
#[command]
pub async fn save_file_dialog() -> Result<Option<String>, String> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter("Video", &["mp4", "mkv", "webm", "mov", "ts", "avi"])
        .add_filter("All", &["*"])
        .set_file_name("output.mp4")
        .save_file()
        .await;
    Ok(file.map(|f| {
        let mut p = f.path().to_string_lossy().to_string();
        let path = std::path::Path::new(&p);
        let has_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| !e.is_empty())
            .unwrap_or(false);
        if !has_ext {
            p.push_str(".mp4");
        }
        p
    }))
}

/// Open a save file dialog for choosing the project save location.
#[command]
pub async fn save_project_dialog() -> Result<Option<String>, String> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter("FrameForge Project", &["json"])
        .add_filter("All", &["*"])
        .set_file_name("project.json")
        .save_file()
        .await;
    Ok(file.map(|f| f.path().to_string_lossy().to_string()))
}

/// Open a file dialog for choosing a project to load.
#[command]
pub async fn load_project_dialog() -> Result<Option<String>, String> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter("FrameForge Project", &["json"])
        .add_filter("All", &["*"])
        .pick_file()
        .await;
    Ok(file.map(|f| f.path().to_string_lossy().to_string()))
}

#[command]
pub async fn open_file_dialog() -> Result<Option<String>, String> {
    let files = rfd::AsyncFileDialog::new()
        .add_filter("Video", &["mp4", "mkv", "webm", "mov", "ts", "avi"])
        .add_filter("All", &["*"])
        .pick_file()
        .await;
    Ok(files.map(|f| f.path().to_string_lossy().to_string()))
}

/// Open a multi-file dialog for choosing one or more video files (merge workflow).
#[command]
pub async fn open_video_files_dialog() -> Result<Option<Vec<String>>, String> {
    let files = rfd::AsyncFileDialog::new()
        .add_filter("Video", &["mp4", "mkv", "webm", "mov", "ts", "avi"])
        .add_filter("All", &["*"])
        .pick_files()
        .await;
    Ok(files.map(|files| {
        files
            .iter()
            .map(|f| f.path().to_string_lossy().to_string())
            .collect()
    }))
}

/// Open a folder dialog for choosing an output directory (convert workflow).
#[command]
pub async fn open_folder_dialog() -> Result<Option<String>, String> {
    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
    Ok(folder.map(|f| f.path().to_string_lossy().to_string()))
}

/// Probe a media file and return its duration in seconds.
#[command]
pub async fn media_probe_duration(path: String) -> Result<Option<f64>, String> {
    let path = PathBuf::from(&path);
    tokio::task::spawn_blocking(move || {
        frameforge_media_probe::probe(&path)
            .map(|r| r.format.duration_sec)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("probe task failed: {e}"))?
}

#[tauri::command]
pub async fn convert_last_report() -> Result<String, String> {
    if let Some(r) = frameforge_export_engine::last_ts_to_mp4_report() {
        let reason = r.fallback_reason.clone().unwrap_or_else(|| "none".into());
        let warn = r.container_warning.clone().unwrap_or_else(|| "none".into());
        Ok(format!(
            "mode: {}; encoder: {}; duration: {:.2}s; speed: {:.2}x; reason: {}; warning: {}",
            r.mode, r.encoder, r.duration_sec, r.speed_x, reason, warn
        ))
    } else {
        Ok("no report".into())
    }
}

#[tauri::command]
pub async fn convert_probe_plan(path: String) -> Result<String, String> {
    let path = PathBuf::from(&path);
    tokio::task::spawn_blocking(move || {
        let probed = frameforge_media_probe::probe(&path).map_err(|e| e.to_string())?;
        let is_ts = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                e.eq_ignore_ascii_case("ts")
                    || e.eq_ignore_ascii_case("mts")
                    || e.eq_ignore_ascii_case("m2ts")
            })
            .unwrap_or(false);
        let mut video = "none".to_string();
        let mut audio = "none".to_string();
        let mut dropped = 0usize;
        for st in &probed.streams {
            match st.kind {
                frameforge_media_probe::StreamKind::Video => {
                    let codec = st.codec.to_lowercase();
                    let plan = if codec.contains("h264") {
                        "smart-copy (boundary GOPs may be re-encoded)"
                    } else {
                        "re-encode to H.264"
                    };
                    video = format!("{} -> {}", st.codec, plan);
                }
                frameforge_media_probe::StreamKind::Audio => {
                    let codec = st.codec.to_lowercase();
                    // TS audio is always transcoded to AAC when targeting MP4,
                    // even when the source codec is already AAC (ADTS handling).
                    let plan = if is_ts {
                        "re-encode to AAC"
                    } else if codec.contains("aac") {
                        "copy (if compatible)"
                    } else {
                        "re-encode to AAC"
                    };
                    audio = format!("{} -> {}", st.codec, plan);
                }
                _ => dropped += 1,
            }
        }
        Ok(format!(
            "video: {}; audio: {}; dropped streams: {}",
            video, audio, dropped
        ))
    })
    .await
    .map_err(|e| format!("probe task failed: {e}"))?
}

#[command]
#[allow(clippy::too_many_arguments)]
pub async fn project_export_delete_ranges(
    export_state: State<'_, Arc<Mutex<ExportState>>>,
    source_path: String,
    duration: f64,
    delete_ranges: Vec<(f64, f64)>,
    output_path: String,
    encoder_pref: String,
    quality_preset: String,
) -> Result<(), String> {
    if source_path.is_empty() {
        return Err("source_path is empty — load a video first".into());
    }
    if duration <= 0.0 {
        return Err("duration must be greater than zero".into());
    }

    // Sort and merge overlapping delete ranges.
    let mut ranges: Vec<(f64, f64)> = delete_ranges
        .iter()
        .filter(|(s, e)| e > s && *s >= 0.0 && *e <= duration)
        .cloned()
        .collect();
    ranges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (s, e) in ranges {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    // Build keep intervals.
    let mut keeps: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0f64;
    for (s, e) in &merged {
        if *s > cursor {
            keeps.push((cursor, *s));
        }
        cursor = cursor.max(*e);
    }
    if cursor < duration {
        keeps.push((cursor, duration));
    }
    if keeps.is_empty() {
        return Err("Export failed: all ranges deleted — nothing remains to export".into());
    }

    let source_id = SourceId(1);
    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: source_id,
            path: PathBuf::from(&source_path),
            segments: keeps
                .iter()
                .map(|&(s, e)| Segment {
                    range: TimeRange::new(
                        Timestamp::from_seconds(s, IMPORT_TIMEBASE),
                        Timestamp::from_seconds(e, IMPORT_TIMEBASE),
                    ),
                    source_id,
                })
                .collect(),
        }],
        tracks: vec![
            Track {
                kind: TrackKind::Video,
                enabled: true,
                index: Some(0),
                name: "V".into(),
                height: 80.0,
                muted: false,
                solo: false,
                locked: false,
                items: vec![],
            },
            Track {
                kind: TrackKind::Audio,
                enabled: true,
                index: Some(1),
                name: "A".into(),
                height: 60.0,
                muted: false,
                solo: false,
                locked: false,
                items: vec![],
            },
        ],
        export: ExportSettings {
            mode: ExportMode::Reencode,
            preset: quality_preset.clone(),
            container: Container::from_extension(
                PathBuf::from(&output_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or(""),
            )
            .unwrap_or(Container::Mp4),
            vcodec: None,
            acodec: None,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            audio_sample_rate: None,
            audio_channels: None,
            destination: PathBuf::from(&output_path),
        },
    };
    validate_edl(&edl).map_err(|e| e.to_string())?;

    let mut dest = PathBuf::from(&output_path);
    if output_format_from_extension(&dest).is_none() {
        dest = dest.with_extension("mp4");
    }

    // Guard: never overwrite an input source file with its own output.
    for c in &edl.clips {
        if same_path(&dest, &c.path) {
            return Err("output path must not overwrite an input source file".into());
        }
    }

    let estimated_bytes = std::fs::metadata(&source_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let required_bytes = estimated_bytes.max(MIN_FREE_BYTES);
    let free_bytes = disk_space_free(&dest).map_err(|e| format!("disk space check failed: {e}"))?;
    if free_bytes < required_bytes {
        return Err(format!(
            "insufficient disk space: {} bytes free (need at least {})",
            free_bytes, required_bytes
        ));
    }

    // Run plan_export (blocking: probe + keyframe index) plus the ffmpeg
    // pipeline on the blocking thread pool (P1d). Reject concurrent exports
    // via `begin_export` guard (P1e); the guard clears `in_flight` on drop.
    let state_arc = Arc::clone(&*export_state);
    let _guard = crate::ExportState::begin_export(&state_arc)?;
    let cancel_token = {
        let s = state_arc.lock().map_err(|e| e.to_string())?;
        s.cancel.clone()
    };

    let encoder_label = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let plan = plan_export(&edl).map_err(|e| e.to_string())?;

        clear_last_encoder_report();
        let is_mp4_or_mov = matches!(
            output_format_from_extension(&dest),
            Some("mp4") | Some("mov")
        );
        let is_mkv = matches!(output_format_from_extension(&dest), Some("matroska"));
        let is_ts = matches!(output_format_from_extension(&dest), Some("mpegts"));

        let clips = edl.clips.clone();
        let progress = move |p: f32| {
            if let Ok(s) = state_arc.lock() {
                s.progress.store(p.to_bits(), Ordering::Relaxed);
            }
        };
        let source_audio_safe = frameforge_media_probe::probe(std::path::Path::new(&source_path))
            .map(|p| {
                p.streams
                    .iter()
                    .filter(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio))
                    .all(|s| {
                        s.codec.eq_ignore_ascii_case("aac") || s.codec.eq_ignore_ascii_case("mp3")
                    })
            })
            .unwrap_or(false);
        let result = if encoder_pref == "copy"
            && plan.merge_plan.lossless
            && !(std::path::Path::new(&source_path)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| {
                    e.eq_ignore_ascii_case("ts")
                        || e.eq_ignore_ascii_case("mts")
                        || e.eq_ignore_ascii_case("m2ts")
                })
                .unwrap_or(false)
                && (is_mp4_or_mov))
            && source_audio_safe
        {
            let mut executor = StreamCopyExecutor::new(clips, dest.clone());
            executor
                .run(&plan, &progress, &cancel_token)
                .map_err(|e| e.to_string())
        } else if is_mp4_or_mov || is_mkv || is_ts {
            // Allow smart-copy + fallback for TS sources instead of forcing
            // a full re-encode with no recovery path.
            let force = !is_copy_pref(&encoder_pref);
            let mut executor = SmartRenderExecutor::new(
                clips.clone(),
                dest.clone(),
                encoder_pref.clone(),
                quality_preset.clone(),
            )
            .with_avc3(true)
            .with_force_reencode(force);
            match executor.run(&plan, &progress, &cancel_token) {
                Ok(()) => Ok(()),
                Err(frameforge_core_types::FrameForgeError::SmartRenderUnsupported(reason)) => {
                    eprintln!(
                        "smart render unsupported ({reason}); falling back to full re-encode"
                    );
                    clear_last_encoder_report();
                    let mut fallback = SmartRenderExecutor::new(
                        clips.clone(),
                        dest.clone(),
                        encoder_pref.clone(),
                        quality_preset.clone(),
                    )
                    .with_avc3(true)
                    .with_force_reencode(true);
                    match fallback.run(&plan, &progress, &cancel_token) {
                        Ok(()) => Ok(()),
                        Err(e) => {
                            eprintln!(
                                "full re-encode fallback failed ({e}); trying plain re-encode"
                            );
                            clear_last_encoder_report();
                            let mut plain = frameforge_export_engine::ReencodeExecutor::new(
                                clips,
                                dest.clone(),
                                encoder_pref,
                                quality_preset,
                            );
                            plain
                                .run(&plan, &progress, &cancel_token)
                                .map_err(|e2| e2.to_string())
                        }
                    }
                }
                Err(e) => {
                    eprintln!("smart render failed ({e}); falling back to full re-encode");
                    clear_last_encoder_report();
                    let mut fallback = SmartRenderExecutor::new(
                        clips.clone(),
                        dest.clone(),
                        encoder_pref.clone(),
                        quality_preset.clone(),
                    )
                    .with_avc3(true)
                    .with_force_reencode(true);
                    match fallback.run(&plan, &progress, &cancel_token) {
                        Ok(()) => Ok(()),
                        Err(e2) => {
                            eprintln!("full re-encode fallback failed ({e2}); trying plain re-encode");
                            clear_last_encoder_report();
                            let mut plain = frameforge_export_engine::ReencodeExecutor::new(
                                clips,
                                dest.clone(),
                                encoder_pref,
                                quality_preset,
                            );
                            plain
                                .run(&plan, &progress, &cancel_token)
                                .map_err(|e3| e3.to_string())
                        }
                    }
                }
            }
        } else {
            let mut executor = ReencodeExecutor::new(
                clips,
                dest.clone(),
                encoder_pref.clone(),
                quality_preset.clone(),
            );
            executor
                .run(&plan, &progress, &cancel_token)
                .map_err(|e| e.to_string())
        };
        result?;

        // Post-write integrity gate.
        let expected_duration: f64 = plan
            .segments
            .iter()
            .map(|s| (s.range.end.to_seconds() - s.range.start.to_seconds()).max(0.0))
            .sum();
        let require_audio = edl.clips.iter().any(|c| {
            frameforge_media_probe::probe(&c.path)
                .map(|p| {
                    p.streams
                        .iter()
                        .any(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio))
                })
                .unwrap_or(false)
        });
        if let Err(e) = frameforge_media_probe::validate_output_with_audio(
            &dest,
            Some(expected_duration),
            require_audio,
        ) {
            let _ = std::fs::remove_file(&dest);
            return Err(e.to_string());
        }

        match last_encoder_report() {
            Some(report) => match report.fallback_reason {
                Some(reason) => Ok(format!("{} ({reason})", report.encoder)),
                None => Ok(report.encoder),
            },
            None => Ok("copy (lossless stream copy)".to_string()),
        }
    })
    .await
    .map_err(|e| format!("export task failed: {e}"))??;

    eprintln!(
        "[export] done output={} encoder={}",
        output_path, encoder_label
    );
    {
        let mut s = export_state.lock().map_err(|e| e.to_string())?;
        s.last_encoder = Some(encoder_label);
    }

    Ok(())
}

#[derive(Debug, serde::Deserialize)]
pub struct SplitSegment {
    pub start: f64,
    pub end: f64,
    pub output_path: String,
}

/// Monotonic batch id making split temp files unique across segments,
/// concurrent `split_video` calls in this process, and process restarts
/// (combined with the pid). Every segment writes its own temp file:
/// sharing one name per directory made later segments overwrite earlier
/// ones before the rename stage.
static SPLIT_BATCH_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Temp path for one split segment: hidden file in the segment's own
/// directory (same filesystem, so the final rename is atomic), unique per
/// (pid, batch, segment index), and carrying the *final* container
/// extension so ffmpeg encodes the container the user asked for instead of
/// always MP4 bytes later renamed to `.mkv`/`.webm`.
fn split_tmp_path(parent: &Path, batch: u64, index: usize, extension: &str) -> PathBuf {
    parent.join(format!(
        ".tmp.{}.{}.{}.{}",
        std::process::id(),
        batch,
        index,
        extension
    ))
}

/// Split a source video into multiple output files by time ranges.
#[command]
pub async fn split_video(source_path: String, segments: Vec<SplitSegment>) -> Result<(), String> {
    if source_path.is_empty() {
        return Err("source_path is empty".into());
    }
    if source_path.starts_with('-') {
        return Err("source_path cannot start with '-'".into());
    }
    if segments.is_empty() {
        return Err("no split segments provided".into());
    }
    let src = source_path.clone();

    // Validate all segments first (fail fast before any I/O).
    let mut seen_outputs = std::collections::HashSet::new();
    for (i, seg) in segments.iter().enumerate() {
        if !seg.start.is_finite() || !seg.end.is_finite() {
            return Err(format!("segment {}: start/end must be finite numbers", i));
        }
        if seg.start < 0.0 {
            return Err(format!("segment {}: start must be >= 0", i));
        }
        if seg.end <= seg.start {
            return Err(format!("segment {}: end must be > start", i));
        }
        if seg.output_path.is_empty() {
            return Err(format!("segment {}: output_path empty", i));
        }
        // Dash-leading guard: prevent output paths starting with '-' which
        // ffmpeg would interpret as an option (e.g. "-i" -> "-input").
        if seg.output_path.starts_with('-') {
            return Err(format!("segment {}: output_path cannot start with '-'", i));
        }
        // Two segments targeting the same file would silently overwrite
        // each other in the rename stage; reject instead.
        if !seen_outputs.insert(seg.output_path.as_str()) {
            return Err(format!(
                "segment {}: duplicate output_path '{}'",
                i, seg.output_path
            ));
        }
    }

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        // Stage 1: write all segments to temp files.
        let batch = SPLIT_BATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut temp_paths: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(segments.len());
        // Best-effort removal of every temp file created so far (including
        // the in-flight segment's), used on every stage-1 failure path so a
        // failed split leaves neither finals nor `.tmp.*` litter behind.
        let cleanup_temps = |temps: &[(PathBuf, PathBuf)], current: Option<&Path>| {
            for (tp, _) in temps {
                let _ = std::fs::remove_file(tp);
            }
            if let Some(cur) = current {
                let _ = std::fs::remove_file(cur);
            }
        };
        for (i, seg) in segments.iter().enumerate() {
            // Ensure output has a container extension (ffmpeg needs it).
            let mut out_path = std::path::PathBuf::from(&seg.output_path);
            if out_path.extension().is_none() {
                out_path.set_extension("mp4");
            }
            // Ensure parent directory exists. A bare filename's parent is
            // `""`, which create_dir_all accepts as a no-op.
            let parent = out_path.parent().map(Path::to_path_buf).unwrap_or_default();
            if let Err(e) = std::fs::create_dir_all(&parent) {
                cleanup_temps(&temp_paths, None);
                return Err(format!("create dir failed: {e}"));
            }
            // Unique temp per segment, with the final container extension.
            let extension = out_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4")
                .to_owned();
            let tmp_path = split_tmp_path(&parent, batch, i, &extension);

            // Frame-accurate cut implemented internally with ffmpeg-next
            // (no external ffmpeg CLI dependency).
            if let Err(e) = split_segment_internal(Path::new(&src), seg.start, seg.end, &tmp_path) {
                cleanup_temps(&temp_paths, Some(&tmp_path));
                return Err(format!("split segment {} failed: {}", i, e));
            }
            temp_paths.push((tmp_path, out_path));
        }

        // Stage 2: atomic rename all temp files to final names. On a rename
        // failure roll back: remove finals already renamed in this batch
        // and every remaining temp, so the user never sees a half-written
        // set claimed as (or mistaken for) a completed split. (A final that
        // pre-existed was already replaced by its rename; removing it does
        // not lose more than the failed batch already destroyed.)
        let mut renamed: Vec<PathBuf> = Vec::with_capacity(temp_paths.len());
        for idx in 0..temp_paths.len() {
            let (tmp, final_path) = &temp_paths[idx];
            if let Err(e) = std::fs::rename(tmp, final_path) {
                for done in &renamed {
                    let _ = std::fs::remove_file(done);
                }
                for (pending_tmp, _) in &temp_paths[idx..] {
                    let _ = std::fs::remove_file(pending_tmp);
                }
                return Err(format!("rename failed for {}: {}", final_path.display(), e));
            }
            renamed.push(final_path.clone());
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("split task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Tests for the EDL import DTO (Gap 1 fix: f64 seconds -> Timestamp)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use frameforge_core_types::Timebase;

    fn tb() -> Timebase {
        Timebase::new(1, 1_000_000)
    }

    fn sample_import_edl() -> ImportEdl {
        ImportEdl {
            version: 1,
            clips: vec![
                ImportClip {
                    id: 1,
                    path: "/tmp/a.mp4".into(),
                    segments: vec![
                        ImportSegment {
                            start: 0.0,
                            end: 5.5,
                        },
                        ImportSegment {
                            start: 10.25,
                            end: 15.75,
                        },
                    ],
                },
                ImportClip {
                    id: 2,
                    path: "/tmp/b.mp4".into(),
                    segments: vec![ImportSegment {
                        start: 2.0,
                        end: 8.0,
                    }],
                },
            ],
            tracks: vec![
                ImportTrack {
                    kind: "video".into(),
                    enabled: true,
                    index: Some(0),
                },
                ImportTrack {
                    kind: "audio".into(),
                    enabled: true,
                    index: Some(1),
                },
            ],
            export: ImportExportSettings {
                mode: "stream-copy".into(),
                preset: "fast".into(),
                container: "mp4".into(),
                vcodec: None,
                acodec: None,
                width: None,
                height: None,
                fps_num: None,
                fps_den: None,
                audio_sample_rate: None,
                audio_channels: None,
                destination: "/tmp/out.mp4".into(),
            },
        }
    }

    #[test]
    fn seconds_to_timestamp_converts_seconds_to_microsecond_tb() {
        let t = seconds_to_timestamp(5.5);
        assert_eq!(t, Timestamp::new(5_500_000, tb()));
        let t0 = seconds_to_timestamp(0.0);
        assert_eq!(t0, Timestamp::new(0, tb()));
        // Round-trip via to_seconds is lossy but close for ms precision.
        assert!((seconds_to_timestamp(0.1).to_seconds() - 0.1).abs() < 1e-4);
    }

    #[test]
    fn import_edl_into_edl_valid() {
        let edl = sample_import_edl()
            .into_edl()
            .expect("valid import should convert");

        assert_eq!(edl.version, 1);
        assert_eq!(edl.clips.len(), 2);

        // Clip 1: two segments with microsecond timestamps.
        assert_eq!(edl.clips[0].id, SourceId(1));
        assert_eq!(edl.clips[0].path, PathBuf::from("/tmp/a.mp4"));
        assert_eq!(edl.clips[0].segments.len(), 2);
        assert_eq!(
            edl.clips[0].segments[0].range,
            TimeRange::new(Timestamp::new(0, tb()), Timestamp::new(5_500_000, tb()))
        );
        assert_eq!(
            edl.clips[0].segments[1].range,
            TimeRange::new(
                Timestamp::new(10_250_000, tb()),
                Timestamp::new(15_750_000, tb())
            )
        );

        // Clip 2: single segment.
        assert_eq!(edl.clips[1].id, SourceId(2));
        assert_eq!(edl.clips[1].segments.len(), 1);
        assert_eq!(
            edl.clips[1].segments[0].range,
            TimeRange::new(
                Timestamp::new(2_000_000, tb()),
                Timestamp::new(8_000_000, tb())
            )
        );

        // Export settings mapped from lowercase strings.
        assert_eq!(edl.export.mode, ExportMode::StreamCopy);
        assert_eq!(edl.export.container, Container::Mp4);
        assert_eq!(edl.export.destination, PathBuf::from("/tmp/out.mp4"));
        assert_eq!(edl.tracks.len(), 2);
        assert_eq!(edl.tracks[0].kind, TrackKind::Video);
        assert_eq!(edl.tracks[1].kind, TrackKind::Audio);
    }

    #[test]
    fn import_edl_rejects_end_before_start() {
        let mut edl = sample_import_edl();
        edl.clips[0].segments[0] = ImportSegment {
            start: 5.0,
            end: 2.0,
        };
        let err = edl.into_edl().unwrap_err();
        assert!(err.contains("end"), "error should mention end: {err}");
    }

    #[test]
    fn import_edl_rejects_equal_start_and_end() {
        let mut edl = sample_import_edl();
        edl.clips[0].segments[0] = ImportSegment {
            start: 3.0,
            end: 3.0,
        };
        assert!(edl.into_edl().is_err());
    }

    #[test]
    fn import_edl_rejects_unknown_mode() {
        let mut edl = sample_import_edl();
        edl.export.mode = "copy-only".into();
        assert!(edl.into_edl().is_err());
    }

    #[test]
    fn import_edl_rejects_unknown_container() {
        let mut edl = sample_import_edl();
        edl.export.container = "avi".into();
        assert!(edl.into_edl().is_err());
    }

    #[test]
    fn import_edl_json_round_trip() {
        let edl = sample_import_edl();
        let json = serde_json::to_string(&edl).expect("serialize import edl");
        let parsed: ImportEdl = from_str(&json).expect("deserialize import edl");
        let converted = parsed.into_edl().expect("convert round-tripped edl");
        assert_eq!(converted.clips.len(), 2);
        assert_eq!(converted.export.mode, ExportMode::StreamCopy);
    }

    #[test]
    fn import_edl_tracks_mapped_correctly() {
        let mut edl = sample_import_edl();
        edl.tracks = vec![
            ImportTrack {
                kind: "subtitle".into(),
                enabled: true,
                index: None,
            },
            ImportTrack {
                kind: "VIDEO".into(),
                enabled: false,
                index: Some(5),
            },
        ];
        let converted = edl
            .into_edl()
            .expect("tracks should convert case-insensitively");
        assert_eq!(converted.tracks[0].kind, TrackKind::Subtitle);
        assert!(converted.tracks[0].enabled);
        assert_eq!(converted.tracks[1].kind, TrackKind::Video);
        assert!(!converted.tracks[1].enabled);
        assert_eq!(converted.tracks[1].index, Some(5));
    }

    #[test]
    fn delete_ranges_derive_track_items_and_validate() {
        // Simulate project_delete_ranges output: 10s video, delete middle 3-7s
        // -> remaining segments: 0-3s and 7-10s
        let edl = ImportEdl {
            version: 1,
            clips: vec![ImportClip {
                id: 1,
                path: "/tmp/video.mp4".into(),
                segments: vec![
                    ImportSegment {
                        start: 0.0,
                        end: 3.0,
                    },
                    ImportSegment {
                        start: 7.0,
                        end: 10.0,
                    },
                ],
            }],
            tracks: vec![
                ImportTrack {
                    kind: "video".into(),
                    enabled: true,
                    index: Some(0),
                },
                ImportTrack {
                    kind: "audio".into(),
                    enabled: true,
                    index: Some(1),
                },
            ],
            export: ImportExportSettings {
                mode: "stream-copy".into(),
                preset: "fast".into(),
                container: "mp4".into(),
                vcodec: None,
                acodec: None,
                width: None,
                height: None,
                fps_num: None,
                fps_den: None,
                audio_sample_rate: None,
                audio_channels: None,
                destination: "/tmp/out.mp4".into(),
            },
        };

        let converted = edl.into_edl().expect("convert should succeed");

        // Video track should have 2 items (one per remaining segment).
        assert_eq!(converted.tracks.len(), 2);
        let video_items: Vec<_> = converted
            .tracks
            .iter()
            .filter(|t| matches!(t.kind, TrackKind::Video))
            .flat_map(|t| t.items.iter())
            .collect();
        assert_eq!(
            video_items.len(),
            2,
            "video track should have 2 items for 2 remaining segments"
        );

        // Timeline items placed back-to-back: 0-3s then 3-6s (not source 7-10s on timeline).
        assert_eq!(video_items[0].timeline_start.to_seconds(), 0.0);
        assert_eq!(video_items[1].timeline_start.to_seconds(), 3.0);
        // Source ranges preserved: 0-3s and 7-10s.
        assert_eq!(video_items[0].source_range.start.to_seconds(), 0.0);
        assert_eq!(video_items[0].source_range.end.to_seconds(), 3.0);
        assert_eq!(video_items[1].source_range.start.to_seconds(), 7.0);
        assert_eq!(video_items[1].source_range.end.to_seconds(), 10.0);

        // Total exported duration = 3s + 3s = 6s = 10s original - 4s deleted.
        let total_duration: f64 = video_items
            .iter()
            .map(|i| i.source_range.duration_seconds())
            .sum();
        assert!(
            (total_duration - 6.0).abs() < 1e-6,
            "total duration should be 6s, got {total_duration}"
        );

        // validate_edl should pass (enabled items exist on video track).
        validate_edl(&converted).expect("validate_edl should pass for valid delete-ranges EDL");
    }

    #[test]
    fn split_tmp_path_is_unique_per_segment_and_preserves_extension() {
        let dir = Path::new("/tmp/out");
        let a = split_tmp_path(dir, 7, 0, "mp4");
        let b = split_tmp_path(dir, 7, 1, "mp4");
        let c = split_tmp_path(dir, 8, 0, "mp4");
        let mkv = split_tmp_path(dir, 7, 0, "mkv");
        assert_ne!(a, b, "segments in one batch must not share a temp path");
        assert_ne!(a, c, "concurrent batches must not share a temp path");
        assert_eq!(a.parent(), Some(dir));
        assert!(a.extension().is_some_and(|e| e == "mp4"));
        assert!(mkv.extension().is_some_and(|e| e == "mkv"));
        assert!(
            a.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(".tmp.")),
            "temp files stay hidden: {a:?}"
        );
    }

    // ========================================================================
    // Ad Detection Commands
    // ========================================================================

    #[derive(Debug, Deserialize, Serialize)]
    pub struct AdDetectConfig {
        pub min_ad_duration_sec: f64,
        pub max_ad_duration_sec: f64,
        pub periodicity_sec: f64,
        pub periodicity_tolerance_sec: f64,
        pub min_cluster_size: usize,
        pub max_cluster_size: usize,
        pub black_threshold: u8,
        pub scene_change_threshold: f64,
        pub silence_rms_threshold: f64,
        pub loudness_jump_threshold: f64,
        pub weight_black: f32,
        pub weight_scene: f32,
        pub weight_silence: f32,
        pub weight_loudness: f32,
        pub weight_logo: f32,
    }

    impl Default for AdDetectConfig {
        fn default() -> Self {
            Self {
                min_ad_duration_sec: 30.0,
                max_ad_duration_sec: 480.0,
                periodicity_sec: 1500.0,
                periodicity_tolerance_sec: 600.0,
                min_cluster_size: 2,
                max_cluster_size: 4,
                black_threshold: 22,
                scene_change_threshold: 35.0,
                silence_rms_threshold: 0.018,
                loudness_jump_threshold: 0.05,
                weight_black: 1.0,
                weight_scene: 1.5,
                weight_silence: 1.0,
                weight_loudness: 2.0,
                weight_logo: 3.0,
            }
        }
    }

    #[derive(Debug, Deserialize, Serialize)]
    pub struct AdCandidate {
        pub start_sec: f64,
        pub end_sec: f64,
        pub confidence: f32,
        pub signals: Vec<String>,
    }

    #[derive(Debug, Deserialize, Serialize)]
    pub struct AdDetectionResult {
        pub candidates: Vec<AdCandidate>,
        pub duration_sec: f64,
        pub video_codec: String,
        pub audio_codec: String,
    }

    #[tokio::test]
    async fn split_video_cuts_frame_accurately() {
        // Generate a 6s source whose keyframes are sparse (default GOP), so
        // a packet-copy cut at 2.5s would start at 0s and run long, while
        // the frame-accurate re-encode must start at 2.5s and last 1.5s.
        let dir = std::env::temp_dir().join(format!("ff_split_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mp4");
        // Generate a 6s fixture via libav (no CLI).
        {
            use ffmpeg_next::{codec, format, frame, packet::Packet, Dictionary, Rational};
            ffmpeg_next::init().unwrap();
            ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);
            let mut octx = format::output_as(&src, "mp4").unwrap();
            let vcodec = codec::encoder::find(codec::Id::H264).unwrap();
            let mut vost = octx.add_stream(vcodec).unwrap();
            let venc_ctx = codec::Context::new_with_codec(vcodec);
            let mut venc = venc_ctx.encoder().video().unwrap();
            venc.set_width(320);
            venc.set_height(240);
            venc.set_format(format::Pixel::YUV420P);
            venc.set_frame_rate(Some(Rational(30, 1)));
            venc.set_time_base(Rational(1, 15360));
            venc.set_flags(ffmpeg_next::codec::Flags::GLOBAL_HEADER);
            let mut vopts = Dictionary::new();
            vopts.set("preset", "ultrafast");
            vopts.set("crf", "23");
            let mut vopened = venc.open_with(vopts).unwrap();
            vost.set_parameters(&vopened);
            vost.set_time_base(Rational(1, 15360));
            let vi = vost.index();
            let _ = vost;
            let acodec = codec::encoder::find(codec::Id::AAC).unwrap();
            let mut aost = octx.add_stream(acodec).unwrap();
            let aenc_ctx = codec::Context::new_with_codec(acodec);
            let mut aenc = aenc_ctx.encoder().audio().unwrap();
            aenc.set_rate(48000);
            aenc.set_channels(1);
            aenc.set_channel_layout(ffmpeg_next::channel_layout::ChannelLayout::MONO);
            aenc.set_format(format::Sample::F32(format::sample::Type::Packed));
            aenc.set_time_base(Rational(1, 48000));
            let mut aopened = aenc.open_with(Dictionary::new()).unwrap();
            aost.set_parameters(&aopened);
            aost.set_time_base(Rational(1, 48000));
            let ai = aost.index();
            let _ = aost;
            octx.write_header().unwrap();
            let mut video = frame::Video::new(format::Pixel::YUV420P, 320, 240);
            let step: i64 = 512;
            for i in 0..180 {
                for (j, b) in video.data_mut(0).iter_mut().enumerate() {
                    *b = ((i * 8 + j / 16) % 255) as u8;
                }
                for p in 1..3 {
                    video.data_mut(p).fill(128);
                }
                video.set_pts(Some((i as i64) * step));
                vopened.send_frame(&video).unwrap();
                let mut pkt = Packet::empty();
                while vopened.receive_packet(&mut pkt).is_ok() {
                    pkt.set_stream(vi);
                    pkt.set_position(-1);
                    pkt.write_interleaved(&mut octx).unwrap();
                }
            }
            let total = 6 * 48000;
            let fs = aopened.frame_size().max(1) as usize;
            let mut sp: i64 = 0;
            while sp < total as i64 {
                let n = fs.min((total as i64 - sp) as usize);
                let mut audio = frame::Audio::new(
                    format::Sample::F32(format::sample::Type::Packed),
                    n,
                    ffmpeg_next::channel_layout::ChannelLayout::MONO,
                );
                audio.set_rate(48000);
                let data = audio.data_mut(0);
                let slice =
                    unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr() as *mut f32, n) };
                for (i, s) in slice.iter_mut().enumerate() {
                    let t = (sp + i as i64) as f32 / 48000.0;
                    *s = (t * 440.0 * 2.0 * std::f32::consts::PI).sin() * 0.2;
                }
                audio.set_pts(Some(sp));
                sp += n as i64;
                aopened.send_frame(&audio).unwrap();
                let mut pkt = Packet::empty();
                while aopened.receive_packet(&mut pkt).is_ok() {
                    pkt.set_stream(ai);
                    pkt.set_position(-1);
                    pkt.write_interleaved(&mut octx).unwrap();
                }
            }
            vopened.send_eof().unwrap();
            let mut pkt = Packet::empty();
            while vopened.receive_packet(&mut pkt).is_ok() {
                pkt.set_stream(vi);
                pkt.set_position(-1);
                pkt.write_interleaved(&mut octx).unwrap();
            }
            aopened.send_eof().unwrap();
            let mut pkt = Packet::empty();
            while aopened.receive_packet(&mut pkt).is_ok() {
                pkt.set_stream(ai);
                pkt.set_position(-1);
                pkt.write_interleaved(&mut octx).unwrap();
            }
            octx.write_trailer().unwrap();
        }

        let out = dir.join("part1.mp4");
        let out2 = dir.join("part2.mkv");
        split_video(
            src.to_string_lossy().into_owned(),
            vec![
                SplitSegment {
                    start: 2.5,
                    end: 4.0,
                    output_path: out.to_string_lossy().into_owned(),
                },
                // Second segment in the SAME directory: regression coverage
                // for temp-name collisions (each segment must get its own
                // temp file; a shared name overwrites earlier segments).
                // The .mkv target also pins container-extension handling.
                SplitSegment {
                    start: 0.0,
                    end: 1.0,
                    output_path: out2.to_string_lossy().into_owned(),
                },
            ],
        )
        .await
        .expect("split_video must succeed");

        let probed = frameforge_media_probe::probe(&out).expect("probe split output");
        let duration = probed.format.duration_sec.expect("output duration");
        assert!(
            (duration - 1.5).abs() < 0.25,
            "split must be frame-accurate (1.5s), got {duration:.3}s"
        );
        let probed2 = frameforge_media_probe::probe(&out2).expect("probe second split output");
        let duration2 = probed2.format.duration_sec.expect("second output duration");
        assert!(
            (duration2 - 1.0).abs() < 0.25,
            "second split must be frame-accurate (1.0s), got {duration2:.3}s"
        );
        // No temp litter may survive a successful split.
        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .expect("read split dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "temp files leaked: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ========================================================================
// Delete Range Management Commands
// ========================================================================

#[derive(Debug, serde::Deserialize)]
pub struct AddDeleteRangesInput {
    pub ranges: Vec<(f64, f64)>,
}

#[command]
pub async fn project_add_delete_ranges(
    project_state: State<'_, Arc<Mutex<ProjectState>>>,
    input: AddDeleteRangesInput,
) -> Result<(), String> {
    if input.ranges.is_empty() {
        return Err("no ranges provided".into());
    }

    let mut project = project_state.lock().map_err(|e| e.to_string())?;
    project
        .add_delete_ranges(input.ranges)
        .map_err(|e| e.to_string())
}

#[command]
pub async fn project_get_delete_ranges(
    project_state: State<'_, Arc<Mutex<ProjectState>>>,
) -> Result<Vec<(f64, f64)>, String> {
    let project = project_state.lock().map_err(|e| e.to_string())?;
    Ok(project.get_delete_ranges())
}

#[command]
pub async fn project_remove_delete_range(
    project_state: State<'_, Arc<Mutex<ProjectState>>>,
    index: usize,
) -> Result<(), String> {
    let mut project = project_state.lock().map_err(|e| e.to_string())?;
    project
        .remove_delete_range(index)
        .map_err(|e| e.to_string())
}

#[command]
pub async fn project_clear_delete_ranges(
    project_state: State<'_, Arc<Mutex<ProjectState>>>,
) -> Result<(), String> {
    let mut project = project_state.lock().map_err(|e| e.to_string())?;
    project.clear_delete_ranges();
    Ok(())
}

/// Get project metadata (source path, duration, delete ranges)
#[command]
pub async fn project_get_info(
    project_state: State<'_, Arc<Mutex<ProjectState>>>,
) -> Result<ProjectInfo, String> {
    let project = project_state.lock().map_err(|e| e.to_string())?;
    Ok(ProjectInfo {
        source_path: project.source_path.clone(),
        duration: project.duration,
        delete_ranges: project.get_delete_ranges(),
    })
}

#[derive(Debug, serde::Serialize)]
pub struct ProjectInfo {
    pub source_path: Option<String>,
    pub duration: f64,
    pub delete_ranges: Vec<(f64, f64)>,
}
