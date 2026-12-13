//! edit-engine: cut/merge planning, EDL validation, compatibility analyzer.
//!
//! Uses media-probe (ffmpeg-next) for real stream parameter comparison and
//! keyframe index for lossless cut-point snapping.

use frameforge_core_types::{
    Clip, Edl, ExportMode, FrameForgeError, ItemId, Result, SourceId, TimeRange, TimelineItem,
    Timestamp, Track, TrackKind,
};
use frameforge_media_probe::{build_keyframe_index_cached, probe, StreamInfo};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A planned export segment with snapped cut points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedSegment {
    pub source_id: SourceId,
    pub item_id: Option<u64>, // TimelineItem id for tracking
    pub range: TimeRange,
    /// Cut points (keyframe-aligned for copy mode; exact frames for re-encode).
    pub cut_points: Vec<Timestamp>,
    /// Timeline position where this segment appears
    pub timeline_start: Timestamp,
    /// Track index this segment belongs to
    pub track_index: u32,
    /// Transition at start of segment
    pub transition_in: Option<frameforge_core_types::Transition>,
    /// Transition at end of segment
    pub transition_out: Option<frameforge_core_types::Transition>,
    /// Volume gain
    pub volume: f32,
    /// Opacity
    pub opacity: f32,
}

/// Keyframe snap mode for a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapMode {
    /// Snap cuts to nearest keyframe (lossless only).
    Keyframe,
    /// Exact frame cut (requires re-encode).
    Exact,
}

impl PlannedSegment {
    /// Whether this segment can be stream-copied losslessly.
    ///
    /// A segment is lossless when its cut points land exactly on the requested
    /// range boundaries (i.e. keyframe-aligned / no expansion required).
    pub fn is_lossless_cut(&self) -> bool {
        self.cut_points.len() >= 2
            && (self.cut_points[0].to_seconds() - self.range.start.to_seconds()).abs() < 1e-6
            && (self.cut_points[1].to_seconds() - self.range.end.to_seconds()).abs() < 1e-6
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergePlan {
    pub order: Vec<SourceId>,
    pub lossless: bool,
    /// Inputs are compatible enough to copy the fully-keyframe-aligned parts
    /// of the timeline. This is true even when `lossless` is false because the
    /// requested cuts are not keyframe-aligned and the boundary GOPs must be
    /// re-encoded.
    #[serde(default)]
    pub copy_compatible: bool,
    pub reasons: Vec<String>,
    pub alternative: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPlan {
    pub segments: Vec<PlannedSegment>,
    pub merge_plan: MergePlan,
    pub tracks: Vec<TrackPlan>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackPlan {
    pub kind: frameforge_core_types::TrackKind,
    pub index: u32,
    pub name: String,
    pub enabled: bool,
    pub muted: bool,
    pub solo: bool,
    pub items: Vec<PlannedSegment>,
}

/// Compatibility analysis result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub lossless_possible: bool,
    pub reasons: Vec<String>,
    pub alternative: String,
}

/// Stream parameters extracted from a probed file for compatibility comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamParams {
    pub codec: String,
    pub profile: Option<String>,
    pub extradata: Option<Vec<u8>>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps_num: Option<u32>,
    pub fps_den: Option<u32>,
    pub timebase_num: i64,
    pub timebase_den: i64,
    pub pix_fmt: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
}

impl StreamParams {
    /// Build StreamParams from a probed StreamInfo.
    pub fn from_stream_info(info: &StreamInfo) -> Self {
        StreamParams {
            codec: info.codec.clone(),
            profile: info.profile.clone(),
            extradata: info.extradata.clone(),
            width: info.width,
            height: info.height,
            fps_num: info.fps_num,
            fps_den: info.fps_den,
            timebase_num: info.timebase_num,
            timebase_den: info.timebase_den,
            pix_fmt: info.pix_fmt.clone(),
            sample_rate: info.sample_rate,
            channels: info.channels,
        }
    }

    fn compatible_with(&self, other: &Self) -> Vec<String> {
        let mut reasons = Vec::new();
        if self.codec != other.codec {
            reasons.push(format!("codec mismatch: {} vs {}", self.codec, other.codec));
        }
        if self.profile != other.profile {
            reasons.push(format!(
                "profile mismatch: {:?} vs {:?}",
                self.profile, other.profile
            ));
        }
        // Strict extradata rule: stream-copy writes the FIRST clip's
        // extradata (SPS/PPS for H.264, AudioSpecificConfig for AAC, ...)
        // for packets from every clip. If one side has extradata and the
        // other does not (e.g. MP4 vs TS), or they differ, copied packets
        // would be undecodable with the output's parameter sets — that is
        // incompatible, not "unknown, assume equal".
        if (self.extradata.is_some() != other.extradata.is_some())
            || (self.extradata.is_some()
                && other.extradata.is_some()
                && self.extradata != other.extradata)
        {
            reasons.push("extradata (SPS/PPS) mismatch".into());
        }
        if self.width != other.width || self.height != other.height {
            reasons.push(format!(
                "resolution mismatch: {:?}x{:?} vs {:?}x{:?}",
                self.width, self.height, other.width, other.height
            ));
        }
        // Compare frame rates as rationals (cross-multiplied) so that
        // unreduced forms such as 1166914799/46675367 and 25/1 that
        // represent the same rate are not falsely flagged as a mismatch.
        // A missing rate on either side is treated as unknown and only
        // flagged when exactly one side has a value.
        let fps_equal = match (self.fps_num, self.fps_den, other.fps_num, other.fps_den) {
            (Some(a), Some(b), Some(c), Some(d)) => {
                (a as u64) * (d as u64) == (c as u64) * (b as u64)
            }
            (None, None, None, None) => true,
            (None, _, None, _) | (_, None, _, None) => true,
            _ => false,
        };
        if !fps_equal {
            reasons.push(format!(
                "fps mismatch: {}/{} vs {}/{}",
                self.fps_num.unwrap_or(0),
                self.fps_den.unwrap_or(1),
                other.fps_num.unwrap_or(0),
                other.fps_den.unwrap_or(1)
            ));
        }
        if self.timebase_num != other.timebase_num || self.timebase_den != other.timebase_den {
            reasons.push(format!(
                "timebase mismatch: {}/{} vs {}/{}",
                self.timebase_num, self.timebase_den, other.timebase_num, other.timebase_den
            ));
        }
        if self.pix_fmt != other.pix_fmt {
            reasons.push(format!(
                "pix_fmt mismatch: {:?} vs {:?}",
                self.pix_fmt, other.pix_fmt
            ));
        }
        if self.sample_rate != other.sample_rate {
            reasons.push(format!(
                "sample_rate mismatch: {:?} vs {:?}",
                self.sample_rate, other.sample_rate
            ));
        }
        if self.channels != other.channels {
            reasons.push(format!(
                "channels mismatch: {:?} vs {:?}",
                self.channels, other.channels
            ));
        }
        reasons
    }
}

/// Timeline items for a track, deriving them from the EDL clips when the track
/// carries none (CLI / minimal EDLs).
fn track_items<'a>(track: &'a Track, clips: &'a [Clip]) -> Cow<'a, [TimelineItem]> {
    if !track.items.is_empty() || !matches!(track.kind, TrackKind::Video) {
        return Cow::Borrowed(&track.items);
    }

    let mut v = Vec::new();
    let mut cursor = 0.0f64;
    for clip in clips {
        for seg in &clip.segments {
            let dur = seg.range.duration_seconds();
            v.push(TimelineItem {
                id: ItemId::default(),
                source_id: clip.id,
                name: clip
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "clip".into()),
                path: clip.path.clone(),
                source_range: seg.range,
                timeline_start: Timestamp::from_seconds(cursor, seg.range.start.tb),
                track_index: track.index.unwrap_or(0),
                transition_in: None,
                transition_out: None,
                volume: 1.0,
                opacity: 1.0,
                enabled: true,
                locked: false,
            });
            cursor += dur;
        }
    }

    Cow::Owned(v)
}

/// Reject EDL settings the export executors do not apply.
///
/// The executors iterate `ExportPlan.segments` with an encoder preference and
/// dimensions taken from the source; several `ExportSettings` / `TimelineItem`
/// / `Track` fields are carried through the EDL but never read by any
/// executor. Exporting anyway would report success while silently ignoring
/// the user's intent (a muted track exported audibly, a volume ≠ 1.0 exported
/// at unity, an explicit codec/dimension request dropped). Failing loudly
/// here forces callers to either drop those settings or implement them.
///
/// Note: `preset` and `container` are *applied* by the caller layer (the
/// Tauri commands pass the UI preset to the executors and sync these fields
/// from the command parameters / destination extension before planning), so
/// they are only rejected when empty or mutually inconsistent.
fn reject_unapplied_settings(edl: &Edl) -> Result<()> {
    let mut unsupported: Vec<String> = Vec::new();
    let x = &edl.export;
    if let Some(v) = &x.vcodec {
        unsupported.push(format!("export.vcodec ({v:?})"));
    }
    if let Some(v) = &x.acodec {
        unsupported.push(format!("export.acodec ({v:?})"));
    }
    if let Some(w) = x.width {
        unsupported.push(format!("export.width ({w})"));
    }
    if let Some(h) = x.height {
        unsupported.push(format!("export.height ({h})"));
    }
    if x.fps_num.is_some() || x.fps_den.is_some() {
        unsupported.push(format!("export.fps ({:?}/{:?})", x.fps_num, x.fps_den));
    }
    if let Some(r) = x.audio_sample_rate {
        unsupported.push(format!("export.audio_sample_rate ({r})"));
    }
    if let Some(c) = x.audio_channels {
        unsupported.push(format!("export.audio_channels ({c})"));
    }
    if x.preset.trim().is_empty() {
        unsupported.push("export.preset (empty)".to_string());
    }
    if !x.destination.as_os_str().is_empty() {
        let ext = x
            .destination
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        if let Some(want) = frameforge_core_types::Container::from_extension(ext) {
            if want != x.container {
                unsupported.push(format!(
                    "export.container ({:?}) conflicts with destination extension ({ext:?})",
                    x.container
                ));
            }
        }
    }
    for track in &edl.tracks {
        if !track.enabled {
            continue;
        }
        if track.muted {
            unsupported.push(format!("track '{}' muted", track.name));
        }
        if track.solo {
            unsupported.push(format!("track '{}' solo", track.name));
        }
        for item in track_items(track, &edl.clips).iter() {
            if !item.enabled {
                continue;
            }
            if !item.volume.is_finite() || item.volume != 1.0 {
                unsupported.push(format!("item {} volume ({})", item.id.0, item.volume));
            }
            if !item.opacity.is_finite() || item.opacity != 1.0 {
                unsupported.push(format!("item {} opacity ({})", item.id.0, item.opacity));
            }
            if item.transition_in.is_some() {
                unsupported.push(format!("item {} transition_in", item.id.0));
            }
            if item.transition_out.is_some() {
                unsupported.push(format!("item {} transition_out", item.id.0));
            }
        }
    }
    if unsupported.is_empty() {
        Ok(())
    } else {
        Err(FrameForgeError::InvalidEdl(format!(
            "EDL requests settings the exporter does not apply (they would be \
             silently ignored): {}; remove them or export without them",
            unsupported.join(", ")
        )))
    }
}

/// Plan an export from an EDL with keyframe snapping for lossless mode.
pub fn plan_export(edl: &Edl) -> Result<ExportPlan> {
    if edl.tracks.is_empty() {
        return Err(FrameForgeError::InvalidEdl("EDL has no tracks".into()));
    }
    reject_unapplied_settings(edl)?;

    let mut all_segments = Vec::new();
    let mut track_plans = Vec::new();
    let mut order = Vec::new();
    // Track whether every cut lands on a keyframe. Non-keyframe cuts require
    // re-encoding even in StreamCopy mode; otherwise stream-copy would start
    // mid-GOP and produce broken (blocky) frames.
    let mut all_keyframe_aligned = true;

    // Stream-copy snapping needs a keyframe index, and building one reads the
    // packet table of the file. Compute the farthest point needed per file up
    // front so each file's index is built once (and cached across segments)
    // instead of once per segment.
    let max_end_by_path: HashMap<PathBuf, f64> = if edl.export.mode == ExportMode::StreamCopy {
        let mut m: HashMap<PathBuf, f64> = HashMap::new();
        for track in &edl.tracks {
            if !track.enabled {
                continue;
            }
            for item in track_items(track, &edl.clips).iter() {
                if !item.enabled {
                    continue;
                }
                let end = item.source_range.end.to_seconds();
                m.entry(item.path.clone())
                    .and_modify(|v| {
                        if end > *v {
                            *v = end;
                        }
                    })
                    .or_insert(end);
            }
        }
        m
    } else {
        HashMap::new()
    };

    for track in &edl.tracks {
        if !track.enabled {
            continue;
        }

        // Derive timeline items from clips when a track has none, so callers
        // (e.g. CLI) that only provide clips still get a valid export plan.
        let items = track_items(track, &edl.clips);

        let mut track_items = Vec::new();

        for item in items.iter() {
            if !item.enabled {
                continue;
            }

            order.push(item.source_id);

            let snap_mode = if edl.export.mode == ExportMode::StreamCopy {
                SnapMode::Keyframe
            } else {
                SnapMode::Exact
            };

            let max_end = max_end_by_path.get(&item.path).copied();
            let snapped = snap_cut_points(&item.path, item.source_range, snap_mode, max_end)?;
            // Precision: if snapping moved the cut away from the requested
            // boundary (non-keyframe cut), keep the exact requested boundaries
            // so the (re-encode) path cuts precisely instead of silently
            // expanding the kept segments to keyframes.
            let aligned = cuts_are_keyframe_aligned(&snapped, &item.source_range);
            if edl.export.mode == ExportMode::StreamCopy && !aligned {
                all_keyframe_aligned = false;
            }
            let cut_points = if edl.export.mode == ExportMode::StreamCopy && !aligned {
                vec![item.source_range.start, item.source_range.end]
            } else {
                snapped
            };

            let segment = PlannedSegment {
                source_id: item.source_id,
                item_id: Some(item.id.0),
                range: item.source_range,
                cut_points,
                timeline_start: item.timeline_start,
                track_index: item.track_index,
                transition_in: item.transition_in.clone(),
                transition_out: item.transition_out.clone(),
                volume: item.volume,
                opacity: item.opacity,
            };

            track_items.push(segment.clone());
            all_segments.push(segment);
        }

        track_plans.push(TrackPlan {
            kind: track.kind.clone(),
            index: track.index.unwrap_or(0),
            name: track.name.clone(),
            enabled: track.enabled,
            muted: track.muted,
            solo: track.solo,
            items: track_items,
        });
    }

    if all_segments.is_empty() {
        return Err(FrameForgeError::InvalidEdl(
            "No enabled items in any track".into(),
        ));
    }

    let report = analyze_compatibility_tracks_with_clips(&edl.tracks, &edl.clips)?;
    let lossless = edl.export.mode == ExportMode::StreamCopy
        && report.lossless_possible
        && all_keyframe_aligned;
    // Even when the requested cuts do not land on keyframes, the inputs may
    // still be compatible enough to copy every GOP that is fully inside the
    // kept range and re-encode only the boundary GOPs (smart rendering).
    let copy_compatible = edl.export.mode == ExportMode::StreamCopy && report.lossless_possible;

    let merge_plan = MergePlan {
        order,
        lossless,
        copy_compatible,
        reasons: report.reasons.clone(),
        alternative: report.alternative.clone(),
    };

    Ok(ExportPlan {
        segments: all_segments,
        merge_plan,
        tracks: track_plans,
    })
}

/// Whether snapped cut points match the requested range boundaries (i.e. the
/// cut lands on a keyframe / exact frame and needs no expansion).
fn cuts_are_keyframe_aligned(cut_points: &[Timestamp], range: &TimeRange) -> bool {
    cut_points.len() >= 2
        && (cut_points[0].to_seconds() - range.start.to_seconds()).abs() < 1e-6
        && (cut_points[1].to_seconds() - range.end.to_seconds()).abs() < 1e-6
}

/// Snap cut points to nearest keyframes for lossless mode, or exact frames for re-encode.
fn snap_cut_points(
    path: &Path,
    range: TimeRange,
    mode: SnapMode,
    max_end: Option<f64>,
) -> Result<Vec<Timestamp>> {
    match mode {
        SnapMode::Exact => Ok(vec![range.start, range.end]),
        SnapMode::Keyframe => {
            // Cached: one index per file per export, not one per segment.
            let idx = build_keyframe_index_cached(path, max_end)?;
            let _tb = range.start.tb;

            let start_snapped = idx
                .latest_keyframe_at_or_before(&range.start)
                .map(|k| k.pts)
                .unwrap_or(range.start);

            let end_snapped = idx
                .first_keyframe_at_or_after(&range.end)
                .map(|k| k.pts)
                .unwrap_or(range.end);

            // Ensure start <= end. If snapping crosses the range boundary,
            // fall back to exact (re-encode) points for this segment.
            let start = if start_snapped.to_seconds() > end_snapped.to_seconds() {
                range.start
            } else {
                start_snapped
            };
            let end = if end_snapped.to_seconds() < start.to_seconds() {
                range.end
            } else {
                end_snapped
            };

            Ok(vec![start, end])
        }
    }
}

/// Analyze compatibility across a list of clip paths using real probe data.
///
/// Probes each path exactly once (no fabricated durations or placeholder
/// items). Paths that cannot be probed or that have no video stream produce
/// an error naming the offending file instead of being silently skipped.
pub fn analyze_compatibility_paths(paths: &[PathBuf]) -> Result<CompatibilityReport> {
    // Deduplicate while preserving order so a repeated clip does not create
    // spurious mismatches.
    let mut unique: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !unique.iter().any(|u| u == p) {
            unique.push(p.clone());
        }
    }

    if unique.is_empty() {
        // No video items to compare: cannot claim lossless compatibility
        // without knowing the stream parameters. Return incompatible so the
        // caller falls back to re-encode instead of silently stream-copying
        // mismatched streams (H3).
        return Ok(CompatibilityReport {
            lossless_possible: false,
            reasons: vec!["no video items to analyze".into()],
            alternative: "re-encode with normalization".into(),
        });
    }

    if unique.len() < 2 {
        return Ok(CompatibilityReport {
            lossless_possible: true,
            reasons: Vec::new(),
            alternative: "stream-copy".into(),
        });
    }

    // Probe every clip once and collect ALL mapped-stream params (video,
    // audio, subtitle — the kinds the executors map from the first clip).
    // Comparing only the first video stream (the previous behavior) missed
    // audio parameter drift and stream-count/layout differences, which
    // stream-copy/smart-render cannot handle: a later clip with more or
    // differently ordered streams produced missing segments or index
    // panics instead of a clean re-encode decision.
    use frameforge_media_probe::StreamKind;
    let mapped = |result: &frameforge_media_probe::ProbeResult| -> Vec<StreamParams> {
        result
            .streams
            .iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    StreamKind::Video | StreamKind::Audio | StreamKind::Subtitle
                )
            })
            .map(StreamParams::from_stream_info)
            .collect()
    };
    let mapped_kinds = |result: &frameforge_media_probe::ProbeResult| -> Vec<StreamKind> {
        result
            .streams
            .iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    StreamKind::Video | StreamKind::Audio | StreamKind::Subtitle
                )
            })
            .map(|s| s.kind.clone())
            .collect()
    };

    let mut probed: Vec<(PathBuf, Vec<StreamKind>, Vec<StreamParams>)> =
        Vec::with_capacity(unique.len());
    for path in &unique {
        let result = probe(path)
            .map_err(|e| FrameForgeError::Probe(format!("{}: {}", path.display(), e)))?;
        if !result
            .streams
            .iter()
            .any(|s| matches!(s.kind, StreamKind::Video))
        {
            return Err(FrameForgeError::Compatibility(format!(
                "no video stream in {}",
                path.display()
            )));
        }
        let kinds = mapped_kinds(&result);
        let params = mapped(&result);
        probed.push((path.clone(), kinds, params));
    }

    // Use the first clip as the reference for stream layout + parameters.
    let (_, ref_kinds, ref_params) = &probed[0];

    let mut reasons = Vec::new();
    for (path, kinds, params) in &probed[1..] {
        if kinds.len() != ref_kinds.len() {
            reasons.push(format!(
                "{}: mapped stream count mismatch: {} vs {} in first clip",
                path.display(),
                kinds.len(),
                ref_kinds.len()
            ));
            continue;
        }
        for (i, (ref_kind, kind)) in ref_kinds.iter().zip(kinds.iter()).enumerate() {
            if ref_kind != kind {
                reasons.push(format!(
                    "{}: stream {i} kind mismatch: {kind:?} vs {ref_kind:?} in first clip",
                    path.display()
                ));
                continue;
            }
            let item_reasons = ref_params[i].compatible_with(&params[i]);
            if !item_reasons.is_empty() {
                reasons.push(format!(
                    "{}: stream {i} ({kind:?}): {}",
                    path.display(),
                    item_reasons.join(", ")
                ));
            }
        }
    }

    let lossless_possible = reasons.is_empty();
    let alternative = if lossless_possible {
        "stream-copy".into()
    } else {
        "re-encode with normalization (scale/fps/audio-resample)".into()
    };

    Ok(CompatibilityReport {
        lossless_possible,
        reasons,
        alternative,
    })
}

/// Analyze compatibility across tracks using real probe data.
fn analyze_compatibility_tracks(tracks: &[Track]) -> Result<CompatibilityReport> {
    analyze_compatibility_tracks_with_clips(tracks, &[])
}

/// As [`analyze_compatibility_tracks`], but deriving items from `clips` for
/// tracks that carry none — exactly the items `plan_export` uses (see
/// `track_items`). Without this, a clips-only EDL would report vacuously
/// "compatible" because no track items were ever inspected.
fn analyze_compatibility_tracks_with_clips(
    tracks: &[Track],
    clips: &[Clip],
) -> Result<CompatibilityReport> {
    // Collect enabled video items' paths from all tracks (de-duplicated inside
    // analyze_compatibility_paths).
    let mut paths: Vec<PathBuf> = Vec::new();
    for track in tracks {
        if matches!(track.kind, TrackKind::Video) {
            for item in track_items(track, clips).iter() {
                if item.enabled {
                    paths.push(item.path.clone());
                }
            }
        }
    }
    analyze_compatibility_paths(&paths)
}

/// Public compatibility analyzer.
pub fn analyze_compatibility(tracks: &[Track]) -> Result<CompatibilityReport> {
    analyze_compatibility_tracks(tracks)
}

/// Validate an EDL: items non-overlapping per track, times monotonic.
pub fn validate_edl(edl: &Edl) -> Result<()> {
    for track in &edl.tracks {
        let mut sorted_items: Vec<_> = track.items.iter().collect();
        sorted_items.sort_by(|a, b| {
            a.timeline_start
                .to_seconds()
                .total_cmp(&b.timeline_start.to_seconds())
        });

        let mut prev_end: Option<(Timestamp, u64)> = None;
        for item in sorted_items {
            if !item.enabled {
                continue;
            }

            let item_end = item.timeline_end();
            if item_end.to_seconds() <= item.timeline_start.to_seconds() {
                return Err(FrameForgeError::InvalidEdl(format!(
                    "track {}: item {} end must be after start",
                    track.name, item.id.0
                )));
            }
            if let Some((pe, prev_id)) = prev_end {
                if item.timeline_start.to_seconds() < pe.to_seconds() {
                    return Err(FrameForgeError::InvalidEdl(format!(
                        "track {}: overlapping items {} and {}",
                        track.name, prev_id, item.id.0
                    )));
                }
            }
            prev_end = Some((item_end, item.id.0));
        }
    }
    Ok(())
}

/// Ripple edit: shift all items after a given time on a track by a delta.
pub fn ripple_edit(track: &mut Track, after_time: Timestamp, delta_seconds: f64) {
    if track.locked {
        return;
    }

    for item in &mut track.items {
        if item.timeline_start.to_seconds() >= after_time.to_seconds() {
            // Convert the delta into EACH item's own timebase: items may
            // carry different timebases, and adding ticks computed in
            // `after_time`'s timebase (or stamping that timebase onto the
            // item) would shift them by the wrong amount.
            let factor = item.timeline_start.tb.as_f64();
            let delta_ticks = if factor == 0.0 || !factor.is_finite() || !delta_seconds.is_finite()
            {
                0
            } else {
                (delta_seconds / factor).round() as i64
            };
            item.timeline_start = Timestamp::new(
                item.timeline_start.value + delta_ticks,
                item.timeline_start.tb,
            );
        }
    }

    // Re-sort items after ripple
    track.items.sort_by(|a, b| {
        a.timeline_start
            .to_seconds()
            .total_cmp(&b.timeline_start.to_seconds())
    });
}

/// Insert a new item at a specific time, ripple-shifting subsequent items.
pub fn insert_item_ripple(
    track: &mut Track,
    mut item: TimelineItem,
    at_time: Timestamp,
) -> Result<()> {
    if track.locked {
        return Err(FrameForgeError::InvalidEdl("Track is locked".into()));
    }

    let item_duration = item.duration_seconds();
    item.timeline_start = at_time;
    item.track_index = track.index.unwrap_or(0);

    // Ripple shift existing items
    ripple_edit(track, at_time, item_duration);

    track.items.push(item);
    track.items.sort_by(|a, b| {
        a.timeline_start
            .to_seconds()
            .total_cmp(&b.timeline_start.to_seconds())
    });

    Ok(())
}

/// Remove an item and ripple-close the gap.
pub fn remove_item_ripple(track: &mut Track, item_id: u64) -> Result<()> {
    if track.locked {
        return Err(FrameForgeError::InvalidEdl("Track is locked".into()));
    }

    let item_index = track.items.iter().position(|i| i.id.0 == item_id);
    if let Some(idx) = item_index {
        let item = &track.items[idx];
        let item_duration = item.duration_seconds();
        let item_start = item.timeline_start;

        track.items.remove(idx);

        // Ripple close the gap (negative delta)
        ripple_edit(track, item_start, -item_duration);
    }

    Ok(())
}

/// Trim an item (adjust in/out points) with optional ripple.
pub fn trim_item(
    track: &mut Track,
    item_id: u64,
    new_start: Option<Timestamp>,
    new_end: Option<Timestamp>,
    ripple: bool,
) -> Result<()> {
    if track.locked {
        return Err(FrameForgeError::InvalidEdl("Track is locked".into()));
    }

    let item = track
        .item_by_id_mut(frameforge_core_types::ItemId(item_id))
        .ok_or_else(|| FrameForgeError::InvalidEdl("Item not found".into()))?;

    let old_start = item.timeline_start;
    let old_end = item.timeline_end();
    let old_duration = item.duration_seconds();

    if let Some(start) = new_start {
        // Adjust source range start
        let offset = start.to_seconds() - old_start.to_seconds();
        let source_start_seconds = item.source_range.start.to_seconds() + offset;
        item.source_range.start =
            Timestamp::from_seconds(source_start_seconds, item.source_range.start.tb);
        item.timeline_start = start;
    }

    if let Some(end) = new_end {
        // Adjust source range end
        let source_end_seconds = item.source_range.start.to_seconds()
            + (end.to_seconds() - item.timeline_start.to_seconds());
        item.source_range.end =
            Timestamp::from_seconds(source_end_seconds, item.source_range.end.tb);
    }

    let new_duration = item.duration_seconds();
    let duration_delta = new_duration - old_duration;

    if ripple && duration_delta != 0.0 {
        ripple_edit(track, old_end, duration_delta);
    }

    // Re-sort
    track.items.sort_by(|a, b| {
        a.timeline_start
            .to_seconds()
            .total_cmp(&b.timeline_start.to_seconds())
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use frameforge_core_types::{
        Container, Edl, ExportMode, ExportSettings, ItemId, SourceId, TimeRange, Timebase,
        TimelineItem, Timestamp, Track, TrackKind,
    };

    fn tb() -> Timebase {
        Timebase::new(1, 1000)
    }

    #[test]
    fn validate_non_overlapping_ok() {
        let edl = Edl {
            version: 1,
            clips: vec![],
            tracks: vec![
                Track::new(TrackKind::Video, 0, "Video 1".into()),
                Track::new(TrackKind::Audio, 1, "Audio 1".into()),
            ],
            export: ExportSettings {
                mode: ExportMode::StreamCopy,
                preset: "fast".into(),
                container: Container::Mp4,
                vcodec: None,
                acodec: None,
                width: None,
                height: None,
                fps_num: None,
                fps_den: None,
                audio_sample_rate: None,
                audio_channels: None,
                destination: std::path::PathBuf::from("out.mp4"),
            },
        };
        assert!(validate_edl(&edl).is_ok());
    }

    #[test]
    fn ripple_edit_shifts_items() {
        let mut track = Track::new(TrackKind::Video, 0, "V1".into());
        let item1 = TimelineItem {
            id: ItemId::new(),
            source_id: SourceId(1),
            name: "Clip 1".into(),
            path: "a.mp4".into(),
            source_range: TimeRange::new(Timestamp::new(0, tb()), Timestamp::new(5000, tb())),
            timeline_start: Timestamp::new(0, tb()),
            track_index: 0,
            transition_in: None,
            transition_out: None,
            volume: 1.0,
            opacity: 1.0,
            enabled: true,
            locked: false,
        };
        let item2 = TimelineItem {
            id: ItemId::new(),
            source_id: SourceId(2),
            name: "Clip 2".into(),
            path: "b.mp4".into(),
            source_range: TimeRange::new(Timestamp::new(0, tb()), Timestamp::new(5000, tb())),
            timeline_start: Timestamp::new(5000, tb()),
            track_index: 0,
            transition_in: None,
            transition_out: None,
            volume: 1.0,
            opacity: 1.0,
            enabled: true,
            locked: false,
        };
        track.items = vec![item1, item2];

        ripple_edit(&mut track, Timestamp::new(0, tb()), 2.0); // Shift by 2 seconds

        assert_eq!(track.items[0].timeline_start.to_seconds(), 2.0);
        assert_eq!(track.items[1].timeline_start.to_seconds(), 7.0);
    }

    fn base_edl() -> Edl {
        let mut track = Track::new(TrackKind::Video, 0, "V1".into());
        track.items = vec![TimelineItem {
            id: ItemId::new(),
            source_id: SourceId(1),
            name: "Clip 1".into(),
            path: "a.mp4".into(),
            source_range: TimeRange::new(Timestamp::new(0, tb()), Timestamp::new(5000, tb())),
            timeline_start: Timestamp::new(0, tb()),
            track_index: 0,
            transition_in: None,
            transition_out: None,
            volume: 1.0,
            opacity: 1.0,
            enabled: true,
            locked: false,
        }];
        Edl {
            version: 1,
            clips: vec![],
            tracks: vec![track],
            export: ExportSettings {
                mode: ExportMode::StreamCopy,
                preset: "fast".into(),
                container: Container::Mp4,
                vcodec: None,
                acodec: None,
                width: None,
                height: None,
                fps_num: None,
                fps_den: None,
                audio_sample_rate: None,
                audio_channels: None,
                destination: std::path::PathBuf::from("out.mp4"),
            },
        }
    }

    #[test]
    fn reject_unapplied_accepts_plain_edl() {
        assert!(reject_unapplied_settings(&base_edl()).is_ok());
    }

    #[test]
    fn reject_unapplied_rejects_dead_export_settings() {
        let mut edl = base_edl();
        edl.export.vcodec = Some("libx265".into());
        let err = reject_unapplied_settings(&edl).expect_err("vcodec must be rejected");
        assert!(
            err.to_string().contains("vcodec"),
            "unexpected error: {err}"
        );

        let mut edl = base_edl();
        edl.export.width = Some(1280);
        let err = reject_unapplied_settings(&edl).expect_err("width must be rejected");
        assert!(err.to_string().contains("width"), "unexpected error: {err}");

        let mut edl = base_edl();
        edl.export.audio_sample_rate = Some(48000);
        let err = reject_unapplied_settings(&edl).expect_err("audio_sample_rate must be rejected");
        assert!(
            err.to_string().contains("audio_sample_rate"),
            "unexpected error: {err}"
        );

        let mut edl = base_edl();
        edl.export.container = Container::Mkv;
        let err = reject_unapplied_settings(&edl).expect_err("container conflict must be rejected");
        assert!(
            err.to_string().contains("container"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn reject_unapplied_rejects_item_and_track_settings() {
        let mut edl = base_edl();
        edl.tracks[0].items[0].volume = 0.5;
        let err = reject_unapplied_settings(&edl).expect_err("volume must be rejected");
        assert!(
            err.to_string().contains("volume"),
            "unexpected error: {err}"
        );

        let mut edl = base_edl();
        edl.tracks[0].items[0].opacity = 0.5;
        assert!(reject_unapplied_settings(&edl).is_err());

        let mut edl = base_edl();
        edl.tracks[0].items[0].transition_in =
            Some(frameforge_core_types::Transition::CrossDissolve { duration: 0.5 });
        assert!(reject_unapplied_settings(&edl).is_err());

        let mut edl = base_edl();
        edl.tracks[0].muted = true;
        let err = reject_unapplied_settings(&edl).expect_err("muted must be rejected");
        assert!(err.to_string().contains("muted"), "unexpected error: {err}");
    }

    #[test]
    fn compatible_with_strict_extradata_rule() {
        let a = StreamParams::from_stream_info(&frameforge_media_probe::StreamInfo {
            index: 0,
            kind: frameforge_media_probe::StreamKind::Video,
            codec: "h264".into(),
            codec_type: "video".into(),
            profile: Some("high".into()),
            extradata: Some(vec![1, 2, 3]),
            width: Some(320),
            height: Some(240),
            fps_num: Some(30),
            fps_den: Some(1),
            timebase_num: 1,
            timebase_den: 15360,
            pix_fmt: Some("yuv420p".into()),
            sample_rate: None,
            channels: None,
            start_time: None,
        });
        // Identical incl. extradata -> compatible.
        assert!(a.compatible_with(&a.clone()).is_empty());
        // One-sided extradata (MP4 vs TS shape) -> incompatible.
        let mut b = a.clone();
        b.extradata = None;
        let reasons = a.compatible_with(&b);
        assert!(
            reasons.iter().any(|r| r.contains("extradata")),
            "expected extradata reason, got {reasons:?}"
        );
        // Differing extradata -> incompatible.
        let mut c = a.clone();
        c.extradata = Some(vec![9, 9, 9]);
        assert!(a
            .compatible_with(&c)
            .iter()
            .any(|r| r.contains("extradata")));
    }

    #[test]
    fn reject_unapplied_ignores_disabled_tracks_and_items() {
        let mut edl = base_edl();
        edl.tracks[0].items[0].volume = 0.5;
        edl.tracks[0].items[0].enabled = false;
        edl.tracks[0].muted = true;
        edl.tracks[0].enabled = false;
        assert!(reject_unapplied_settings(&edl).is_ok());
    }
}
