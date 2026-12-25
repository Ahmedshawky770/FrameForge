//! Smart rendering: copy keyframe-aligned GOPs and re-encode only boundary GOPs.
//!
//! A full re-encode is the slowest correct option: every frame is decoded and
//! passed through libx264.  Smart rendering keeps the compressed packets for
//! every GOP that lies completely inside a kept range and only re-encodes the
//! GOPs that contain a cut point.  The copied packets are bit-identical to the
//! source, so this is both faster and higher quality than a full re-encode.
//!
//! Correctness requirements handled here:
//!
//! * **Frame accuracy** – a cut inside a GOP re-encodes that GOP and discards
//!   frames outside `[start, end)` before encoding, so the output starts on the
//!   exact requested frame.
//! * **No parameter-set corruption** – copied and re-encoded packets may carry
//!   different SPS/PPS (different rate-control settings produce different PPS).
//!   MP4 `avc1` cannot express that.  When the encoder's extradata differs from
//!   the source's, the output uses the `avc3` sample entry and every keyframe
//!   is prefixed with its own in-band SPS/PPS.
//! * **Continuous timestamps** – the output timeline is a concatenation of the
//!   kept ranges.  Each part starts at the current output position; encoder
//!   PTS/DTS are rebased onto it.  The source start time is never added to the
//!   output timeline (that bug produced multi-minute gaps for multi-segment
//!   re-encodes).
//! * **Audio sync** – audio is re-encoded for the whole output with a single
//!   continuous sample counter.  Audio is cheap next to video and this avoids
//!   AAC priming/padding gaps at every cut.

use crate::{
    atomic_write_validated, is_drain_end, normalize_video_frame, open_video_encoder,
    output_format_from_extension, parse_pixel_format, pick_supported_sample_format,
    resolve_video_encoder, select_audio_encoder, set_last_encoder_report, software_h264, AudioFifo,
    CancelToken, EncoderReport, ExportExecutor, ProgressCallback, SyncPlan, VideoEncoderParams,
    VideoEncoderSpec,
};
use ffmpeg_next::{codec, encoder, format, media, packet, Codec, Dictionary};
use frameforge_core_types::{Clip, FrameForgeError, PathBuf, Result, SourceId};
use frameforge_edit_engine::ExportPlan;
use frameforge_media_probe::{build_keyframe_index_cached, KeyframeIndex};
use std::collections::HashMap;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// `MKTAG('a','v','c','1')`.
const AVC1_TAG: u32 = 0x3163_7661;
const AVC3_TAG: u32 = 0x3363_7661;

const EPS: f64 = 1e-9;
const ALIGN_EPS: f64 = 1e-6;
// Smart-cut thresholds.
const REENCODE_RATIO_LIMIT: f64 = 0.25;
const WHOLE_FILE_TOL_FACTOR: f64 = 0.1;
const WHOLE_FILE_TOL_MIN: f64 = 1.0;
const WHOLE_FILE_END_TOL: f64 = 0.25;

// Safe accessors for ffmpeg-next stream parameters (contain the only unsafe
// pointer dereferences needed for these fields).
fn stream_param_sample_rate(ist: &ffmpeg_next::Stream) -> i32 {
    unsafe { (*ist.parameters().as_ptr()).sample_rate }
}
fn stream_param_channels(ist: &ffmpeg_next::Stream) -> i32 {
    unsafe { (*ist.parameters().as_ptr()).channels }
}
fn stream_param_channel_layout(ist: &ffmpeg_next::Stream) -> u64 {
    unsafe { (*ist.parameters().as_ptr()).channel_layout }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartKind {
    Copy,
    Reencode,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Part {
    pub(crate) kind: PartKind,
    /// Media-relative seconds.
    pub(crate) start: f64,
    pub(crate) end: f64,
}

impl Part {
    fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// One audio-sync event on the nominal output timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SyncEvent {
    /// Nominal (source-mapped, pre-correction) sample position at which the
    /// event takes effect. Compared against the transcoder's cumulative
    /// source-sample counter, not the presented position.
    at: i64,
    /// Signed delta in output samples. Positive inserts silence (audio later);
    /// negative drops samples (audio earlier).
    delta: i64,
    /// For a negative delta produced by a negative range offset: the nominal
    /// position of the range end. The drop must never outlive this position,
    /// otherwise samples outside the range would be removed. `None` for the
    /// global offset and for the drop that ends a positive range offset.
    restore_at: Option<i64>,
}

/// A sample-drop request created by a negative sync delta.
#[derive(Debug)]
struct DropRequest {
    /// Samples that still have to be removed from the FIFO.
    remaining: i64,
    /// Samples already removed. This is exactly the amount of silence needed
    /// at `restore_at` to put the timeline back where it was before the range.
    applied: i64,
    /// Nominal position at which the owning range ends. The request must
    /// stop dropping there even if it could not be satisfied inside the
    /// range, so a correction can never leak into later audio (for example
    /// the next export segment). `None` means the drop must run to
    /// completion (global offset, or the restoring drop of a positive range
    /// offset).
    restore_at: Option<i64>,
}

/// Tracks sync events and pending drops for one audio stream across every
/// segment of an export.
///
/// The event cursor is monotonic: each event is applied exactly once, no matter
/// how many export segments are processed. This is the key invariant that keeps
/// a negative offset from being re-applied (and re-accumulated) at every
/// segment boundary.
#[derive(Debug, Default)]
struct SyncState {
    events: Vec<SyncEvent>,
    next_event: usize,
    drops: Vec<DropRequest>,
    /// Net shift (in presented samples) that sync corrections have applied
    /// to the audio stream so far: silence inserted counts positive,
    /// samples actually dropped count negative. A range's drop and its
    /// restoring silence cancel out, so after a range completes the shift
    /// returns to whatever the global/other ranges have accumulated. The
    /// segment-boundary timestamp alignment uses this to avoid undoing a
    /// still-active correction (e.g. a negative global offset) at joins.
    shift: i64,
}

impl SyncState {
    fn new(events: Vec<SyncEvent>) -> Self {
        Self {
            events,
            next_event: 0,
            drops: Vec::new(),
            shift: 0,
        }
    }

    /// Net presented-sample shift applied by sync corrections so far.
    fn shift(&self) -> i64 {
        self.shift
    }

    /// Record silence inserted by a positive sync delta (or a restore).
    fn record_silence(&mut self, samples: i64) {
        if samples > 0 {
            self.shift += samples;
        }
    }

    /// Called once at the start of every export segment with the nominal
    /// (source-sample) position the segment begins at.
    ///
    /// A drop whose range already ended before this segment must not remove
    /// audio from the new segment. The request is kept with `remaining = 0`
    /// (instead of being deleted) so the range-end event can still learn how
    /// much was actually dropped and restore the timeline exactly.
    fn begin_segment(&mut self, position: i64) {
        for drop in &mut self.drops {
            if drop.restore_at.is_some_and(|end| end <= position) {
                drop.remaining = 0;
            }
        }
    }

    /// Take all events due at nominal (source-sample) `position`; each event
    /// is returned once.
    fn take_due(&mut self, position: i64) -> Vec<SyncEvent> {
        let mut due = Vec::new();
        while self.next_event < self.events.len() && self.events[self.next_event].at <= position {
            due.push(self.events[self.next_event]);
            self.next_event += 1;
        }
        due
    }

    /// Register a negative delta. `restore_at` is the range end for negative
    /// range offsets and `None` otherwise.
    fn request_drop(&mut self, samples: i64, restore_at: Option<i64>) {
        if samples <= 0 {
            return;
        }
        self.drops.push(DropRequest {
            remaining: samples,
            applied: 0,
            restore_at,
        });
    }

    /// Samples still waiting to be dropped.
    fn pending_drop(&self) -> i64 {
        self.drops.iter().map(|d| d.remaining).sum()
    }

    /// Remove up to `available` samples from the pending drop queue.
    /// Returns how many samples the caller must discard.
    fn take_drop(&mut self, available: usize) -> usize {
        let mut left = available;
        for drop in &mut self.drops {
            if left == 0 {
                break;
            }
            let take = drop.remaining.min(left as i64);
            drop.remaining -= take;
            drop.applied += take;
            self.shift -= take;
            left -= take as usize;
        }
        available - left
    }

    /// Finish the negative range whose end is `position` and return the number
    /// of samples actually dropped inside it. That exact amount of silence is
    /// what restores the nominal timeline after the range; the remaining
    /// unfilled part of the drop is discarded so it cannot affect audio that
    /// follows the range.
    fn settle_restore(&mut self, position: i64) -> i64 {
        let Some(index) = self
            .drops
            .iter()
            .position(|d| d.restore_at == Some(position))
        else {
            return 0;
        };
        self.drops.remove(index).applied
    }
}

/// One sync range after mapping from source seconds onto the output
/// timeline (seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
struct OutputSyncRange {
    start: f64,
    end: f64,
    offset: f64,
}

/// Map source-timeline sync ranges onto the output timeline of an export.
///
/// Sync ranges are authored against the *source* playhead (the seconds the
/// user sees while watching the file), but the export timeline is a
/// concatenation of the planned segments rebased to zero: a segment
/// `[seg_start, seg_end]` of the source occupies
/// `[output_base, output_base + seg_end - seg_start]` of the output, where
/// `output_base` is the summed duration of the previous segments. A range
/// therefore applies only where it intersects an exported segment, at the
/// output position of that intersection:
///
/// ```text
/// range [60, 90] + segment [60, 90] at output base 0  -> output [0, 30]
/// range [60, 90] + segments [0, 60], [60, 90]         -> output [60, 90]
/// range [30, 75] + segment [60, 90]                   -> output [0, 15]
/// range [0, 30]  + segment [60, 90]                   -> (not exported: none)
/// ```
///
/// Intersections that are adjacent in the output *and* contiguous in the
/// source (a range spanning a segment boundary of the same continuous
/// source) are merged into one interval, so the offset is applied once
/// across the join instead of being restored and re-applied there. A range
/// intersecting the same source moment exported twice produces one output
/// interval per occurrence. `segments` are `(source_start, source_end)`
/// pairs in output order.
fn map_sync_ranges_to_output(
    ranges: &[crate::SyncRange],
    segments: &[(f64, f64)],
) -> Vec<OutputSyncRange> {
    let mut out: Vec<OutputSyncRange> = Vec::new();
    for range in ranges {
        if range.offset.abs() <= 1e-6 || range.end <= range.start {
            continue;
        }
        // (output_start, output_end, source_start, source_end) of the
        // interval currently being accumulated for this range.
        let mut current: Option<(f64, f64, f64, f64)> = None;
        let mut output_base = 0.0f64;
        for &(seg_start, seg_end) in segments {
            let seg_start = seg_start.max(0.0);
            let seg_end = seg_end.max(seg_start);
            let src_start = range.start.max(seg_start);
            let src_end = range.end.min(seg_end);
            if src_end > src_start {
                let out_start = output_base + (src_start - seg_start);
                let out_end = output_base + (src_end - seg_start);
                match current {
                    // Output-adjacent and source-contiguous: the range
                    // simply continues across this segment join.
                    Some((_, cur_out_end, _, cur_src_end))
                        if (cur_out_end - out_start).abs() < 1e-9
                            && (cur_src_end - src_start).abs() < 1e-9 =>
                    {
                        current = Some((current.unwrap().0, out_end, current.unwrap().2, src_end));
                    }
                    _ => {
                        if let Some((s, e, _, _)) = current.take() {
                            out.push(OutputSyncRange {
                                start: s,
                                end: e,
                                offset: range.offset,
                            });
                        }
                        current = Some((out_start, out_end, src_start, src_end));
                    }
                }
            }
            output_base += seg_end - seg_start;
        }
        if let Some((s, e, _, _)) = current.take() {
            out.push(OutputSyncRange {
                start: s,
                end: e,
                offset: range.offset,
            });
        }
    }
    out
}

/// Whether an MP2 audio stream may be stream-copied into an MPEG-TS output.
///
/// Copying preserves the packets bit-exactly, which is exactly why it cannot
/// carry an audio-sync correction: applying an offset requires decoding,
/// shifting samples, and re-encoding. When a sync plan is active the stream
/// must go through the transcoder like every other codec.
#[allow(clippy::too_many_arguments)]
fn audio_stream_copied(
    is_ts: bool,
    is_mp2: bool,
    is_aac: bool,
    is_mp4_or_mkv: bool,
    source_is_ts: bool,
    sync_active: bool,
    requested_rate: Option<u32>,
    requested_channels: Option<u32>,
    source_rate: Option<u32>,
    source_channels: Option<u32>,
) -> bool {
    if sync_active {
        return false;
    }
    if is_ts && is_mp2 {
        return true;
    }
    if is_aac && is_mp4_or_mkv && !source_is_ts {
        if let (Some(r), Some(sr)) = (requested_rate, source_rate) {
            if r != sr {
                return false;
            }
        }
        if let (Some(c), Some(sc)) = (requested_channels, source_channels) {
            if c != sc {
                return false;
            }
        }
        return true;
    }
    false
}

/// Silence (in output samples) to insert before the first kept audio frame
/// of a segment so the frame lands at its presentation position within the
/// segment. `frame_seconds` is the frame's start on the timeline shared
/// with the video track (both streams measured from the video stream's
/// start time — subtracting the audio stream's own start time would erase
/// the genuine inter-stream start offset). Zero when the frame starts at
/// or before the segment start.
#[allow(dead_code)]
fn segment_alignment_gap_samples(frame_seconds: f64, seg_start: f64, out_rate: f64) -> i64 {
    if out_rate <= 0.0 {
        return 0;
    }
    ((frame_seconds - seg_start).max(0.0) * out_rate).round() as i64
}

/// Convert an audio-sync plan into events on the output sample timeline.
///
/// Each mapped range produces two events: one at `start` that applies the
/// offset and one at `end` that undoes it. A negative range offset is a
/// sample drop at the range start plus an equal silence insertion at the
/// range end, so the drop carries a `restore_at` deadline and can never
/// remove audio outside the range.
///
/// `segments` are the planned segments as `(source_start, source_end)`
/// seconds in output order; ranges are mapped through them (see
/// [`map_sync_ranges_to_output`]). The global offset needs no mapping: it
/// applies to the whole output by definition.
fn build_sync_events(
    sync: Option<&SyncPlan>,
    rate: u32,
    segments: &[(f64, f64)],
) -> Vec<SyncEvent> {
    let mut events = Vec::new();
    let Some(sync) = sync else {
        return events;
    };
    if !sync.is_active() || rate == 0 {
        return events;
    }
    let r = rate as f64;
    if sync.global.abs() > 1e-6 {
        events.push(SyncEvent {
            at: 0,
            delta: (sync.global * r).round() as i64,
            restore_at: None,
        });
    }
    for range in map_sync_ranges_to_output(&sync.ranges, segments) {
        let start = (range.start * r).round() as i64;
        let end = (range.end * r).round() as i64;
        let delta = (range.offset * r).round() as i64;
        if end <= start || delta == 0 {
            continue;
        }
        events.push(SyncEvent {
            at: start,
            delta,
            restore_at: if delta < 0 { Some(end) } else { None },
        });
        // The end event of a positive range offset is a catch-up drop that
        // must only consume post-range audio.  When the range ends at the
        // end of the export there is nothing after it to drop, so the drop
        // carries a deadline at the range end and is discarded there instead
        // of eating the tail (source-window sync semantics).
        events.push(SyncEvent {
            at: end,
            delta: -delta,
            restore_at: if delta > 0 { Some(end) } else { None },
        });
    }
    events.sort_by_key(|ev| ev.at);
    events
}

struct AudioTranscoder {
    decoder: codec::decoder::Audio,
    encoder: encoder::Audio,
    ost_index: usize,
    time_base: ffmpeg_next::Rational,
    next_pts: i64,
    resampler: Option<ffmpeg_next::software::resampling::Context>,
    /// Fixed number of samples the encoder expects per frame (0 = variable).
    frame_size: usize,
    fifo_format: ffmpeg_next::format::Sample,
    fifo_layout: ffmpeg_next::channel_layout::ChannelLayout,
    /// Buffers decoded/resampled samples until a complete encoder frame is
    /// available.  Source codecs such as MP2 emit 1152-sample frames while
    /// AAC expects 1024; passing those frames straight to `send_frame` fails
    /// with EINVAL at the very end of an otherwise successful export.
    fifo: Option<AudioFifo>,
    /// Cumulative source (nominal-timeline) samples consumed so far, in
    /// output-rate samples, counted before sync silence/drops are applied.
    /// The stream-start alignment gap (audio beginning after the video
    /// origin) is included, so this equals the nominal position of the
    /// next audio sample.
    /// Sync events and drop deadlines are evaluated against this counter —
    /// never against `next_pts`, which sync corrections themselves shift
    /// (inserted silence advances it, dropped samples retard it). Judging
    /// range-end events by the presented counter ends a positive offset
    /// early (its tail is dropped) and lets a negative offset leak past
    /// its range end; the nominal counter fires both at the source
    /// position they were authored for.
    source_pts: i64,
    /// Genuine inter-stream start offset: audio stream start time minus
    /// video stream start time (seconds). Positive means audio starts after
    /// video (e.g. MPEG-TS captures where audio is delayed). Used by
    /// `process_audio` to insert the correct initial silence gap so the
    /// output timeline starts at t=0 for both streams together.
    #[allow(dead_code)]
    audio_start_offset_seconds: f64,
    /// Audio-sync event cursor and pending negative-delta drops.
    sync: SyncState,
}

/// Convert an Annex B H.264 byte stream to AVCC (length-prefixed) NAL units.
fn annexb_to_avcc(data: &[u8]) -> Vec<u8> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i..].starts_with(&[0, 0, 0, 1]) {
            starts.push(i);
            i += 4;
        } else if data[i..].starts_with(&[0, 0, 1]) {
            starts.push(i);
            i += 3;
        } else {
            i += 1;
        }
    }
    if starts.is_empty() {
        return data.to_vec();
    }
    let mut out = Vec::with_capacity(data.len());
    for (idx, &start) in starts.iter().enumerate() {
        let sc_len = if data[start..].starts_with(&[0, 0, 0, 1]) {
            4
        } else {
            3
        };
        let nal_start = start + sc_len;
        let nal_end = starts.get(idx + 1).copied().unwrap_or(data.len());
        let nal = &data[nal_start..nal_end];
        if nal.is_empty() {
            continue;
        }
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    out
}

/// Check whether the first video packet at or after `start` is a real IDR
/// (NAL type 5).  Returns false for open-GOP sources where the keyframe is
/// an I-frame that references a previous GOP.
#[allow(dead_code)]
fn parse_pps_debug(pps: &[u8]) -> (u32, u32, u32, u32, u32) {
    if pps.len() < 2 {
        return (0, 0, 0, 0, 0);
    }
    let rbsp = nal_rbsp(&pps[1..]);
    let mut r = BitReader::new(&rbsp);
    let pps_id = r.ue().unwrap_or(0);
    let sps_id = r.ue().unwrap_or(0);
    let entropy = r.u(1).unwrap_or(0);
    let _bottom = r.u(1).unwrap_or(0);
    let _slice_groups = r.ue().unwrap_or(0);
    let ref_l0 = r.ue().unwrap_or(0);
    let _ref_l1 = r.ue().unwrap_or(0);
    let wp = r.u(1).unwrap_or(0);
    let _wbp = r.u(2).unwrap_or(0);
    (pps_id, sps_id, entropy, ref_l0, wp)
}
pub(crate) fn first_packet_is_idr(
    ictx: &mut format::context::Input,
    video_ist_index: usize,
    start_offset_seconds: f64,
    start: f64,
) -> bool {
    let seek_target_seconds = start_offset_seconds + start;
    let seek_pts = (seek_target_seconds * 1_000_000.0) as i64;
    if ictx.seek(seek_pts, i64::MIN..seek_pts).is_err() {
        return false;
    }
    for (stream, pkt) in ictx.packets() {
        if stream.index() != video_ist_index {
            continue;
        }
        let data = pkt.data().unwrap_or(&[]);
        // Annex B: scan NALs
        {
            let mut i = 0;
            while i < data.len() {
                let (prefix, nal_start) =
                    if i + 4 <= data.len() && data[i..].starts_with(&[0, 0, 0, 1]) {
                        (4usize, i + 4)
                    } else if i + 3 <= data.len() && data[i..].starts_with(&[0, 0, 1]) {
                        (3usize, i + 3)
                    } else {
                        i += 1;
                        continue;
                    };
                // find next start code
                let mut j = nal_start;
                while j < data.len() {
                    if j + 3 <= data.len()
                        && (data[j..].starts_with(&[0, 0, 0, 1])
                            || data[j..].starts_with(&[0, 0, 1]))
                    {
                        break;
                    }
                    j += 1;
                }
                if nal_start < data.len() {
                    let nal_type = data[nal_start] & 0x1f;
                    if nal_type == 5 {
                        return true;
                    }
                    if nal_type == 1 || nal_type == 2 || nal_type == 3 || nal_type == 4 {
                        return false;
                    }
                }
                i = j;
                let _ = prefix;
            }
        }
        // AVCC: length-prefixed NALs
        {
            let mut i = 0;
            while i + 4 <= data.len() {
                let len =
                    u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
                if len == 0 || i + 4 + len > data.len() {
                    break;
                }
                let nal_type = data[i + 4] & 0x1f;
                if nal_type == 5 {
                    return true;
                }
                if nal_type == 1 || nal_type == 2 || nal_type == 3 || nal_type == 4 {
                    return false;
                }
                i += 4 + len;
            }
        }
        return false;
    }
    false
}

/// Split one kept range into copy and re-encode parts.
///
/// A part is copyable only when it starts and ends on keyframes.  The GOP that
/// contains `start` (if `start` is not a keyframe) is re-encoded from `start`
/// to the next keyframe; the GOP that contains `end` is re-encoded from the
/// last keyframe before `end` to `end`.  Everything in between is copied.
pub(crate) fn split_segment(index: &KeyframeIndex, start: f64, end: f64) -> Vec<Part> {
    if end <= start {
        return Vec::new();
    }

    let reencode_all = vec![Part {
        kind: PartKind::Reencode,
        start,
        end,
    }];

    let tb = frameforge_core_types::Timebase::new(1, 1_000_000);
    let ts = |s: f64| frameforge_core_types::Timestamp::from_seconds(s, tb);
    let start_ts = ts(start);
    let end_ts = ts(end);

    let start_kf = index.latest_keyframe_at_or_before(&start_ts);
    let end_kf = index.first_keyframe_at_or_after(&end_ts);

    let start_is_kf = start_kf
        .map(|e| (e.pts.to_seconds() - start).abs() < ALIGN_EPS)
        .unwrap_or(false);
    let end_is_kf = end_kf
        .map(|e| (e.pts.to_seconds() - end).abs() < ALIGN_EPS)
        .unwrap_or(false);

    // First keyframe strictly after `start`; if `start` itself is not a
    // keyframe, the GOP that contains it ends here.
    let next_kf = index
        .first_keyframe_after(&start_ts)
        .map(|e| e.pts.to_seconds())
        .or_else(|| {
            index
                .first_keyframe_at_or_after(&start_ts)
                .map(|e| e.pts.to_seconds())
                .filter(|t| *t > start + ALIGN_EPS)
        });
    // Last keyframe strictly before `end`; if `end` is past the final keyframe
    // (normal end-of-file), the tail GOP runs from here to `end`.
    let last_kf = index
        .last_keyframe_before(&end_ts)
        .map(|e| e.pts.to_seconds());

    let mut parts = Vec::new();
    let mut cursor = start;

    if !start_is_kf {
        let re_end = next_kf.unwrap_or(end).min(end);
        if re_end > start + EPS {
            parts.push(Part {
                kind: PartKind::Reencode,
                start,
                end: re_end,
            });
            cursor = re_end;
        }
    }

    if end_is_kf {
        if end > cursor + EPS {
            parts.push(Part {
                kind: PartKind::Copy,
                start: cursor,
                end,
            });
        }
    } else {
        let copy_end = last_kf.unwrap_or(cursor).max(cursor).min(end);
        if copy_end > cursor + EPS {
            parts.push(Part {
                kind: PartKind::Copy,
                start: cursor,
                end: copy_end,
            });
            cursor = copy_end;
        }
        if end > cursor + EPS {
            parts.push(Part {
                kind: PartKind::Reencode,
                start: cursor,
                end,
            });
        }
    }

    // Merge adjacent parts of the same kind (happens for very short ranges).
    let mut merged: Vec<Part> = Vec::new();
    for part in parts {
        if let Some(last) = merged.last_mut() {
            if last.kind == part.kind && (part.start - last.end).abs() < ALIGN_EPS {
                last.end = part.end;
                continue;
            }
        }
        merged.push(part);
    }

    if merged.is_empty() {
        reencode_all
    } else {
        merged
    }
}

/// Smart-rendering executor: copy GOPs + re-encode boundary GOPs.
/// Actual paths taken during a smart render run (for reporting).
#[derive(Debug, Clone, Default)]
pub(crate) struct SmartRenderOutcome {
    pub video_copied: bool,
    pub audio_path: String,
    pub fallback_reason: Option<String>,
}

pub struct SmartRenderExecutor {
    clips: Vec<Clip>,
    destination: PathBuf,
    encoder_pref: String,
    quality_preset: String,
    target_width: Option<u32>,
    target_height: Option<u32>,
    target_fps_num: Option<u32>,
    target_fps_den: Option<u32>,
    target_pix_fmt: Option<String>,
    audio_sample_rate: Option<u32>,
    audio_channels: Option<u32>,
    /// Re-encode every part instead of copying GOPs.  Used as a correct
    /// fallback when the source/encoder parameter sets differ or when the
    /// caller explicitly asked for a re-encode.
    force_reencode: bool,
    /// Allow avc3 (in-band SPS/PPS) sample entry for MP4 when the encoder's
    /// parameter sets differ from the source's.
    allow_avc3: bool,
    /// Apply +faststart (move moov to front) when true. Default false per
    /// Phase 0 measurement (trailer is O(1)); not yet implemented as remux.
    faststart: bool,
    /// Optional audio-sync plan baked into the export (global + range offsets).
    sync: Option<SyncPlan>,
}

impl SmartRenderExecutor {
    pub fn new(
        clips: Vec<Clip>,
        destination: PathBuf,
        encoder_pref: String,
        quality_preset: String,
    ) -> Self {
        Self {
            clips,
            destination,
            encoder_pref,
            quality_preset,
            target_width: None,
            target_height: None,
            target_fps_num: None,
            target_fps_den: None,
            target_pix_fmt: None,
            audio_sample_rate: None,
            audio_channels: None,
            force_reencode: false,
            allow_avc3: true,
            faststart: false,
            sync: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_normalization(
        mut self,
        width: Option<u32>,
        height: Option<u32>,
        fps_num: Option<u32>,
        fps_den: Option<u32>,
        pix_fmt: Option<String>,
        audio_sample_rate: Option<u32>,
        audio_channels: Option<u32>,
    ) -> Self {
        self.target_width = width;
        self.target_height = height;
        self.target_fps_num = fps_num;
        self.target_fps_den = fps_den;
        self.target_pix_fmt = pix_fmt;
        self.audio_sample_rate = audio_sample_rate;
        self.audio_channels = audio_channels;
        self
    }

    pub fn with_force_reencode(mut self, force: bool) -> Self {
        self.force_reencode = force;
        self
    }

    pub fn with_avc3(mut self, allow: bool) -> Self {
        self.allow_avc3 = allow;
        self
    }

    pub fn with_faststart(mut self, enable: bool) -> Self {
        self.faststart = enable;
        self
    }

    /// Bake an audio-sync plan (global + per-range offsets) into the export.
    pub fn with_audio_sync(mut self, sync: Option<SyncPlan>) -> Self {
        self.sync = sync;
        self
    }

    fn build_clip_map(&self) -> HashMap<SourceId, PathBuf> {
        self.clips.iter().map(|c| (c.id, c.path.clone())).collect()
    }
}

impl ExportExecutor for SmartRenderExecutor {
    fn run(
        &mut self,
        plan: &ExportPlan,
        progress: &ProgressCallback,
        cancel: &CancelToken,
    ) -> Result<()> {
        ffmpeg_next::init()
            .map_err(|e| FrameForgeError::Export(format!("ffmpeg init failed: {e}")))?;
        ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);

        if plan.segments.is_empty() {
            return Err(FrameForgeError::Export("no segments in plan".into()));
        }

        let clip_map = self.build_clip_map();
        let estimate = crate::estimate_output_bytes(plan, &clip_map)?;
        crate::ensure_disk_space(&self.destination, estimate)?;
        let output_format = output_format_from_extension(&self.destination);
        let destination = self.destination.clone();
        let encoder_pref = self.encoder_pref.clone();
        let quality_preset = self.quality_preset.clone();
        let width = self.target_width;
        let height = self.target_height;
        let fps_num = self.target_fps_num;
        let fps_den = self.target_fps_den;
        let pix_fmt = self.target_pix_fmt.clone();
        let audio_sample_rate = self.audio_sample_rate;
        let audio_channels = self.audio_channels;
        let sync = self.sync.clone();

        let run_source_sps_pps = (|| {
            let seg = plan.segments.first()?;
            let clip = clip_map.get(&seg.source_id)?;
            let ictx = format::input(clip).ok()?;
            let bv_idx = ictx
                .streams()
                .best(ffmpeg_next::media::Type::Video)?
                .index();
            let bv = ictx
                .stream(bv_idx)
                .ok_or_else(|| FrameForgeError::Export("no video".into()))
                .ok()?;
            let extra = unsafe { parameters_extradata(bv.parameters().as_ptr()) }?;
            Some(extract_sps_pps_nals(&extra))
        })()
        .unwrap_or_default();

        let started = std::time::Instant::now();
        let mut captured_outcome: Option<SmartRenderOutcome> = None;
        let mut res = atomic_write_validated(&destination, |temp_path, fmt| {
            let o = smart_render_multiple_files(
                temp_path,
                plan,
                cancel,
                progress,
                fmt.or(output_format),
                &clip_map,
                &encoder_pref,
                &quality_preset,
                width,
                height,
                fps_num,
                fps_den,
                pix_fmt.as_deref(),
                audio_sample_rate,
                audio_channels,
                sync.as_ref(),
                self.force_reencode,
                self.allow_avc3,
                run_source_sps_pps.clone(),
            )?;
            captured_outcome = Some(o);
            Ok(())
        });
        // Fallback chain: if copy validation/mux fails, retry with full re-encode.
        if res.is_err() && !self.force_reencode {
            self.force_reencode = true;
            res = atomic_write_validated(&destination, |temp_path, fmt| {
                let o = smart_render_multiple_files(
                    temp_path,
                    plan,
                    cancel,
                    progress,
                    fmt.or(output_format),
                    &clip_map,
                    &encoder_pref,
                    &quality_preset,
                    width,
                    height,
                    fps_num,
                    fps_den,
                    pix_fmt.as_deref(),
                    audio_sample_rate,
                    audio_channels,
                    sync.as_ref(),
                    true,
                    self.allow_avc3,
                    run_source_sps_pps.clone(),
                )?;
                captured_outcome = Some(o);
                Ok(())
            });
        }
        if res.is_ok() && self.faststart {
            let fs_tmp = destination.with_extension("faststart.tmp.mp4");
            if apply_faststart(&destination, &fs_tmp).is_ok() {
                let _ = std::fs::rename(&fs_tmp, &destination);
            } else {
                let _ = std::fs::remove_file(&fs_tmp);
            }
        }
        if res.is_ok() {
            let duration_sec = frameforge_media_probe::probe(&destination)
                .ok()
                .and_then(|p| p.format.duration_sec)
                .unwrap_or(0.0);
            let elapsed_sec = started.elapsed().as_secs_f64().max(1e-6);
            let speed_x = if elapsed_sec > 0.0 {
                duration_sec / elapsed_sec
            } else {
                0.0
            };
            let enc = crate::last_encoder_report();
            let outcome = captured_outcome.clone();
            let fallback_reason = outcome
                .as_ref()
                .and_then(|o| o.fallback_reason.clone())
                .or_else(|| enc.as_ref().and_then(|e| e.fallback_reason.clone()));
            let encoder = enc
                .as_ref()
                .map(|e| e.encoder.clone())
                .unwrap_or_else(|| "unknown".into());
            let video_actually_copied = outcome
                .as_ref()
                .map(|o| o.video_copied)
                .unwrap_or(!self.force_reencode);
            let full_video_reencode = self.force_reencode
                || !video_actually_copied
                || fallback_reason
                    .as_deref()
                    .map(|r| r.contains("re-encode"))
                    .unwrap_or(false);
            let mode = if full_video_reencode {
                "re-encode".into()
            } else {
                "smart-copy".into()
            };
            let audio_path_report = outcome
                .as_ref()
                .map(|o| o.audio_path.clone())
                .unwrap_or_else(|| "re-encode".into());
            let container_warning = if mode == "smart-copy"
                && self
                    .destination
                    .to_string_lossy()
                    .to_lowercase()
                    .ends_with(".mp4")
            {
                Some("avc3 in-band parameter sets; verify playback in target players".into())
            } else {
                None
            };
            let bytes_in = std::fs::metadata(
                self.clips
                    .first()
                    .map(|c| c.path.clone())
                    .unwrap_or_default(),
            )
            .map(|m| m.len())
            .unwrap_or(0);
            // source size: sum clip paths? use first source; better: plan source. Use first clip size as proxy.
            let bytes_out = std::fs::metadata(&destination)
                .map(|m| m.len())
                .unwrap_or(0);
            let speed_mbps = if elapsed_sec > 0.0 {
                bytes_out as f64 / 1e6 / elapsed_sec
            } else {
                0.0
            };
            // same device check
            let src_dev = std::fs::metadata(
                self.clips
                    .first()
                    .map(|c| c.path.clone())
                    .unwrap_or_default(),
            )
            .map(|m| m.dev())
            .unwrap_or(0);
            let dst_dev = std::fs::metadata(destination.parent().unwrap_or(destination.as_path()))
                .map(|m| m.dev())
                .unwrap_or(0);
            let same_device = src_dev != 0 && src_dev == dst_dev;
            crate::set_last_ts_to_mp4_report(crate::TsToMp4Report {
                mode,
                encoder,
                video_path: if full_video_reencode {
                    "re-encode".into()
                } else {
                    "copy".into()
                },
                audio_path: audio_path_report,
                fallback_reason,
                container_warning,
                dropped_streams: 0,
                bytes_in,
                bytes_out,
                duration_sec,
                elapsed_sec,
                speed_mbps,
                speed_x,
                same_device,
                faststart: self.faststart,
                sample_entry: "avc1".into(),
            });
        }
        let _ = std::fs::write(
            self.destination.with_extension("export.log"),
            format!("result_ok={}\n", res.is_ok()),
        );
        res
    }
}

/// Resolve the intermediate render container and path.
///
/// Smart copy renders directly into the final container (MP4/MOV/MKV/TS)
/// without an intermediate MKV file and without spawning an external
/// ffmpeg CLI.  MP4/MOV tolerates the negative CTS offsets produced by
/// B-frame GOPs when we apply `avoid_negative_ts=make_zero` and a single
/// common timestamp shift at the head of each stream; no edit list is used
/// because edit lists are not uniformly supported across players and can
/// break seek/presentation timing.
fn resolve_render_container(
    output_path: &Path,
    is_mp4: bool,
    fmt: &str,
) -> (PathBuf, String, bool, bool) {
    if is_mp4 {
        // Write directly to the final MP4 path; no intermediate MKV, no
        // external ffmpeg remux.  render_is_mp4_container = true so the
        // codec_tag is set to AVC1/AVC3 (not 0) for MP4 compatibility.
        (output_path.to_path_buf(), "mp4".to_string(), true, true)
    } else {
        (
            output_path.to_path_buf(),
            fmt.to_string(),
            false,
            fmt == "mp4" || fmt == "mov",
        )
    }
}

/// Resolved encoder / stream parameters for one smart-render pass.
///
/// Computed once before opening the output muxer so the rest of
/// `smart_render_multiple_files` stays readable (the inline block was
/// ~200 lines).  `force_reencode` may flip to `true` when SPS/PPS
/// compatibility fails and `avc3` is not allowed.
struct SmartEncoderSetup {
    video_ist_index: usize,
    video_ist_tb: ffmpeg_next::Rational,
    encoder_params: VideoEncoderParams,
    active_spec: VideoEncoderSpec,
    force_reencode: bool,
    use_avc3: bool,
    inject_sps: bool,
    probe_encoder: encoder::Video,
}

/// Configuration for computing smart-render encoder parameters.
struct EncoderParamConfig<'a> {
    first_video: &'a ffmpeg_next::Stream<'a>,
    first_clip_path: &'a Path,
    encoder_pref: &'a str,
    quality_preset: &'a str,
    target_width: Option<u32>,
    target_height: Option<u32>,
    target_fps_num: Option<u32>,
    target_fps_den: Option<u32>,
    target_pix_fmt: Option<&'a str>,
    force_reencode: bool,
    is_mp4: bool,
    is_mkv: bool,
    is_ts: bool,
    allow_avc3: bool,
    render_is_mp4: bool,
    in_band_sps: bool,
    verify_sps: bool,
}

/// Compute all encoder / stream parameters needed to drive smart rendering.
fn compute_encoder_params(config: EncoderParamConfig<'_>) -> Result<SmartEncoderSetup> {
    let EncoderParamConfig {
        first_video,
        first_clip_path,
        encoder_pref,
        quality_preset,
        target_width,
        target_height,
        target_fps_num,
        target_fps_den,
        target_pix_fmt,
        mut force_reencode,
        is_mp4,
        is_mkv,
        is_ts,
        allow_avc3,
        render_is_mp4,
        in_band_sps,
        verify_sps,
    } = config;
    // Probe decoder for pixel format / geometry when the caller did not
    // provide explicit normalization targets.
    let probe_dec_ctx = codec::Context::from_parameters(first_video.parameters())
        .map_err(|e| FrameForgeError::Export(format!("decoder context failed: {e}")))?;
    let mut probe_dec = probe_dec_ctx
        .decoder()
        .video()
        .map_err(|e| FrameForgeError::Export(format!("decoder video failed: {e}")))?;
    probe_dec
        .set_parameters(first_video.parameters())
        .map_err(|e| {
            FrameForgeError::Export(format!("probe decoder set_parameters failed: {e}"))
        })?;
    let src_width = probe_dec.width();
    let src_height = probe_dec.height();
    let src_pix_fmt = probe_dec.format();

    let width = target_width.unwrap_or(src_width);
    let height = target_height.unwrap_or(src_height);
    let frame_rate = match (target_fps_num, target_fps_den) {
        (Some(num), Some(den)) => {
            ffmpeg_next::Rational(num.try_into().unwrap_or(0), den.try_into().unwrap_or(1))
        }
        _ => first_video.rate(),
    };
    let resolved_pix_fmt = target_pix_fmt
        .map(str::to_string)
        .unwrap_or_else(|| format!("{:?}", src_pix_fmt).to_lowercase());
    let sw_format = parse_pixel_format(&resolved_pix_fmt).unwrap_or(src_pix_fmt);

    let mut active_spec = resolve_video_encoder(encoder_pref)?;
    set_last_encoder_report(EncoderReport {
        requested: encoder_pref.to_string(),
        encoder: active_spec.name.clone(),
        hardware: active_spec.hardware,
        fallback_reason: active_spec.fallback_reason.clone(),
    });

    let (src_profile_id, src_level) = unsafe {
        let p = first_video.parameters().as_ptr();
        ((*p).profile, (*p).level)
    };
    let src_profile = profile_name(src_profile_id);
    let src_level = if src_level > 0 {
        Some(src_level as u32)
    } else {
        None
    };
    // Source parameter sets. Boundary GOPs are spliced into the same avc1
    // stream as copied packets under the source's avcC, so the boundary
    // encoder must replicate the source SPS/PPS in every slice-affecting
    // field; the probe verification below proves it before any packet is
    // written. These fields drive that replication.
    let src_sets = if force_reencode {
        None
    } else {
        unsafe { parameters_extradata(first_video.parameters().as_ptr()) }
            .and_then(|e| extract_parameter_sets(&e))
    };
    let source_extradata_ce = unsafe { parameters_extradata(first_video.parameters().as_ptr()) };
    let source_sps_pps_ce: Vec<Vec<u8>> = source_extradata_ce
        .as_deref()
        .map(extract_sps_pps_nals)
        .unwrap_or_default();
    let inject_sps_ce = !in_band_sps && !source_sps_pps_ce.is_empty();
    let src_pps_fields = match &src_sets {
        Some((sps, pps)) if sps.len() == 1 && pps.len() == 1 => parse_pps_fields(&pps[0]),
        _ => None,
    };
    let src_poc_type = match &src_sets {
        Some((sps, _)) if sps.len() == 1 => parse_sps_poc_type(&sps[0]),
        _ => None,
    };
    let src_bframes = if force_reencode {
        None
    } else {
        // libx264 derives SPS pic_order_cnt_type from the B-frame setting:
        // bframes=0 -> poc_type 2, bframes>0 -> poc_type 0. The previous
        // unconditional bframes=0 therefore produced poc_type=2 boundary
        // GOPs under a poc_type=0 source avcC: the decoder read every
        // following copied slice header with the wrong field widths
        // ("illegal reordering_of_pic_nums_idc", "reference overflow",
        // frozen picture). Match the source instead; poc_type 1 cannot be
        // replicated by libx264 and fails probe verification below.
        Some(if src_poc_type == Some(0) { 3 } else { 0 })
    };
    // Extract the source's GOP size (keyframe interval) for the encoder.
    let src_gop = if force_reencode {
        None
    } else {
        build_keyframe_index_cached(first_clip_path, None)
            .ok()
            .and_then(|ki| {
                if ki.entries.len() >= 2 {
                    let d0 = ki.entries[0].pts.to_seconds();
                    let d1 = ki.entries[1].pts.to_seconds();
                    let fps = first_video.rate();
                    let fps_f64 = if fps.denominator() > 0 {
                        fps.numerator() as f64 / fps.denominator() as f64
                    } else {
                        30.0
                    };
                    let gop = ((d1 - d0) * fps_f64).round() as u32;
                    if gop > 0 {
                        Some(gop)
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
    };
    let src_refs = {
        let extra = unsafe { parameters_extradata(first_video.parameters().as_ptr()) };
        extra
            .and_then(|e| extract_parameter_sets(&e))
            .and_then(|(_, pps)| pps.first().cloned())
            .and_then(|pps| parse_pps_refs(&pps))
            .unwrap_or(probe_dec.references())
    };
    let mut encoder_params = VideoEncoderParams {
        width,
        height,
        sw_format,
        frame_rate,
        time_base: first_video.time_base(),
        bframes: src_bframes,
        profile: src_profile.clone(),
        level: src_level,
        x264_params: if force_reencode {
            None
        } else {
            let (wp, wb, cabac) = {
                let extra = unsafe { parameters_extradata(first_video.parameters().as_ptr()) };
                match extra {
                    Some(e) => {
                        let sets = extract_parameter_sets(&e);
                        match sets {
                            Some((_sps, pps)) => {
                                if let Some(pps) = pps.first() {
                                    parse_weighted_pred(pps)
                                } else {
                                    (1, 0, true)
                                }
                            }
                            None => (1, 0, true),
                        }
                    }
                    None => (1, 0, true),
                }
            };
            let cabac_flag = if cabac { 1 } else { 0 };
            let mut params = format!(
                "weightp={}:weightb={}:cabac={}:open-gop=0:ref={}",
                wp, wb, cabac_flag, src_refs
            );
            // Replicate the source PPS fields below; each was verified
            // empirically against libx264's SPS/PPS writing:
            // - chroma_qp_index_offset: libx264 writes `-2 + value`.
            // - 8x8dct: mirrors the source PPS transform_8x8_mode_flag
            //   (falling back to the profile heuristic when unparseable).
            // - bframes: also expressed here so the x264-params string
            //   (applied last by the wrapper) agrees with the `bf` option.
            if let Some(f) = &src_pps_fields {
                params = format!(
                    "{}:chroma-qp-offset={}",
                    params,
                    f.chroma_qp_index_offset + 2
                );
            }
            let eight_by_eight = match src_pps_fields.as_ref().and_then(|f| f.transform_8x8_mode) {
                Some(v) => v,
                None => matches!(
                    src_profile.as_deref(),
                    Some("high") | Some("high10") | Some("high422") | Some("high444")
                ),
            };
            params = format!("{}:8x8dct={}", params, eight_by_eight as u8);
            if let Some(bf) = src_bframes {
                params = format!("{}:bframes={}", params, bf);
            }
            if is_ts || is_mkv {
                params = format!("{}:repeat-headers=1", params);
            }
            Some(params)
        },
        refs: Some(src_refs),
        gop_size: src_gop,
        // The probe encoder must carry extradata for the SPS/PPS
        // verification below; the per-part value is adjusted afterwards.
        global_header: is_mp4 || !force_reencode,
        // libx264 derives PPS pic_init_qp from CRF, so boundary CRF must
        // equal the source pic_init_qp or CABAC initializes with the wrong
        // QP under the source avcC and macroblocks decode as garbage.
        crf_override: if force_reencode {
            None
        } else {
            src_pps_fields.as_ref().map(|f| f.pic_init_qp as u32)
        },
    };

    // Probe encoder: its extradata must replicate the source SPS/PPS in
    // every slice-affecting field. Copied packets carry no in-band parameter
    // sets and the output has a single avc1 configuration record (the
    // source's), so boundary slices written against different SPS/PPS are
    // decoded with the wrong field widths, QP and reference counts — the
    // "frozen frame + decoder error flood" corruption. The previous check
    // compared only profile/level (+ PPS bytes) and otherwise fell back to
    // an `avc3` in-band switch that copied GOPs could never perform (no
    // in-band sets to switch back with, and the tag was lost through the
    // MKV intermediate). Verify the probe now, before any packet is
    // written, and only splice when replication is proven.
    let requested_spec = active_spec.clone();
    let (mut probe_encoder, _probe_hw, probe_spec) =
        open_encoder_with_fallback(&active_spec, &encoder_params, quality_preset, encoder_pref)?;
    active_spec = probe_spec;
    if !force_reencode && !in_band_sps && !inject_sps_ce && verify_sps {
        let enc_extra = unsafe { codec_extradata(probe_encoder.as_ptr()) };
        let verified = match (&src_sets, &enc_extra) {
            (Some(src), Some(enc)) => probe_sets_match(src, enc),
            _ => false,
        };
        if !verified {
            // Only a steerable software encoder can replicate source
            // SPS/PPS; hardware encoders ignore the matched parameters.
            // Retry the probe with software H.264 before giving up on
            // stream copy (boundary GOPs are short, so the cost is tiny
            // next to a full re-encode).
            let mut recovered = false;
            if requested_spec.hardware || requested_spec.name != "libx264" {
                if let Some(sw_codec) = software_h264() {
                    let sw_spec = VideoEncoderSpec {
                        codec: sw_codec,
                        name: sw_codec.name().to_string(),
                        hardware: false,
                        fallback_reason: Some(
                            "boundary GOPs must replicate source SPS/PPS; requested encoder cannot"
                                .into(),
                        ),
                    };
                    if let Ok((probe2, _hw2, spec2)) = open_encoder_with_fallback(
                        &sw_spec,
                        &encoder_params,
                        quality_preset,
                        encoder_pref,
                    ) {
                        let enc2 = unsafe { codec_extradata(probe2.as_ptr()) };
                        let ok = match (&src_sets, &enc2) {
                            (Some(src), Some(enc)) => probe_sets_match(src, enc),
                            _ => false,
                        };
                        if ok {
                            set_last_encoder_report(EncoderReport {
                                requested: encoder_pref.to_string(),
                                encoder: spec2.name.clone(),
                                hardware: false,
                                fallback_reason: spec2.fallback_reason.clone(),
                            });
                            probe_encoder = probe2;
                            active_spec = spec2;
                            recovered = true;
                        }
                    }
                }
            }
            if !recovered && !(allow_avc3 && (in_band_sps || inject_sps_ce)) {
                // Splicing unverified parameter sets silently corrupts the
                // file, so the only safe option left is one consistent
                // encode for the whole file. This is a last resort for
                // sources whose SPS/PPS libx264 cannot replicate (exotic
                // poc/scaling/slice-group syntax), never the primary path.
                eprintln!(
                    "smart render: boundary encoder cannot replicate source SPS/PPS; \
                     falling back to full re-encode for this file"
                );
                force_reencode = true;
                encoder_params.bframes = None;
                encoder_params.x264_params = None;
                encoder_params.gop_size = None;
                encoder_params.crf_override = None;
                encoder_params.global_header = true;
                let (probe2, _hw2, spec2) = open_encoder_with_fallback(
                    &requested_spec,
                    &encoder_params,
                    quality_preset,
                    encoder_pref,
                )?;
                probe_encoder = probe2;
                active_spec = spec2;
                set_last_encoder_report(EncoderReport {
                    requested: encoder_pref.to_string(),
                    encoder: active_spec.name.clone(),
                    hardware: active_spec.hardware,
                    fallback_reason: Some(
                        "source SPS/PPS cannot be replicated by boundary encoder; full re-encode"
                            .into(),
                    ),
                });
            }
        }
    }
    // avc3 (in-band parameter sets) lets each keyframe carry its own
    // SPS/PPS, so copied and re-encoded GOPs can have different parameter
    // sets without corrupting the single avc1 configuration record.
    // Only safe for MP4/MOV output with smart copy (force_reencode=false),
    // because full re-encode produces one consistent parameter set anyway.
    let use_avc3 = allow_avc3 && render_is_mp4 && !force_reencode;
    let use_avc3 = use_avc3 || (in_band_sps && allow_avc3 && render_is_mp4);
    let use_avc3 = use_avc3 || (inject_sps_ce && allow_avc3 && render_is_mp4);
    if in_band_sps && use_avc3 {
        encoder_params.global_header = false;
    } else {
        encoder_params.global_header = render_is_mp4;
    }

    Ok(SmartEncoderSetup {
        video_ist_index: first_video.index(),
        video_ist_tb: first_video.time_base(),
        encoder_params,
        active_spec,
        force_reencode,
        use_avc3,
        inject_sps: inject_sps_ce,
        probe_encoder,
    })
}

/// Result of opening an audio encoder for one input stream in smart rendering.
///
/// Contains the opened encoder, resampler/FIFO setup, and the output stream
/// index.  The caller is responsible for `octx.add_stream()` and stream
/// parameter setup, plus pushing the resulting `AudioTranscoder` into the
/// per-stream vector.
struct AudioEncoderSetupSmart {
    spec: Codec,
    sample_rate: u32,
    opened_encoder: encoder::Audio,
    resampler: Option<ffmpeg_next::software::resampling::Context>,
    frame_size: usize,
    fifo_format: ffmpeg_next::format::Sample,
    fifo_layout: ffmpeg_next::channel_layout::ChannelLayout,
    fifo: Option<AudioFifo>,
}

/// Open an audio encoder for one input stream in smart rendering, including
/// resampler and FIFO setup when the decoder output differs from the encoder
/// input.  Does not touch the output muxer — the caller is responsible for
/// `octx.add_stream()` and stream parameter setup.
fn open_audio_transcoder_smart(
    ist: &ffmpeg_next::Stream,
    dec_audio: codec::decoder::Audio,
    codec: Codec,
    audio_sample_rate: Option<u32>,
    audio_channels: Option<u32>,
    sync: Option<&SyncPlan>,
) -> Result<(AudioEncoderSetupSmart, codec::decoder::Audio)> {
    let src_rate = stream_param_sample_rate(ist);
    let src_channels = stream_param_channels(ist);
    let src_channel_layout = stream_param_channel_layout(ist);

    let rate = audio_sample_rate.unwrap_or_else(|| {
        if src_rate > 0 {
            src_rate as u32
        } else if dec_audio.rate() > 0 {
            dec_audio.rate()
        } else {
            44100
        }
    });
    let channels = audio_channels.unwrap_or_else(|| {
        if src_channels > 0 {
            src_channels as u32
        } else if dec_audio.channels() > 0 {
            dec_audio.channels() as u32
        } else {
            2
        }
    });

    let enc_ctx = codec::Context::new_with_codec(codec);
    let mut enc_audio = enc_ctx
        .encoder()
        .audio()
        .map_err(|e| FrameForgeError::Export(format!("audio encoder failed: {e}")))?;

    enc_audio.set_rate(rate as i32);
    enc_audio.set_channels(channels as i32);

    let layout = if src_channel_layout != 0 && src_channels > 0 && src_channels == channels as i32 {
        ffmpeg_next::channel_layout::ChannelLayout::from_bits_truncate(src_channel_layout)
    } else if channels == 1 {
        ffmpeg_next::channel_layout::ChannelLayout::MONO
    } else {
        ffmpeg_next::channel_layout::ChannelLayout::STEREO
    };

    enc_audio.set_channel_layout(layout);
    enc_audio.set_time_base(ffmpeg_next::Rational(1, rate as i32));
    enc_audio.set_format(pick_supported_sample_format(codec, dec_audio.format()));

    let opened_audio = enc_audio
        .open_with(Dictionary::new())
        .map_err(|e| FrameForgeError::Export(format!("audio encoder open failed: {e}")))?;

    let encoder_format = opened_audio.format();
    if encoder_format == ffmpeg_next::format::Sample::None {
        return Err(FrameForgeError::Export(
            "audio encoder reported an invalid sample format".into(),
        ));
    }
    let frame_size = opened_audio.frame_size() as usize;
    let fifo = if frame_size > 0 {
        Some(AudioFifo::new(
            encoder_format,
            opened_audio.channels() as i32,
        )?)
    } else {
        None
    };

    let src_rate_eff = if src_rate > 0 {
        src_rate as u32
    } else if dec_audio.rate() > 0 {
        dec_audio.rate()
    } else {
        rate
    };
    let src_channels_eff = if src_channels > 0 {
        src_channels as u32
    } else if dec_audio.channels() > 0 {
        dec_audio.channels() as u32
    } else {
        channels
    };
    let src_layout = if src_channel_layout != 0 {
        ffmpeg_next::channel_layout::ChannelLayout::from_bits_truncate(src_channel_layout)
    } else if src_channels_eff == 1 {
        ffmpeg_next::channel_layout::ChannelLayout::MONO
    } else {
        ffmpeg_next::channel_layout::ChannelLayout::STEREO
    };
    let needs_resample = src_rate_eff != rate
        || src_channels_eff != channels
        || dec_audio.format() != encoder_format;
    let resampler = if needs_resample {
        Some(
            ffmpeg_next::software::resampling::Context::get(
                dec_audio.format(),
                src_layout,
                src_rate_eff,
                encoder_format,
                layout,
                rate,
            )
            .map_err(|e| FrameForgeError::Export(format!("resampler init failed: {e}")))?,
        )
    } else {
        None
    };

    // Validate sync ranges: start < end, start >= 0, no overlaps.
    // Ranges live on the *source* timeline and are mapped onto the output
    // through the planned segments, so there is deliberately no check
    // against the output duration.
    if let Some(sync) = sync {
        if sync.is_active() {
            let mut sorted_ranges: Vec<(f64, f64, f64)> = sync
                .ranges
                .iter()
                .map(|r| (r.start, r.end, r.offset))
                .collect();
            sorted_ranges
                .sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            for (i, (start, end, _offset)) in sorted_ranges.iter().enumerate() {
                if start.is_nan() || end.is_nan() || !start.is_finite() || !end.is_finite() {
                    return Err(FrameForgeError::Export(format!(
                        "sync range #{}: start/end must be finite numbers",
                        i + 1
                    )));
                }
                if *start < 0.0 {
                    return Err(FrameForgeError::Export(format!(
                        "sync range #{}: start ({}) must be >= 0",
                        i + 1,
                        start
                    )));
                }
                if *end <= *start {
                    return Err(FrameForgeError::Export(format!(
                        "sync range #{}: end ({}) must be > start ({})",
                        i + 1,
                        end,
                        start
                    )));
                }
                if i > 0 {
                    let (prev_start, prev_end, _) = sorted_ranges[i - 1];
                    if *start < prev_end - 1e-6 {
                        return Err(FrameForgeError::Export(format!(
                            "sync range #{} [{:.3}, {:.3}] overlaps previous range [{:.3}, {:.3}]",
                            i + 1,
                            start,
                            end,
                            prev_start,
                            prev_end
                        )));
                    }
                }
            }
        }
    }

    Ok((
        AudioEncoderSetupSmart {
            spec: codec,
            sample_rate: rate,
            opened_encoder: opened_audio,
            resampler,
            frame_size,
            fifo_format: encoder_format,
            fifo_layout: layout,
            fifo,
        },
        dec_audio,
    ))
}

/// Detect whether the source video stream carries SPS in-band (Annex-B style)
/// in *multiple* packets. Requiring more than one occurrence avoids misclassifying
/// sources where SPS is sent only once (which would make avc3 copy produce
/// undecodable later GOPs).
fn source_has_inband_sps(ictx: &mut format::context::Input, video_ist_index: usize) -> bool {
    let mut checked = 0;
    let mut sps_count = 0;
    for (stream, pkt) in ictx.packets() {
        if stream.index() != video_ist_index {
            continue;
        }
        checked += 1;
        let data = pkt.data().unwrap_or(&[]);
        let mut found = false;
        // Annex B
        {
            let mut i = 0;
            while i < data.len() {
                let sc_len = if i + 4 <= data.len() && data[i..].starts_with(&[0, 0, 0, 1]) {
                    4
                } else if i + 3 <= data.len() && data[i..].starts_with(&[0, 0, 1]) {
                    3
                } else {
                    i += 1;
                    continue;
                };
                let nal_start = i + sc_len;
                if nal_start < data.len() && (data[nal_start] & 0x1f) == 7 {
                    found = true;
                    break;
                }
                let mut j = nal_start;
                while j + 3 <= data.len() {
                    if data[j..].starts_with(&[0, 0, 0, 1]) || data[j..].starts_with(&[0, 0, 1]) {
                        break;
                    }
                    j += 1;
                }
                if j == nal_start {
                    break;
                }
                i = j;
            }
        }
        if !found {
            // AVCC
            let mut i = 0;
            while i + 4 <= data.len() {
                let len =
                    u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
                if len == 0 || i + 4 + len > data.len() {
                    break;
                }
                if (data[i + 4] & 0x1f) == 7 {
                    found = true;
                    break;
                }
                i += 4 + len;
            }
        }
        if found {
            sps_count += 1;
            if sps_count >= 2 {
                return true;
            }
        }
        if checked >= 1000 {
            return false;
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
/// Return the stream indices belonging to the first program that contains a
/// video stream, when the container declares programs (MPEG-TS). `None` when
/// there are no programs, in which case all streams are used.
fn selected_program_stream_indices(
    ictx: &ffmpeg_next::format::context::Input,
) -> Option<Vec<usize>> {
    unsafe {
        let ptr = ictx.as_ptr();
        if ptr.is_null() || (*ptr).nb_programs == 0 {
            return None;
        }
        // Find first program with a video stream.
        for pi in 0..(*ptr).nb_programs as usize {
            let prog = *(*ptr).programs.add(pi);
            if prog.is_null() {
                continue;
            }
            let mut has_video = false;
            for si in 0..(*prog).nb_stream_indexes as usize {
                let idx = *(*prog).stream_index.add(si) as usize;
                if let Some(st) = ictx.stream(idx) {
                    if st.parameters().medium() == ffmpeg_next::media::Type::Video {
                        has_video = true;
                        break;
                    }
                }
            }
            if has_video {
                let mut out = Vec::new();
                for si in 0..(*prog).nb_stream_indexes as usize {
                    out.push(*(*prog).stream_index.add(si) as usize);
                }
                return Some(out);
            }
        }
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn smart_render_multiple_files(
    output_path: &Path,
    plan: &ExportPlan,
    cancel: &CancelToken,
    progress: &ProgressCallback,
    output_format: Option<&str>,
    clip_map: &HashMap<SourceId, PathBuf>,
    encoder_pref: &str,
    quality_preset: &str,
    target_width: Option<u32>,
    target_height: Option<u32>,
    target_fps_num: Option<u32>,
    target_fps_den: Option<u32>,
    target_pix_fmt: Option<&str>,
    audio_sample_rate: Option<u32>,
    audio_channels: Option<u32>,
    sync: Option<&SyncPlan>,
    force_reencode: bool,
    allow_avc3: bool,
    source_sps_pps: Vec<Vec<u8>>,
) -> Result<SmartRenderOutcome> {
    let fmt = output_format.unwrap_or("mp4");
    let is_mp4 = fmt == "mp4" || fmt == "mov";
    let is_mkv = fmt == "matroska";
    let is_ts = fmt == "mpegts";
    if !force_reencode && !is_mp4 && !is_mkv && !is_ts {
        return Err(FrameForgeError::SmartRenderUnsupported(format!(
            "smart copy requires MP4/MOV/MKV/TS (got '{fmt}')"
        )));
    }
    // Smart copy is rendered into Matroska and then remuxed (stream copy) into
    // MP4.  The intermediate forces every demuxer packet into a refcounted
    // buffer; the final remux is a pure stream copy, so no video is re-encoded.
    // Render smart copy into Matroska first when the final container is
    // MP4/MOV.  Matroska tolerates the negative CTS offsets produced by
    // B-frame GOPs; the final remux (stream copy) applies the MP4-specific
    // movflags.  Writing B-frame packets straight to the MP4 muxer fails
    // with EINVAL.
    let (render_path, render_fmt, render_is_mp4, render_is_mp4_container) =
        resolve_render_container(output_path, is_mp4, fmt);

    let first_source = plan
        .segments
        .first()
        .map(|s| s.source_id)
        .ok_or_else(|| FrameForgeError::Export("no segments in plan".into()))?;
    let first_clip_path = clip_map
        .get(&first_source)
        .ok_or_else(|| FrameForgeError::Export("no clips in map".into()))?;

    let first_ictx = format::input(first_clip_path)
        .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;
    let selected_program_streams = selected_program_stream_indices(&first_ictx);
    let input_streams: Vec<ffmpeg_next::Stream> = first_ictx
        .streams()
        .filter(|st| {
            selected_program_streams
                .as_ref()
                .map(|ids| ids.contains(&st.index()))
                .unwrap_or(true)
        })
        .collect();

    let video_streams: Vec<&ffmpeg_next::Stream> = input_streams
        .iter()
        .filter(|s| s.parameters().medium() == media::Type::Video)
        .collect();
    if video_streams.is_empty() {
        return Err(FrameForgeError::SmartRenderUnsupported(
            "no video stream found".into(),
        ));
    }
    let real_video_streams: Vec<&ffmpeg_next::Stream> = video_streams
        .iter()
        .copied()
        .filter(|s| {
            !s.disposition()
                .contains(ffmpeg_next::format::stream::Disposition::ATTACHED_PIC)
        })
        .collect();
    let candidate_pool: &Vec<&ffmpeg_next::Stream> = if real_video_streams.is_empty() {
        &video_streams
    } else {
        &real_video_streams
    };
    let best_video = first_ictx.streams().best(media::Type::Video);
    let first_video = if let Some(bv) = best_video {
        candidate_pool
            .iter()
            .copied()
            .find(|s| s.index() == bv.index())
            .unwrap_or(candidate_pool[0])
    } else {
        candidate_pool
            .iter()
            .copied()
            .find(|s| {
                s.disposition()
                    .contains(ffmpeg_next::format::stream::Disposition::DEFAULT)
            })
            .unwrap_or(candidate_pool[0])
    };
    let in_band_sps = format::input(first_clip_path)
        .map(|mut c| source_has_inband_sps(&mut c, first_video.index()))
        .unwrap_or(false);
    if in_band_sps {
        eprintln!("smart render: source has in-band SPS; avc3 path available");
    }
    // source_sps_pps / inject_sps are supplied by the caller (params).
    let source_codec = first_video.parameters().id();

    // Smart copy (stream copy of GOPs) only works for H.264.  Other codecs
    // (HEVC, AV1, VP9, MPEG-2, ...) fall back to full re-encode through the
    // same in-process encoder path — no external ffmpeg CLI is needed.
    let mut force_reencode = force_reencode;
    let mut codec_fallback = false;
    if source_codec != codec::Id::H264 {
        force_reencode = true;
        codec_fallback = true;
        eprintln!(
            "smart render: source codec {:?} is not H.264; falling back to full re-encode",
            source_codec
        );
    }

    // Compute the genuine inter-stream start offset: audio start minus
    // video start.  For MPEG-TS captures, audio may start tens of ms after
    // video; this offset must be inserted as silence at the head of the
    // output so A/V stay in sync.
    let video_start_seconds = start_offset(first_clip_path, first_video.index());
    let audio_start_seconds = input_streams
        .iter()
        .find(|s| s.parameters().medium() == media::Type::Audio)
        .map(|s| {
            let st = s.start_time();
            if st == i64::MIN {
                video_start_seconds
            } else {
                st as f64 * (s.time_base().0 as f64 / s.time_base().1 as f64)
            }
        })
        .unwrap_or(video_start_seconds);
    let audio_start_offset_seconds = audio_start_seconds - video_start_seconds;

    if input_streams
        .iter()
        .any(|s| s.parameters().medium() == media::Type::Subtitle)
    {
        eprintln!("smart render: subtitle streams present; they will be dropped from the output");
    }

    // Pure whole-file conversion (no cuts, single segment covering the whole
    // source): no boundary GOPs are spliced, so the SPS/PPS compatibility
    // gate, the keyframe index, the ratio rule and smart split must not run.
    // Detecting it here lets compute_encoder_params skip the SPS/PPS probe
    // verification that only matters for cut boundaries.
    let pure_conversion = plan.segments.len() == 1 && {
        let seg = &plan.segments[0];
        let ss = seg.range.start.to_seconds();
        let se = seg.range.end.to_seconds();
        if ss > 1e-6 {
            false
        } else {
            let dur = format::input(first_clip_path)
                .map(|c| {
                    if c.duration() > 0 {
                        c.duration() as f64 / 1_000_000.0
                    } else {
                        0.0
                    }
                })
                .unwrap_or(0.0);
            dur <= 0.0 || se >= dur - (dur * WHOLE_FILE_TOL_FACTOR).max(WHOLE_FILE_TOL_MIN)
        }
    };

    let SmartEncoderSetup {
        video_ist_index,
        video_ist_tb,
        encoder_params,
        mut active_spec,
        force_reencode,
        mut use_avc3,
        inject_sps,
        probe_encoder,
    } = compute_encoder_params(EncoderParamConfig {
        first_video,
        first_clip_path,
        encoder_pref,
        quality_preset,
        target_width,
        target_height,
        target_fps_num,
        target_fps_den,
        target_pix_fmt,
        force_reencode,
        is_mp4,
        is_mkv,
        is_ts,
        allow_avc3,
        render_is_mp4,
        in_band_sps,
        verify_sps: !pure_conversion,
    })?;

    if codec_fallback {
        active_spec.fallback_reason = Some("source codec is not H.264; full re-encode".into());
        set_last_encoder_report(EncoderReport {
            requested: encoder_pref.to_string(),
            encoder: active_spec.name.clone(),
            hardware: active_spec.hardware,
            fallback_reason: active_spec.fallback_reason.clone(),
        });
    }

    if inject_sps && allow_avc3 && render_is_mp4 && !pure_conversion {
        use_avc3 = true;
    }
    let mut octx = format::output_as(&render_path, render_fmt.as_str())
        .map_err(|e| FrameForgeError::Export(format!("format::output_as failed: {e}")))?;

    // Video output stream: keep the source codec parameters (so `avc1`/`avc3`
    // has a valid configuration record) and choose the sample entry.
    let mut video_ost = octx
        .add_stream(ffmpeg_next::encoder::find(ffmpeg_next::codec::Id::None))
        .map_err(|e| FrameForgeError::Export(format!("add_stream failed: {e}")))?;
    // The container's `avcC` must describe the COPIED packets (source's
    // SPS/PPS), because the copied GOPs are written as-is.  The re-encoded
    // boundary GOPs must produce compatible SPS/PPS (enforced by the
    // compatibility check above) so they decode with the same avcC.
    if force_reencode {
        video_ost.set_parameters(&probe_encoder);
    } else {
        video_ost.set_parameters(first_video.parameters());
    }
    video_ost.set_time_base(video_ist_tb);
    let video_ost_index = video_ost.index();
    // Use avc3 (in-band parameter sets) for smart copy so that each
    // keyframe carries its own SPS/PPS.  This handles the case where the
    // copied and re-encoded packets have different SPS/PPS.
    unsafe {
        (*video_ost.parameters().as_mut_ptr()).codec_tag = if !render_is_mp4_container {
            0
        } else if force_reencode {
            AVC1_TAG
        } else if use_avc3 {
            AVC3_TAG
        } else {
            AVC1_TAG
        };
    }

    // Audio output streams: always re-encoded with one continuous sample
    // counter.  This is cheap next to video and avoids AAC priming gaps.
    let max_ist_index = input_streams.iter().map(|s| s.index()).max().unwrap_or(0);
    let mut audio_transcoders: Vec<Option<AudioTranscoder>> =
        (0..=max_ist_index).map(|_| None).collect();
    // Planned segments as (source_start, source_end) seconds, in output
    // order. Sync ranges are authored on the source timeline and must be
    // mapped through these segments onto the output timeline.
    let segment_ranges: Vec<(f64, f64)> = plan
        .segments
        .iter()
        .map(|s| (s.range.start.to_seconds(), s.range.end.to_seconds()))
        .collect();
    let sync_active = sync.is_some_and(|s| s.is_active());
    let source_is_ts = first_clip_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            e.eq_ignore_ascii_case("ts")
                || e.eq_ignore_ascii_case("mts")
                || e.eq_ignore_ascii_case("m2ts")
        })
        .unwrap_or(false);
    // MP2 audio in .ts is stream-copied instead of re-encoded — unless a
    // sync plan is active, which a packet copy cannot apply.
    let mut audio_copy_streams: Vec<(usize, usize)> = Vec::new();
    let mut audio_copy_base_pts: Vec<i64> = Vec::new();
    let mut audio_copy_base_dts: Vec<i64> = Vec::new();
    let mut audio_copy_last_pts: Vec<i64> = Vec::new();
    let mut audio_copy_last_dts: Vec<i64> = Vec::new();

    for ist in input_streams.iter() {
        if ist.parameters().medium() != media::Type::Audio {
            continue;
        }

        // Stream-copy audio when it is cheap and safe: MP2 in .ts, or AAC
        // in MP4/MOV when no sync plan is active, no re-encode is forced and
        // no audio normalization was requested. Otherwise transcode.
        let ist_sr = stream_param_sample_rate(ist);
        let ist_ch = stream_param_channels(ist);
        let audio_copy = audio_stream_copied(
            is_ts,
            ist.parameters().id() == codec::Id::MP2,
            ist.parameters().id() == codec::Id::AAC,
            is_mp4 || is_mkv,
            source_is_ts,
            sync_active,
            audio_sample_rate,
            audio_channels,
            if ist_sr > 0 {
                Some(ist_sr as u32)
            } else {
                None
            },
            if ist_ch > 0 {
                Some(ist_ch as u32)
            } else {
                None
            },
        );
        if audio_copy {
            let mut ost = octx
                .add_stream(ffmpeg_next::encoder::find(ffmpeg_next::codec::Id::None))
                .map_err(|e| FrameForgeError::Export(format!("add_stream failed: {e}")))?;
            ost.set_parameters(ist.parameters());
            ost.set_time_base(ist.time_base());
            // Matroska does not use MP4-style codec tags (e.g. "mp4a");
            // leaving them set makes write_header reject the stream.
            if is_mkv {
                unsafe {
                    (*ost.parameters().as_mut_ptr()).codec_tag = 0;
                }
            }
            let ost_index = ost.index();
            audio_copy_streams.push((ist.index(), ost_index));
            audio_copy_base_pts.push(0);
            audio_copy_base_dts.push(0);
            audio_copy_last_pts.push(0);
            audio_copy_last_dts.push(0);
            continue;
        }

        let dec_ctx = codec::Context::from_parameters(ist.parameters())
            .map_err(|e| FrameForgeError::Export(format!("audio decoder context failed: {e}")))?;
        let dec_audio = dec_ctx
            .decoder()
            .audio()
            .map_err(|e| FrameForgeError::Export(format!("audio decoder failed: {e}")))?;
        // NOTE: do not call set_parameters() on the opened decoder with the
        // container parameters. For MP2 in TS the container sample format
        // (FLTP) differs from the selected decoder's output format
        // (S16P for mp2fixed); overwriting a live codec context corrupts
        // that negotiation — frames come out labelled FLTP but containing
        // s16 data, which then poisons the FIFO/encoder. The context was
        // already built from these parameters by from_parameters above.

        let audio_codec = select_audio_encoder(encoder_pref)?;
        let (setup, dec_audio) = open_audio_transcoder_smart(
            ist,
            dec_audio,
            audio_codec,
            audio_sample_rate,
            audio_channels,
            sync,
        )?;
        let mut ost = octx
            .add_stream(setup.spec)
            .map_err(|e| FrameForgeError::Export(format!("add_stream failed: {e}")))?;
        ost.set_parameters(&setup.opened_encoder);
        ost.set_time_base(ffmpeg_next::Rational(1, setup.sample_rate as i32));
        let ost_index = ost.index();

        // The transcoder must exist with or without a sync plan: it is the
        // only path that writes this stream's packets. Without a plan the
        // event list is simply empty.
        audio_transcoders[ist.index()] = Some(AudioTranscoder {
            decoder: dec_audio,
            encoder: setup.opened_encoder,
            ost_index,
            time_base: ffmpeg_next::Rational(1, setup.sample_rate as i32),
            next_pts: 0,
            source_pts: 0,
            audio_start_offset_seconds,
            resampler: setup.resampler,
            frame_size: setup.frame_size,
            fifo_format: setup.fifo_format,
            fifo_layout: setup.fifo_layout,
            fifo: setup.fifo,
            sync: SyncState::new(build_sync_events(sync, setup.sample_rate, &segment_ranges)),
        });
    }

    octx.set_metadata(first_ictx.metadata().to_owned());
    if render_fmt == "matroska" {
        let mut opts = Dictionary::new();
        opts.set("cluster_time_limit", "1");
        opts.set("cluster_size_limit", "1000000");
        let remaining = octx
            .write_header_with(opts)
            .map_err(|e| FrameForgeError::Export(format!("write_header failed: {e}")))?;
        // Report any unconsumed options so we know if ffmpeg-next ignored
        // something we asked for (e.g. an unknown movflag).
        let unconsumed: Vec<_> = remaining.iter().collect();
        if !unconsumed.is_empty() {
            eprintln!(
                "smart render: unconsumed muxer options for matroska: {:?}",
                unconsumed
            );
        }
    } else if render_is_mp4 {
        // Apply MP4-specific muxer options in-process via libav (no external
        // ffmpeg CLI).  avoid_negative_ts=make_zero clamps negative DTS to 0
        // so B-frame reorder offsets don't produce negative timestamps that
        // the MP4 muxer rejects.  use_editlist=0 because edit lists are not
        // uniformly supported and can break seek/presentation timing.
        let mut opts = Dictionary::new();
        opts.set("avoid_negative_ts", "make_zero");
        opts.set("use_editlist", "0");
        let remaining = octx
            .write_header_with(opts)
            .map_err(|e| FrameForgeError::Export(format!("write_header failed: {e}")))?;
        let unconsumed: Vec<_> = remaining.iter().collect();
        if !unconsumed.is_empty() {
            eprintln!(
                "smart render: unconsumed muxer options for mp4: {:?}",
                unconsumed
            );
        }
    } else {
        octx.write_header()
            .map_err(|e| FrameForgeError::Export(format!("write_header failed: {e}")))?;
    }

    progress(0.02);
    let total_segments = plan.segments.len() as f32;
    let mut any_reencode = false;
    let mut base_pts: i64 = 0;
    let mut base_dts: i64 = 0;
    let mut last_pts: i64 = i64::MIN;
    let mut last_dts: i64 = i64::MIN;

    let mut audio_cumulative_seconds: f64 = 0.0;
    for (seg_idx, segment) in plan.segments.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(FrameForgeError::Export("export cancelled".into()));
        }

        let clip_path = clip_map.get(&segment.source_id).ok_or_else(|| {
            FrameForgeError::Export(format!(
                "clip not found for source_id: {}",
                segment.source_id.0
            ))
        })?;
        // Hint the kernel that the source will be read sequentially (read-ahead).
        {
            use std::os::unix::io::AsRawFd;
            if let Ok(f) = std::fs::File::open(clip_path) {
                let _ = unsafe {
                    libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL)
                };
            }
        }

        // Per-segment sync hygiene: a negative drop whose range already ended
        // before this segment must never remove audio from the new segment.
        // Sync events themselves stay monotonic across segments (each applied
        // exactly once), so nothing is re-applied here — only stale drops are
        // expired.
        for t in audio_transcoders.iter_mut().flatten() {
            t.sync.begin_segment(t.source_pts);
        }

        let seg_start = segment.range.start.to_seconds();
        let seg_end = segment.range.end.to_seconds();
        let start_offset_seconds = start_offset(clip_path, video_ist_index);
        let source_duration = format::input(clip_path)
            .map(|c| {
                if c.duration() > 0 {
                    c.duration() as f64 / 1_000_000.0
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        // Only treat a segment that starts at the file head as a "whole-file"
        // export when its end is actually close to the source duration.  The
        // previous 5 s tolerance wrongly promoted short leading segments
        // (e.g. 0..1 s of a 4 s clip) to full-file exports and inflated the
        // output duration.  Tolerance scales with duration but never below 1 s.
        let whole_file_tol = (source_duration * WHOLE_FILE_TOL_FACTOR).max(WHOLE_FILE_TOL_MIN);
        let is_full_file = seg_start <= 1e-6
            && (source_duration <= 0.0 || seg_end >= source_duration - whole_file_tol);
        let effective_seg_end = if is_full_file && source_duration - seg_end > WHOLE_FILE_END_TOL {
            source_duration
        } else {
            seg_end
        };
        let parts = if force_reencode {
            vec![Part {
                kind: PartKind::Reencode,
                start: seg_start,
                end: effective_seg_end,
            }]
        } else if seg_start <= 1e-6
            && (source_duration <= 0.0 || seg_end >= source_duration - whole_file_tol)
        {
            let mut ictx = format::input(clip_path)
                .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;
            if first_packet_is_idr(&mut ictx, video_ist_index, start_offset_seconds, seg_start) {
                vec![Part {
                    kind: PartKind::Copy,
                    start: seg_start,
                    end: effective_seg_end,
                }]
            } else {
                progress(0.01);
                let kf_idx = build_keyframe_index_cached(clip_path, Some(seg_start + 10.0))?;
                let first_kf = kf_idx
                    .entries
                    .iter()
                    .map(|e| e.pts.to_seconds())
                    .find(|t| *t > seg_start + 1e-6)
                    .unwrap_or(seg_start + 1.0)
                    .min(effective_seg_end);
                if first_kf > seg_start + 1e-9 {
                    vec![
                        Part {
                            kind: PartKind::Reencode,
                            start: seg_start,
                            end: first_kf,
                        },
                        Part {
                            kind: PartKind::Copy,
                            start: first_kf,
                            end: effective_seg_end,
                        },
                    ]
                } else {
                    vec![Part {
                        kind: PartKind::Copy,
                        start: seg_start,
                        end: effective_seg_end,
                    }]
                }
            }
        } else {
            progress(0.01);
            let keyframe_index = build_keyframe_index_cached(clip_path, Some(seg_end))?;
            let mut parts = split_segment(&keyframe_index, seg_start, seg_end);
            // Open GOP safety: if a Copy part's first packet is not a real IDR,
            // re-encode that part instead.
            let mut ictx = format::input(clip_path)
                .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;
            for part in parts.iter_mut() {
                if part.kind == PartKind::Copy {
                    let idr = first_packet_is_idr(
                        &mut ictx,
                        video_ist_index,
                        start_offset_seconds,
                        part.start,
                    );
                    if !idr {
                        part.kind = PartKind::Reencode;
                    }
                }
            }
            // Ratio rule: smart cut only when re-encoded duration < 25% of segment.
            let seg_duration = (seg_end - seg_start).max(0.0);
            let reenc_duration: f64 = parts
                .iter()
                .filter(|p| p.kind == PartKind::Reencode)
                .map(|p| p.duration())
                .sum();
            if seg_duration > 0.0 && reenc_duration / seg_duration >= REENCODE_RATIO_LIMIT {
                vec![Part {
                    kind: PartKind::Reencode,
                    start: seg_start,
                    end: effective_seg_end,
                }]
            } else {
                parts
            }
        };

        let mut ictx = format::input(clip_path)
            .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;

        let seek_target_seconds = start_offset_seconds + seg_start;
        let seek_pts = (seek_target_seconds * 1_000_000.0) as i64;
        ictx.seek(seek_pts, i64::MIN..seek_pts)
            .map_err(|e| FrameForgeError::Export(format!("seek failed: {e}")))?;

        for (part_idx, part) in parts.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(FrameForgeError::Export("export cancelled".into()));
            }

            match part.kind {
                PartKind::Copy => {
                    // C2: a partial copy writes packets into `octx` via
                    // `write_interleaved` before it can fail. Restoring only
                    // the scalar timestamps and re-encoding into the same
                    // muxer appends the re-encoded GOP on top of the already
                    // written packets — a duplicated/corrupt timeline that the
                    // saved scalars cannot unwind. The only atomic option is
                    // to fail the whole export; `atomic_write` (TempGuard)
                    // deletes the temp file on any error, so no corrupt
                    // output is ever produced. A full re-encode fallback is
                    // available at the CLI level (smart → reencode).
                    if let Err(e) = copy_part(
                        &mut ictx,
                        &mut octx,
                        video_ist_index,
                        video_ost_index,
                        start_offset_seconds,
                        *part,
                        &mut base_pts,
                        &mut base_dts,
                        &mut last_pts,
                        &mut last_dts,
                        use_avc3,
                        &source_sps_pps,
                        inject_sps,
                        cancel,
                        progress,
                        seg_idx,
                        total_segments as usize,
                        seg_start,
                        effective_seg_end,
                    ) {
                        return Err(FrameForgeError::Export(format!(
                            "copy_part failed for part [{:.3},{:.3}]: {e} (atomic write aborted; no partial output)",
                            part.start, part.end
                        )));
                    }
                }
                PartKind::Reencode => {
                    any_reencode = true;
                    let rr = reencode_part(
                        &mut ictx,
                        &mut octx,
                        video_ist_index,
                        video_ost_index,
                        start_offset_seconds,
                        *part,
                        &mut active_spec,
                        &encoder_params,
                        quality_preset,
                        &mut base_pts,
                        &mut base_dts,
                        &mut last_pts,
                        &mut last_dts,
                        cancel,
                        progress,
                        seg_idx,
                        total_segments as usize,
                        seg_start,
                        effective_seg_end,
                    );
                    if let Err(e) = rr {
                        if matches!(e, FrameForgeError::SmartRenderUnsupported(_)) {
                            eprintln!(
                                "reencode_part unsupported ({}); falling back to stream copy for part [{:.3},{:.3}]",
                                e, part.start, part.end
                            );
                            copy_part(
                                &mut ictx,
                                &mut octx,
                                video_ist_index,
                                video_ost_index,
                                start_offset_seconds,
                                *part,
                                &mut base_pts,
                                &mut base_dts,
                                &mut last_pts,
                                &mut last_dts,
                                use_avc3,
                                &source_sps_pps,
                                inject_sps,
                                cancel,
                                progress,
                                seg_idx,
                                total_segments as usize,
                                seg_start,
                                effective_seg_end,
                            )
                            .map_err(|e2| {
                                FrameForgeError::Export(format!(
                                    "copy_part fallback failed for part [{:.3},{:.3}]: {e2}",
                                    part.start, part.end
                                ))
                            })?;
                        } else {
                            return Err(e);
                        }
                    }
                }
            }

            let part_fraction = (part_idx + 1) as f32 / parts.len().max(1) as f32;
            progress((seg_idx as f32 + part_fraction) / total_segments);
        }

        // Copy MP2 audio streams (when targeting .ts).
        for k in 0..audio_copy_streams.len() {
            let (ist_idx, ost_idx) = audio_copy_streams[k];
            copy_audio_stream(
                &mut ictx,
                &mut octx,
                ist_idx,
                ost_idx,
                start_offset_seconds,
                seg_start,
                effective_seg_end,
                &mut audio_copy_base_pts[k],
                &mut audio_copy_base_dts[k],
                &mut audio_copy_last_pts[k],
                &mut audio_copy_last_dts[k],
                cancel,
            )
            .map_err(|e| {
                FrameForgeError::Export(format!(
                    "audio stream copy failed; aborting export instead of \
                     silently dropping the audio track: {e}"
                ))
            })?;
        }

        // Audio for the whole kept range of this segment.
        process_audio(
            &mut ictx,
            &mut octx,
            start_offset_seconds,
            seg_start,
            effective_seg_end,
            &mut audio_transcoders,
            cancel,
        )?;

        audio_cumulative_seconds += (effective_seg_end - seg_start).max(0.0);
        for t in audio_transcoders.iter_mut().flatten() {
            let rate = t.time_base.1 as f64;
            if rate > 0.0 {
                // Align the segment-boundary presentation position with
                // the nominal cumulative timeline plus the net sync shift.
                // Samples still queued in the FIFO have not been assigned
                // PTS yet, so the next drained frame must start at
                // (presented end - queued samples); jumping straight to
                // the cumulative position (the old behaviour) shifted
                // every following segment's audio later by the queued
                // remainder — up to a frame per join — and undid
                // still-active sync shifts at boundaries.
                let queued = t.fifo.as_ref().map(AudioFifo::size).unwrap_or(0) as i64;
                let target =
                    (audio_cumulative_seconds * rate).round() as i64 + t.sync.shift() - queued;
                if target > t.next_pts {
                    t.next_pts = target;
                }
            }
        }

        progress((seg_idx + 1) as f32 / total_segments);
    }

    if !force_reencode {
        let label = if any_reencode {
            format!("smart copy ({} boundary GOPs)", active_spec.name)
        } else {
            "smart copy (all GOPs copied)".to_string()
        };
        set_last_encoder_report(EncoderReport {
            requested: encoder_pref.to_string(),
            encoder: label,
            hardware: active_spec.hardware,
            fallback_reason: active_spec.fallback_reason.clone(),
        });
    }

    // Flush audio encoders.  Flush packets continue after the last sample
    // counter; the encoder's own PTS may be in a different timebase and must
    // be rebased, otherwise the container duration explodes.
    for t in audio_transcoders.iter_mut().flatten() {
        if cancel.is_cancelled() {
            return Err(FrameForgeError::Export("export cancelled".into()));
        }
        // Send any samples left in the FIFO (padded to the encoder's frame
        // size) before signaling EOF, otherwise the tail is silently lost.
        flush_audio_fifo(t, &mut octx)?;
        t.encoder
            .send_eof()
            .map_err(|e| FrameForgeError::Export(format!("audio send_eof failed: {e}")))?;
        let out_tb = octx.stream(t.ost_index).unwrap().time_base();
        let mut out_pkt = packet::Packet::empty();
        while match t.encoder.receive_packet(&mut out_pkt) {
            Ok(()) => true,
            Err(e) if is_drain_end(&e) => false,
            Err(e) => {
                return Err(FrameForgeError::Export(format!(
                    "audio encoder receive failed: {e}"
                )))
            }
        } {
            out_pkt.rescale_ts(t.time_base, out_tb);
            if out_pkt.pts().is_none() {
                out_pkt.set_pts(Some(t.next_pts));
            }
            if out_pkt.dts().is_none() {
                out_pkt.set_dts(out_pkt.pts());
            }
            out_pkt.set_stream(t.ost_index);
            out_pkt.set_position(-1);
            out_pkt
                .write_interleaved(&mut octx)
                .map_err(|e| FrameForgeError::Export(format!("audio flush write failed: {e}")))?;
        }
    }

    progress(0.99);
    octx.write_trailer()
        .map_err(|e| FrameForgeError::Export(format!("write_trailer failed: {e}")))?;
    drop(octx);

    // No intermediate MKV and no external ffmpeg remux: the output was
    // written directly to `output_path` (== render_path).  If the direct
    // write succeeded, the file is complete and atomic (temp + rename
    // handled by the caller via atomic_write).
    // Determine the actual audio path taken.
    let transcoded_count = audio_transcoders.iter().filter(|t| t.is_some()).count();
    let audio_path = if audio_copy_streams.is_empty() && transcoded_count == 0 {
        "none".to_string()
    } else if audio_copy_streams.is_empty() {
        "re-encode".to_string()
    } else if transcoded_count == 0 {
        "copy".to_string()
    } else {
        "mixed".to_string()
    };

    let outcome = SmartRenderOutcome {
        video_copied: !force_reencode,
        audio_path,
        fallback_reason: active_spec.fallback_reason.clone(),
    };

    progress(1.0);
    Ok(outcome)
}

/// Stream-copy the Matroska intermediate into the final MP4/MOV.
///
/// Kept as a safe in-process fallback: if the direct MP4 write above fails
/// (e.g. the libav MP4 muxer cannot handle a particular source's B-frame
/// In-process stream-copy remux from any container to MP4/MOV using libav
/// (ffmpeg-next), without spawning an external ffmpeg CLI.
///
/// Used only as a safety net if the direct MP4 write in
/// `smart_render_multiple_files` cannot handle a particular source.
/// Copies packets bit-identically; applies `avoid_negative_ts=make_zero`,
/// and `use_editlist=0` via the muxer options dictionary.
#[allow(dead_code)]
fn remux_copy(input: &Path, output: &Path, fmt: &str, timescale: Option<i64>) -> Result<()> {
    let out_fmt = if fmt == "mov" { "mov" } else { "mp4" };

    let mut ictx = format::input(input)
        .map_err(|e| FrameForgeError::Export(format!("open input for remux failed: {e}")))?;

    let mut octx = format::output_as(output, out_fmt)
        .map_err(|e| FrameForgeError::Export(format!("create output for remux failed: {e}")))?;

    // Map input streams to output streams, copying parameters bit-for-bit.
    let input_streams: Vec<ffmpeg_next::Stream> = ictx.streams().collect();
    let mut stream_mapping = vec![-1i32; input_streams.len()];
    let mut ost_index = 0;

    for (ist_index, ist) in input_streams.iter().enumerate() {
        let medium = ist.parameters().medium();
        if medium != media::Type::Video
            && medium != media::Type::Audio
            && medium != media::Type::Subtitle
        {
            continue;
        }

        stream_mapping[ist_index] = ost_index;
        ost_index += 1;

        let mut ost = octx
            .add_stream(ffmpeg_next::encoder::find(ffmpeg_next::codec::Id::None))
            .map_err(|e| FrameForgeError::Export(format!("add_stream failed: {e}")))?;
        ost.set_parameters(ist.parameters());
        ost.set_time_base(ist.time_base());

        let params_ptr = unsafe { ost.parameters().as_mut_ptr() };
        if params_ptr.is_null() {
            return Err(FrameForgeError::Export(
                "output stream parameters are null".into(),
            ));
        }
        unsafe {
            (*params_ptr).codec_tag = 0;
        }
    }

    if ost_index == 0 {
        return Err(FrameForgeError::Export(
            "no audio/video/subtitle streams to remux".into(),
        ));
    }

    // Apply MP4 muxer options in-process.
    let mut opts = Dictionary::new();
    opts.set("avoid_negative_ts", "make_zero");
    opts.set("use_editlist", "0");
    if let Some(ts) = timescale {
        opts.set("video_track_timescale", &ts.to_string());
    }
    let remaining = octx
        .write_header_with(opts)
        .map_err(|e| FrameForgeError::Export(format!("remux write_header failed: {e}")))?;
    let unconsumed: Vec<_> = remaining.iter().collect();
    if !unconsumed.is_empty() {
        eprintln!("remux: unconsumed muxer options: {:?}", unconsumed);
    }
    drop(remaining);

    let mut base_offsets: Vec<i64> = vec![0; ost_index as usize];
    let mut base_dts_offsets: Vec<i64> = vec![0; ost_index as usize];
    let mut last_dts: Vec<Option<i64>> = vec![None; ost_index as usize];

    for (stream, mut pkt) in ictx.packets() {
        let ist_index = stream.index();
        if ist_index >= stream_mapping.len() {
            continue;
        }
        let oi = stream_mapping[ist_index];
        if oi < 0 {
            continue;
        }

        let oi_usize = oi as usize;
        pkt.set_stream(oi_usize);
        pkt.set_position(-1);

        // Rebase DTS/PTS to be non-negative and monotonic within this stream.
        let pkt_dts = pkt.dts();
        let pkt_pts = pkt.pts();
        if let (Some(dts), Some(pts)) = (pkt_dts, pkt_pts) {
            let new_dts = match last_dts[oi_usize] {
                Some(ld) if dts <= ld => ld + 1,
                _ => dts.max(0),
            };
            let new_pts = match last_dts[oi_usize] {
                Some(ld) if pts <= ld => ld + 1,
                _ => pts.max(0),
            };
            pkt.set_dts(Some(new_dts));
            pkt.set_pts(Some(new_pts));
            last_dts[oi_usize] = Some(new_dts);
            base_offsets[oi_usize] = new_dts;
            base_dts_offsets[oi_usize] = new_pts;
        }

        pkt.write_interleaved(&mut octx)
            .map_err(|e| FrameForgeError::Export(format!("remux write failed: {e}")))?;
    }

    octx.write_trailer()
        .map_err(|e| FrameForgeError::Export(format!("remux write_trailer failed: {e}")))?;
    Ok(())
}

fn start_offset(path: &std::path::Path, video_ist_index: usize) -> f64 {
    let mut ictx = match format::input(path) {
        Ok(c) => c,
        Err(_) => return 0.0,
    };
    let stream = match ictx.stream(video_ist_index) {
        Some(s) => s,
        None => return 0.0,
    };
    let st = stream.start_time();
    let tb = stream.time_base();
    let tb_sec = tb.0 as f64 / tb.1 as f64;
    if st != i64::MIN {
        return st as f64 * tb_sec;
    }
    // Fallback: stream start_time is AV_NOPTS_VALUE. Use the first video
    // packet's PTS so frame_seconds is measured from the actual first frame
    // instead of an absolute (large) PTS.
    for (s, pkt) in ictx.packets() {
        if s.index() != video_ist_index {
            continue;
        }
        if let Some(pts) = pkt.pts() {
            return pts as f64 * tb_sec;
        }
        break;
    }
    0.0
}

fn ensure_pts_gte_dts(pkt: &mut packet::Packet) {
    if let (Some(pts), Some(dts)) = (pkt.pts(), pkt.dts()) {
        if pts < dts {
            pkt.set_pts(Some(dts));
        }
    }
}

/// Decode timestamp for a spliced packet: presentation timestamp minus the
/// packet's source reorder offset (`pts - dts`). Presentation timestamps are
/// never altered here — the previous clamp chain pushed DTS repairs into
/// PTS, which produced 1ms collisions and duplicated timestamps at every
/// join. Decode monotonicity is enforced against the previous packet with a
/// one-frame-step bump, capped at the packet's own PTS; the cap is only
/// exceeded when the previous part's reorder delay differs from this
/// part's (delay mismatch at a splice), where monotonic decode order wins.
fn join_dts(new_pts: i64, reorder_offset: i64, last_dts: i64, step: i64) -> i64 {
    let mut dts = new_pts - reorder_offset;
    if dts <= last_dts {
        dts = (last_dts + step.max(1)).min(new_pts);
        if dts <= last_dts {
            dts = last_dts + step.max(1);
        }
    }
    dts
}

#[allow(clippy::too_many_arguments)]
/// Detect whether `data` uses Annex B start codes.
fn is_annexb(data: &[u8]) -> bool {
    data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1])
}

/// Split a byte stream into NAL units, returning (nal_type, slice) for each.
/// Handles both Annex B and length-prefixed (AVCC) formats.
fn split_nals(data: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    if is_annexb(data) {
        let mut starts = Vec::new();
        let mut i = 0;
        while i + 3 <= data.len() {
            if data[i..].starts_with(&[0, 0, 0, 1]) {
                starts.push((i, 4usize));
                i += 4;
            } else if data[i..].starts_with(&[0, 0, 1]) {
                starts.push((i, 3usize));
                i += 3;
            } else {
                i += 1;
            }
        }
        for (idx, &(start, sc)) in starts.iter().enumerate() {
            let nal_start = start + sc;
            let nal_end = starts.get(idx + 1).map(|&(s, _)| s).unwrap_or(data.len());
            if nal_start < nal_end && nal_start < data.len() {
                let nal = &data[nal_start..nal_end];
                if !nal.is_empty() {
                    out.push((nal[0] & 0x1f, nal.to_vec()));
                }
            }
        }
    } else {
        // length-prefixed
        let mut i = 0;
        while i + 4 <= data.len() {
            let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
            if len == 0 || i + 4 + len > data.len() {
                break;
            }
            let nal = &data[i + 4..i + 4 + len];
            if !nal.is_empty() {
                out.push((nal[0] & 0x1f, nal.to_vec()));
            }
            i += 4 + len;
        }
    }
    out
}

fn packet_has_sps(data: &[u8]) -> bool {
    split_nals(data).iter().any(|(t, _)| *t == 7)
}

fn packet_has_idr(data: &[u8]) -> bool {
    split_nals(data).iter().any(|(t, _)| *t == 5)
}

/// Convert a single NAL unit to Annex B form (start code + nal).
fn nal_to_annexb(nal: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(nal.len() + 4);
    v.extend_from_slice(&[0, 0, 0, 1]);
    v.extend_from_slice(nal);
    v
}

/// Convert a single NAL unit to length-prefixed form.
fn nal_to_avcc(nal: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(nal.len() + 4);
    v.extend_from_slice(&(nal.len() as u32).to_be_bytes());
    v.extend_from_slice(nal);
    v
}

/// Extract SPS+PPS NAL units from avcC or Annex B extradata.
fn extract_sps_pps_nals(extradata: &[u8]) -> Vec<Vec<u8>> {
    let mut nals = Vec::new();
    if extradata.is_empty() {
        return nals;
    }
    if is_annexb(extradata) {
        for (t, n) in split_nals(extradata) {
            if t == 7 || t == 8 {
                nals.push(n);
            }
        }
    } else if extradata.first() == Some(&1) {
        // avcC
        if extradata.len() >= 6 {
            let num_sps = (extradata[5] & 0x1f) as usize;
            let mut i = 6;
            for _ in 0..num_sps {
                if i + 2 > extradata.len() {
                    break;
                }
                let len = u16::from_be_bytes([extradata[i], extradata[i + 1]]) as usize;
                i += 2;
                if i + len > extradata.len() {
                    break;
                }
                if len > 0 {
                    nals.push(extradata[i..i + len].to_vec());
                }
                i += len;
            }
            if i < extradata.len() {
                let num_pps = extradata[i] as usize;
                i += 1;
                for _ in 0..num_pps {
                    if i + 2 > extradata.len() {
                        break;
                    }
                    let len = u16::from_be_bytes([extradata[i], extradata[i + 1]]) as usize;
                    i += 2;
                    if i + len > extradata.len() {
                        break;
                    }
                    if len > 0 {
                        nals.push(extradata[i..i + len].to_vec());
                    }
                    i += len;
                }
            }
        }
    } else {
        // try length-prefixed generic
        for (t, n) in split_nals(extradata) {
            if t == 7 || t == 8 {
                nals.push(n);
            }
        }
    }
    nals
}

/// Prepend source SPS+PPS to a packet's data if it contains an IDR and
/// does not already carry SPS. Returns the (possibly modified) data.
fn inject_sps_pps(data: &[u8], sps_pps: &[Vec<u8>]) -> Vec<u8> {
    if sps_pps.is_empty() || !packet_has_idr(data) || packet_has_sps(data) {
        return data.to_vec();
    }
    let annexb = is_annexb(data);
    let mut out = Vec::with_capacity(data.len() + 64);
    for nal in sps_pps {
        if annexb {
            out.extend_from_slice(&nal_to_annexb(nal));
        } else {
            out.extend_from_slice(&nal_to_avcc(nal));
        }
    }
    out.extend_from_slice(data);
    out
}

#[allow(clippy::too_many_arguments)]
fn copy_part(
    ictx: &mut format::context::Input,
    octx: &mut format::context::Output,
    video_ist_index: usize,
    video_ost_index: usize,
    start_offset_seconds: f64,
    part: Part,
    base_pts: &mut i64,
    base_dts: &mut i64,
    last_pts: &mut i64,
    last_dts: &mut i64,
    use_avc3: bool,
    source_sps_pps: &[Vec<u8>],
    inject_sps: bool,
    cancel: &CancelToken,
    progress: &ProgressCallback,
    seg_idx: usize,
    total_segments: usize,
    seg_start: f64,
    seg_end: f64,
) -> Result<()> {
    let ist_tb = ictx
        .stream(video_ist_index)
        .ok_or_else(|| FrameForgeError::Export("video stream missing".into()))?
        .time_base();
    let out_tb = octx
        .stream(video_ost_index)
        .ok_or_else(|| FrameForgeError::Export("video output stream missing".into()))?
        .time_base();
    let tb_sec = ist_tb.0 as f64 / ist_tb.1 as f64;

    let seek_target_seconds = start_offset_seconds + part.start;
    let seek_pts = (seek_target_seconds * 1_000_000.0) as i64;
    ictx.seek(seek_pts, i64::MIN..seek_pts)
        .map_err(|e| FrameForgeError::Export(format!("seek failed: {e}")))?;

    let mut stream_start_pts: Option<i64> = None;
    let mut prev_rel_dts: Option<i64> = None;
    let mut dts_step: i64 = 1;
    let mut wrote = false;
    let mut part_last_pts = *base_pts;
    let mut part_last_dts = *base_dts;
    let mut wrap_offset: i64 = 0;
    let mut prev_raw_pts: Option<i64> = None;

    // Reset timeline tracking at the start of each part so DTS/PTS are
    // computed fresh for this segment without being clamped against the
    // previous part's last DTS. advance_timeline already advanced
    // base_pts/base_dts to maintain continuity between parts.
    *last_dts = i64::MIN;
    *last_pts = i64::MIN;

    let mut last_progress = std::time::Instant::now();
    let mut pkt_count: u32 = 0;

    for (stream, mut pkt) in ictx.packets() {
        if cancel.is_cancelled() {
            return Err(FrameForgeError::Export("export cancelled".into()));
        }
        if stream.index() != video_ist_index {
            continue;
        }
        let raw_pts = pkt.pts().unwrap_or(0);
        if let Some(prev) = prev_raw_pts {
            if raw_pts + (1i64 << 32) < prev {
                wrap_offset += 1i64 << 33;
            }
        }
        prev_raw_pts = Some(raw_pts + wrap_offset);
        let pkt_pts = raw_pts + wrap_offset;
        // adjust dts similarly
        let raw_dts = pkt.dts().unwrap_or(raw_pts);
        let dts_wrap = if raw_dts + (1i64 << 32) < raw_pts {
            wrap_offset + (1i64 << 33)
        } else {
            wrap_offset
        };
        let pkt_dts = raw_dts + dts_wrap;
        let pkt_seconds = pkt_pts as f64 * tb_sec - start_offset_seconds;
        if pkt_seconds < part.start - EPS {
            continue;
        }
        if pkt_seconds + EPS >= part.end {
            break;
        }

        // Parameter-set injection for join legality (avc3): ensure each
        // IDR access unit carries its own SPS+PPS so the decoder switches
        // parameter sets at the join instead of relying on a single avcC.
        if inject_sps && use_avc3 {
            if let Some(data) = pkt.data() {
                // Fast path: only IDR access units without in-band SPS need
                // injection. Scanning every packet (including non-IDR) and
                // copying its data was O(total file size) of wasted work on
                // the stream-copy path.
                if packet_has_idr(data) && !packet_has_sps(data) {
                    let data = data.to_vec();
                    let new_data = inject_sps_pps(&data, source_sps_pps);
                    if new_data.len() != data.len() {
                        let mut new_pkt = ffmpeg_next::packet::Packet::copy(&new_data);
                        new_pkt.set_pts(pkt.pts());
                        new_pkt.set_dts(pkt.dts());
                        new_pkt.set_flags(pkt.flags());
                        new_pkt.set_stream(pkt.stream());
                        pkt = new_pkt;
                    }
                }
            }
        }

        // Shift the whole part by its first kept packet's PTS (the IDR the
        // seek + filter land on): presentation then starts exactly at
        // base_pts, and applying the same shift to DTS preserves each
        // packet's source pts-dts reorder offset. Shifting by the first DTS
        // (previous behaviour) left a reorder-delay presentation hole at
        // every copy join.
        if stream_start_pts.is_none() {
            stream_start_pts = Some(pkt_pts);
        }
        let origin_pts = stream_start_pts.unwrap_or(pkt_pts);
        let relative_pts = pkt_pts - origin_pts;
        let relative_dts = pkt_dts - origin_pts;

        pkt.set_pts(Some(relative_pts));
        pkt.set_dts(Some(relative_dts));
        pkt.rescale_ts(ist_tb, out_tb);

        let rel_pts = pkt.pts().unwrap_or(0);
        let rel_dts = pkt.dts().unwrap_or(0);
        // File head only: absorb this GOP's reorder delay into the
        // presentation base so the first decode timestamp is 0 instead of
        // negative. Negative head DTS makes the Matroska muxer apply an
        // uneven timestamp shift to the first GOP's B-frames. The uniform
        // head offset is the same every B-frame file carries (edit lists /
        // container start offsets trim it); joins stay exact because
        // advance_timeline builds on the adjusted base.
        // Only the file head absorbs the GOP's reorder delay into the
        // presentation base. Mid-file copy parts must not: base_pts already
        // accounts for the prior parts and adding it again creates a
        // presentation-time hole at every join.
        if part.start <= 1e-9 && *last_dts == i64::MIN {
            *base_pts += (rel_pts - rel_dts).max(0);
        }
        if let Some(prev) = prev_rel_dts {
            if rel_dts > prev {
                dts_step = rel_dts - prev;
            }
        }
        prev_rel_dts = Some(rel_dts);
        let new_pts = rel_pts + *base_pts;
        let new_dts = join_dts(new_pts, rel_pts - rel_dts, *last_dts, dts_step);

        pkt.set_pts(Some(new_pts));
        pkt.set_dts(Some(new_dts));
        ensure_pts_gte_dts(&mut pkt);
        pkt.set_stream(video_ost_index);
        pkt.set_position(-1);
        if use_avc3 {
            if let Err(e) = pkt.write_interleaved(octx) {
                return Err(FrameForgeError::Export(format!(
                    "video copy avc3 write failed: {e}"
                )));
            }
        } else {
            if let Err(e) = pkt.write_interleaved(octx) {
                return Err(FrameForgeError::Export(format!(
                    "video copy write failed: {e}"
                )));
            }
        }
        part_last_pts = new_pts;
        part_last_dts = new_dts;
        *last_pts = new_pts;
        *last_dts = new_dts;
        wrote = true;
        pkt_count = pkt_count.wrapping_add(1);
        if seg_end > seg_start
            && total_segments > 0
            && (pkt_count & 511 == 0 || last_progress.elapsed().as_millis() >= 100)
        {
            let local = ((pkt_seconds - part.start) / (part.end - part.start)).clamp(0.0, 1.0);
            progress((seg_idx as f32 + local as f32) / total_segments as f32);
            last_progress = std::time::Instant::now();
        }
    }

    if !wrote {
        return Err(FrameForgeError::Export(format!(
            "no video packets written for part [{:.3}..{:.3}]; clip stream              layout likely differs from the first clip",
            part.start, part.end
        )));
    }
    advance_timeline(
        part,
        out_tb,
        base_pts,
        base_dts,
        part_last_pts,
        part_last_dts,
        wrote,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn copy_audio_stream(
    ictx: &mut format::context::Input,
    octx: &mut format::context::Output,
    audio_ist_index: usize,
    audio_ost_index: usize,
    video_start_offset_seconds: f64,
    seg_start: f64,
    seg_end: f64,
    base_pts: &mut i64,
    base_dts: &mut i64,
    last_pts: &mut i64,
    last_dts: &mut i64,
    cancel: &CancelToken,
) -> Result<()> {
    let ist_tb = ictx
        .stream(audio_ist_index)
        .ok_or_else(|| FrameForgeError::Export("audio stream missing".into()))?
        .time_base();
    let out_tb = octx
        .stream(audio_ost_index)
        .ok_or_else(|| FrameForgeError::Export("audio output stream missing".into()))?
        .time_base();
    let tb_sec = ist_tb.0 as f64 / ist_tb.1 as f64;

    // Measure audio on the video stream's clock origin (see process_audio):
    // segment times are video-relative, and the audio/video start offset is
    // presentation information that must survive into the output.
    let seek_target_seconds = video_start_offset_seconds + seg_start;
    let seek_pts = (seek_target_seconds * 1_000_000.0) as i64;
    ictx.seek(seek_pts, i64::MIN..seek_pts).map_err(|e| {
        FrameForgeError::Export(format!(
            "audio copy seek to {seek_pts} failed; aborting instead of \
             copying audio from wherever the input happens to be: {e}"
        ))
    })?;

    // Input-tick origin of the segment start on this stream. Rebasing
    // against it (rather than against the first packet) keeps a late
    // audio start as a real gap at the head of the segment instead of
    // pulling the audio onto the video start.
    let origin_ticks: Option<i64> = if tb_sec > 0.0 {
        Some(((video_start_offset_seconds + seg_start) / tb_sec).round() as i64)
    } else {
        None
    };

    let mut fallback_origin: Option<i64> = None;
    let mut wrote = false;
    let mut part_last_pts = *base_pts;
    let mut part_last_dts = *base_dts;

    for (stream, mut pkt) in ictx.packets() {
        if cancel.is_cancelled() {
            return Err(FrameForgeError::Export("export cancelled".into()));
        }
        if stream.index() != audio_ist_index {
            continue;
        }

        let pkt_pts = pkt.pts().unwrap_or(0);
        let pkt_seconds = pkt_pts as f64 * tb_sec - video_start_offset_seconds;
        if pkt_seconds < seg_start - EPS {
            continue;
        }
        if pkt_seconds + EPS >= seg_end {
            break;
        }

        let pkt_dts = pkt.dts().unwrap_or(pkt_pts);
        let stream_origin = match origin_ticks {
            Some(origin) => origin,
            None => *fallback_origin.get_or_insert(pkt_dts),
        };
        let relative_pts = (pkt_pts - stream_origin).max(0);
        let relative_dts = (pkt_dts - stream_origin).max(0);

        pkt.set_pts(Some(relative_pts));
        pkt.set_dts(Some(relative_dts));
        pkt.rescale_ts(ist_tb, out_tb);

        let mut new_pts = pkt.pts().unwrap_or(0) + *base_pts;
        let mut new_dts = pkt.dts().unwrap_or(0) + *base_dts;

        if new_dts < *base_dts {
            new_dts = *base_dts;
        }
        if new_dts <= *last_dts {
            new_dts = *last_dts + 1;
        }
        if new_pts < new_dts {
            new_pts = new_dts;
        }
        if new_pts < *base_pts {
            new_pts = *base_pts;
            if new_pts < new_dts {
                new_pts = new_dts;
            }
        }

        let data = pkt.data().unwrap_or(&[]);
        let mut out_pkt = packet::Packet::copy(data);
        out_pkt.set_flags(pkt.flags());
        out_pkt.set_pts(Some(new_pts));
        out_pkt.set_dts(Some(new_dts));
        out_pkt.set_stream(audio_ost_index);
        out_pkt.set_position(-1);

        out_pkt
            .write_interleaved(octx)
            .map_err(|e| FrameForgeError::Export(format!("audio copy write failed: {e}")))?;
        part_last_pts = new_pts;
        part_last_dts = new_dts;
        *last_pts = new_pts;
        *last_dts = new_dts;
        wrote = true;
    }

    if wrote {
        *base_pts = part_last_pts + 1;
        *base_dts = part_last_dts + 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn reencode_part(
    ictx: &mut format::context::Input,
    octx: &mut format::context::Output,
    video_ist_index: usize,
    video_ost_index: usize,
    start_offset_seconds: f64,
    part: Part,
    active_spec: &mut VideoEncoderSpec,
    encoder_params: &VideoEncoderParams,
    quality_preset: &str,
    base_pts: &mut i64,
    base_dts: &mut i64,
    last_pts: &mut i64,
    last_dts: &mut i64,
    cancel: &CancelToken,
    progress: &ProgressCallback,
    seg_idx: usize,
    total_segments: usize,
    seg_start: f64,
    seg_end: f64,
) -> Result<()> {
    let ist_tb = ictx
        .stream(video_ist_index)
        .ok_or_else(|| FrameForgeError::Export("video stream missing".into()))?
        .time_base();
    let out_tb = octx
        .stream(video_ost_index)
        .ok_or_else(|| FrameForgeError::Export("video output stream missing".into()))?
        .time_base();
    let tb_sec = ist_tb.0 as f64 / ist_tb.1 as f64;

    let params = ictx
        .stream(video_ist_index)
        .ok_or_else(|| FrameForgeError::Export("video stream missing".into()))?
        .parameters();
    let dec_ctx = codec::Context::from_parameters(params.clone())
        .map_err(|e| FrameForgeError::Export(format!("decoder context failed: {e}")))?;
    let mut dec = dec_ctx
        .decoder()
        .video()
        .map_err(|e| FrameForgeError::Export(format!("decoder video failed: {e}")))?;
    dec.set_parameters(params)
        .map_err(|e| FrameForgeError::Export(format!("decoder set_parameters failed: {e}")))?;

    // A fresh encoder per part guarantees the first frame is an IDR.
    let (mut enc, hw, spec) = open_encoder_with_fallback(
        active_spec,
        encoder_params,
        quality_preset,
        &active_spec.name,
    )?;
    *active_spec = spec;
    // Seek a little before the part start so the decoder lands on a
    // keyframe that precedes it (ffmpeg seeks snap to keyframes). Frames
    // before part.start are filtered out by feed_frame, so the output range
    // stays exact while avoiding "no frames produced" on mid-GOP parts.
    let seek_target_seconds = start_offset_seconds + (part.start - 60.0).max(0.0);
    let seek_pts = (seek_target_seconds * 1_000_000.0) as i64;
    ictx.seek(seek_pts, i64::MIN..seek_pts)
        .map_err(|e| FrameForgeError::Export(format!("seek failed: {e}")))?;
    dec.flush();

    let mut frame = ffmpeg_next::util::frame::Video::empty();
    let frame_step = if encoder_params.frame_rate.numerator() > 0
        && encoder_params.frame_rate.denominator() > 0
        && encoder_params.time_base.numerator() > 0
    {
        (encoder_params.time_base.denominator() as i64
            * encoder_params.frame_rate.denominator() as i64)
            / (encoder_params.time_base.numerator() as i64
                * encoder_params.frame_rate.numerator() as i64)
    } else {
        1
    };
    let mut local_frame_pts: i64 = 0;
    let mut wrote = false;
    let mut part_last_pts = *base_pts;
    let mut part_last_dts = *base_dts;

    // Reset timeline tracking at the start of each part so DTS/PTS are
    // computed fresh for this segment without being clamped against the
    // previous part's last DTS. advance_timeline already advanced
    // base_pts/base_dts to maintain continuity between parts.
    *last_dts = i64::MIN;
    *last_pts = i64::MIN;

    // Feed packets a little past the end so B-frames at the boundary have their
    // future references.  Frames outside the part are discarded below.
    let packet_cutoff = part.end + 1.0;

    // One frame-handling path for both the packet loop and the decoder
    // drain below. The drain matters: frames still buffered in the
    // decoder's reorder delay when the packet loop breaks (part tails,
    // EOF) were previously dropped, silently shortening the part.
    let mut is_first_frame = true;
    let mut wrap_offset: i64 = 0;
    let mut prev_raw_pts: Option<i64> = None;
    let mut feed_frame = |frame: &ffmpeg_next::util::frame::Video| -> Result<()> {
        let raw = match frame.pts() {
            Some(p) if p != i64::MIN => p,
            _ => return Ok(()),
        };
        if let Some(prev) = prev_raw_pts {
            if raw + (1i64 << 32) < prev {
                wrap_offset += 1i64 << 33;
            }
        }
        prev_raw_pts = Some(raw + wrap_offset);
        let pts = raw + wrap_offset;
        // TS frames may carry AV_NOPTS_VALUE; skip them instead of
        // mis-filtering the whole part.
        let frame_seconds = pts as f64 * tb_sec - start_offset_seconds;
        if !frame_seconds.is_finite()
            || frame_seconds < part.start - EPS
            || frame_seconds + EPS >= part.end
        {
            return Ok(());
        }

        let mut norm = normalize_video_frame(
            frame,
            Some(encoder_params.width),
            Some(encoder_params.height),
            Some(&pixel_format_name(encoder_params.sw_format)),
        )?;
        // Force the first frame of every (re-)encoded boundary GOP to be
        // an IDR: a non-IDR first frame leaves the decoder without a
        // reference and produces green/corrupt output until the next keyframe.
        if is_first_frame {
            norm.set_kind(ffmpeg_next::picture::Type::I);
            is_first_frame = false;
        }
        // The encoder must see a 0-based presentation timeline for this
        // part; otherwise its output PTS includes the source timestamp and
        // the output timeline gets a gap at every join.
        norm.set_pts(Some(local_frame_pts));
        local_frame_pts += frame_step.max(1);

        if let Some(hw) = hw.as_ref() {
            unsafe { hw.upload(&mut enc, &norm) }
                .map_err(|e| FrameForgeError::Export(format!("VAAPI upload failed: {e}")))?;
        } else {
            enc.send_frame(&norm)
                .map_err(|e| FrameForgeError::Export(format!("encoder send_frame failed: {e}")))?;
        }

        let mut out_pkt = packet::Packet::empty();
        while match enc.receive_packet(&mut out_pkt) {
            Ok(()) => true,
            Err(e) if is_drain_end(&e) => false,
            Err(e) => {
                return Err(FrameForgeError::Export(format!(
                    "encoder receive failed: {e}"
                )))
            }
        } {
            out_pkt.rescale_ts(ist_tb, out_tb);
            let enc_pts = out_pkt.pts().unwrap_or(0);
            let enc_dts = out_pkt.dts().unwrap_or(enc_pts);
            // Presentation anchors at the part base (encoder PTS is
            // 0-based for this part); DTS derives from the packet's own
            // reorder offset and never edits PTS. File-head packets
            // absorb the reorder delay into the base (see copy_part).
            if part.start <= 1e-9 && *last_dts == i64::MIN {
                *base_pts += (enc_pts - enc_dts).max(0);
            }
            let new_pts = *base_pts + enc_pts;
            let new_dts = join_dts(new_pts, enc_pts - enc_dts, *last_dts, frame_step);

            out_pkt.set_pts(Some(new_pts));
            out_pkt.set_dts(Some(new_dts));
            out_pkt.set_stream(video_ost_index);
            out_pkt.set_position(-1);
            ensure_pts_gte_dts(&mut out_pkt);

            let ost_extra = octx.stream(video_ost_index).map(|s| s.parameters());
            let avcc_mode = ost_extra
                .as_ref()
                .map(|p| {
                    let e = unsafe { parameters_extradata(p.as_ptr()) };
                    e.map(|d| !d.is_empty() && d[0] == 0x01).unwrap_or(false)
                })
                .unwrap_or(false);
            if avcc_mode {
                let converted = annexb_to_avcc(out_pkt.data().unwrap_or(&[]));
                let mut write_pkt = packet::Packet::copy(&converted);
                write_pkt.set_pts(out_pkt.pts());
                write_pkt.set_dts(out_pkt.dts());
                write_pkt.set_flags(out_pkt.flags());
                write_pkt.set_stream(video_ost_index);
                write_pkt.set_position(-1);
                write_pkt.write_interleaved(octx).map_err(|e| {
                    FrameForgeError::Export(format!("video encode write failed: {e}"))
                })?;
            } else {
                out_pkt.write_interleaved(octx).map_err(|e| {
                    FrameForgeError::Export(format!("video encode write failed: {e}"))
                })?;
            }
            part_last_pts = new_pts;
            part_last_dts = new_dts;
            *last_pts = new_pts;
            *last_dts = new_dts;
            wrote = true;
        }
        Ok(())
    };

    let mut reenc_last_progress = std::time::Instant::now();
    let mut reenc_pkt_count: u32 = 0;

    for (stream, pkt) in ictx.packets() {
        if cancel.is_cancelled() {
            return Err(FrameForgeError::Export("export cancelled".into()));
        }
        if stream.index() != video_ist_index {
            continue;
        }
        let pkt_seconds = pkt.pts().unwrap_or(0) as f64 * tb_sec - start_offset_seconds;
        if pkt_seconds >= packet_cutoff {
            break;
        }

        if let Err(e) = dec.send_packet(&pkt) {
            if is_drain_end(&e) {
                // Decoder buffer full: drain available frames, then retry.
                while match dec.receive_frame(&mut frame) {
                    Ok(()) => {
                        feed_frame(&frame).map_err(|fe| {
                            FrameForgeError::Export(format!("feed_frame failed: {fe}"))
                        })?;
                        true
                    }
                    Err(e) if is_drain_end(&e) => false,
                    Err(e) => {
                        return Err(FrameForgeError::Export(format!(
                            "decoder receive failed: {e}"
                        )))
                    }
                } {}
                dec.send_packet(&pkt).map_err(|e| {
                    FrameForgeError::Export(format!("decoder send_packet failed: {e}"))
                })?;
            } else {
                return Err(FrameForgeError::Export(format!(
                    "decoder send_packet failed: {e}"
                )));
            }
        }
        while match dec.receive_frame(&mut frame) {
            Ok(()) => true,
            Err(e) if is_drain_end(&e) => false,
            Err(e) => {
                return Err(FrameForgeError::Export(format!(
                    "decoder receive failed: {e}"
                )))
            }
        } {
            feed_frame(&frame)
                .map_err(|e| FrameForgeError::Export(format!("feed_frame failed: {e}")))?;
        }
        reenc_pkt_count = reenc_pkt_count.wrapping_add(1);
        if seg_end > seg_start
            && total_segments > 0
            && (reenc_pkt_count & 511 == 0 || reenc_last_progress.elapsed().as_millis() >= 100)
        {
            let local = ((pkt_seconds - part.start) / (part.end - part.start)).clamp(0.0, 1.0);
            progress((seg_idx as f32 + local as f32) / total_segments as f32);
            reenc_last_progress = std::time::Instant::now();
        }
    }

    // Drain frames still held in the decoder's reorder buffer (part tails,
    // EOF) so boundary B-frames are encoded instead of silently lost.
    dec.send_eof()
        .map_err(|e| FrameForgeError::Export(format!("decoder send_eof failed: {e}")))?;
    loop {
        match dec.receive_frame(&mut frame) {
            Ok(()) => {
                feed_frame(&frame).map_err(|e| {
                    FrameForgeError::Export(format!("drain feed_frame failed: {e}"))
                })?;
            }
            Err(e) if is_drain_end(&e) => break,
            Err(e) => {
                return Err(FrameForgeError::Export(format!(
                    "drain receive failed: {e}"
                )))
            }
        }
    }
    drop(feed_frame);

    // Flush this part's encoder.
    enc.send_eof()
        .map_err(|e| FrameForgeError::Export(format!("encoder send_eof failed: {e}")))?;
    let mut out_pkt = packet::Packet::empty();
    while match enc.receive_packet(&mut out_pkt) {
        Ok(()) => true,
        Err(e) if is_drain_end(&e) => false,
        Err(e) => {
            return Err(FrameForgeError::Export(format!(
                "encoder receive failed: {e}"
            )))
        }
    } {
        out_pkt.rescale_ts(ist_tb, out_tb);
        let enc_pts = out_pkt.pts().unwrap_or(0);
        let enc_dts = out_pkt.dts().unwrap_or(enc_pts);
        if part.start <= 1e-9 && *last_dts == i64::MIN {
            *base_pts += (enc_pts - enc_dts).max(0);
        }
        let new_pts = *base_pts + enc_pts;
        let new_dts = join_dts(new_pts, enc_pts - enc_dts, *last_dts, frame_step);
        out_pkt.set_pts(Some(new_pts));
        out_pkt.set_dts(Some(new_dts));
        out_pkt.set_stream(video_ost_index);
        out_pkt.set_position(-1);
        ensure_pts_gte_dts(&mut out_pkt);
        let ost_extra = octx.stream(video_ost_index).map(|s| s.parameters());
        let avcc_mode = ost_extra
            .as_ref()
            .map(|p| {
                let e = unsafe { parameters_extradata(p.as_ptr()) };
                e.map(|d| !d.is_empty() && d[0] == 0x01).unwrap_or(false)
            })
            .unwrap_or(false);
        if avcc_mode {
            let converted = annexb_to_avcc(out_pkt.data().unwrap_or(&[]));
            let mut write_pkt = packet::Packet::copy(&converted);
            write_pkt.set_pts(out_pkt.pts());
            write_pkt.set_dts(out_pkt.dts());
            write_pkt.set_flags(out_pkt.flags());
            write_pkt.set_stream(video_ost_index);
            write_pkt.set_position(-1);
            write_pkt.write_interleaved(octx).map_err(|e| {
                FrameForgeError::Export(format!("video encode flush write failed: {e}"))
            })?;
        } else {
            out_pkt.write_interleaved(octx).map_err(|e| {
                FrameForgeError::Export(format!("video encode flush write failed: {e}"))
            })?;
        }
        part_last_pts = new_pts;
        part_last_dts = new_dts;
        *last_pts = new_pts;
        *last_dts = new_dts;
        wrote = true;
    }

    if !wrote {
        return Err(FrameForgeError::SmartRenderUnsupported(format!(
            "boundary re-encode produced no frames for part [{:.3}..{:.3}]",
            part.start, part.end
        )));
    }
    advance_timeline(
        part,
        out_tb,
        base_pts,
        base_dts,
        part_last_pts,
        part_last_dts,
        wrote,
    );
    Ok(())
}

fn advance_timeline(
    part: Part,
    out_tb: ffmpeg_next::Rational,
    base_pts: &mut i64,
    base_dts: &mut i64,
    part_last_pts: i64,
    part_last_dts: i64,
    wrote: bool,
) {
    let tb_sec = out_tb.0 as f64 / out_tb.1 as f64;
    let ticks = if tb_sec > 0.0 {
        (part.duration() / tb_sec).round() as i64
    } else {
        0
    };
    let expected_pts = *base_pts + ticks.max(0);
    let expected_dts = *base_dts + ticks.max(0);
    *base_pts = if wrote {
        expected_pts.max(part_last_pts + 1)
    } else {
        expected_pts
    };
    // Decode slots are uniform too: every frame consumes exactly one slot
    // regardless of reorder, so the DTS base advances by the same nominal
    // duration as PTS. Advancing only to `part_last_dts + 1` (previous
    // behaviour) made the DTS base lag by up to a frame step per part,
    // which the old clamp chain then compensated by shifting PTS at joins.
    *base_dts = if wrote {
        expected_dts.max(part_last_dts + 1)
    } else {
        expected_dts
    };
}

#[allow(clippy::too_many_arguments)]
fn process_audio(
    ictx: &mut format::context::Input,
    octx: &mut format::context::Output,
    video_start_offset_seconds: f64,
    seg_start: f64,
    seg_end: f64,
    audio_transcoders: &mut [Option<AudioTranscoder>],
    cancel: &CancelToken,
) -> Result<()> {
    let seek_target_seconds = video_start_offset_seconds + seg_start;
    let seek_pts = (seek_target_seconds * 1_000_000.0) as i64;
    ictx.seek(seek_pts, i64::MIN..seek_pts)
        .map_err(|e| FrameForgeError::Export(format!("audio seek failed: {e}")))?;

    for t in audio_transcoders.iter_mut().flatten() {
        t.decoder.flush();
    }

    if audio_transcoders.iter().all(Option::is_none) {
        return Ok(());
    }

    // Whether the first kept frame of this segment has been placed at its
    // presentation position for each stream (see the alignment below).
    let mut segment_aligned = vec![false; audio_transcoders.len()];

    for (stream, pkt) in ictx.packets() {
        if cancel.is_cancelled() {
            return Err(FrameForgeError::Export("export cancelled".into()));
        }
        let ist_index = stream.index();
        let Some(t) = audio_transcoders
            .get_mut(ist_index)
            .and_then(Option::as_mut)
        else {
            continue;
        };
        let tb = stream.time_base();
        let tb_sec = tb.0 as f64 / tb.1 as f64;
        // Audio and video timestamps share one container clock, so both
        // must be measured from the same origin: the video stream's start
        // time (the origin segment times use for the video track).
        // Subtracting the audio stream's *own* start time would force its
        // first packet to t=0 and erase the genuine inter-stream start
        // offset, shifting the audio relative to the picture.
        let pkt_seconds = pkt.pts().unwrap_or(0) as f64 * tb_sec - video_start_offset_seconds;
        if pkt_seconds + EPS >= seg_end {
            continue;
        }

        t.decoder.send_packet(&pkt).map_err(|e| {
            FrameForgeError::Export(format!("audio decoder send_packet failed: {e}"))
        })?;
        let mut frame = ffmpeg_next::util::frame::Audio::empty();
        while match t.decoder.receive_frame(&mut frame) {
            Ok(()) => true,
            Err(e) if is_drain_end(&e) => false,
            Err(e) => {
                return Err(FrameForgeError::Export(format!(
                    "audio decoder receive failed: {e}"
                )))
            }
        } {
            // Decoded frame timestamps carry the *stream* timebase (the
            // demuxer/decoder stamps them from packet timestamps), e.g.
            // 1/90000 in MPEG-TS — verified empirically: successive MP2
            // frame pts step by 2160 ticks = 1152 samples at 1/90000,
            // while the decoder context tb is 1/48000. Using the decoder
            // tb here would inflate every frame time by the tb ratio.
            let frame_seconds =
                frame.pts().unwrap_or(0) as f64 * tb_sec - video_start_offset_seconds;
            if frame_seconds < seg_start - EPS || frame_seconds + EPS >= seg_end {
                // Advance the nominal source counter even for skipped frames
                // so sync events fire at the correct source position.
                t.source_pts += frame.samples() as i64;
                continue;
            }

            // Trim audio frames that cross the segment end so the encoded
            // timeline matches the (frame-accurate) video cut instead of
            // dragging in samples from beyond seg_end.
            let audio_rate = t.decoder.rate();
            if audio_rate > 0 {
                let frame_samples = frame.samples();
                let frame_end = frame_seconds + frame_samples as f64 / audio_rate as f64;
                if frame_end > seg_end + EPS {
                    let allowed = ((seg_end - frame_seconds) * audio_rate as f64).floor() as usize;
                    if allowed == 0 {
                        // The whole frame falls beyond the segment end;
                        // advance the nominal counter so sync events keep
                        // firing at the correct source position.
                        t.source_pts += frame.samples() as i64;
                        continue;
                    }
                    if allowed < frame_samples {
                        frame.set_samples(allowed);
                    }
                }
            }

            // Place the first kept frame at its presentation position
            // when the segment starts at the head of the source. There,
            // a gap before the first audio frame is the genuine
            // inter-stream start offset (audio stream starts after the
            // video stream): it must become silence on the output
            // timeline instead of being erased by the sample counter.
            // Mid-source segments are excluded on purpose — their
            // first-frame remainder is sub-frame packetization (< 1
            // frame), not presentation offset, and inserting it would
            // fight the segment-join timestamp forcing after each
            // segment, drifting the audio end by up to a frame per join.
            // The inserted silence goes through the same FIFO as sync
            // corrections, so negative sync deltas compose with it in
            // sample order.
            if seg_start < 1e-6 && !segment_aligned[ist_index] {
                segment_aligned[ist_index] = true;
                let out_rate = t.time_base.1 as f64;
                // Use the pre-computed inter-stream offset (audio start minus
                // video start) instead of relying on the first decoded frame's
                // PTS, which may be missing or inaccurate.  Positive offset
                // means audio starts after video; insert that much silence at
                // the head of the output so A/V stay aligned from t=0.
                let gap_seconds = t.audio_start_offset_seconds.max(0.0);
                let gap = (gap_seconds * out_rate).round() as i64;
                if gap > 0 {
                    write_audio_silence(t, octx, gap as usize)?;
                    t.source_pts += gap;
                }
            }

            // One continuous sample counter across the whole output.
            if let Some(resampler) = t.resampler.as_mut() {
                let mut out_frame = ffmpeg_next::util::frame::Audio::empty();
                resampler
                    .run(&frame, &mut out_frame)
                    .map_err(|e| FrameForgeError::Export(format!("resample failed: {e}")))?;
                let mut to_send = vec![out_frame];
                // Drain internally buffered converted frames.
                loop {
                    let mut extra = ffmpeg_next::util::frame::Audio::empty();
                    match resampler.flush(&mut extra) {
                        Ok(Some(_)) => {
                            if extra.samples() > 0 {
                                to_send.push(extra);
                            } else {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                for mut of in to_send {
                    if of.samples() == 0 {
                        continue;
                    }
                    let seg_end_samples =
                        ((seg_end - seg_start) * t.time_base.1 as f64).round() as i64;
                    enqueue_audio_frame(t, octx, &mut of, seg_end_samples)?;
                }
            } else {
                let seg_end_samples = ((seg_end - seg_start) * t.time_base.1 as f64).round() as i64;
                enqueue_audio_frame(t, octx, &mut frame, seg_end_samples)?;
            }
        }
    }

    // Flush each audio decoder at the end of the segment so no frames leak into
    // the next segment.  The encoder is shared across segments, so `send_eof` is
    // only called once at the very end of the export.
    for t in audio_transcoders.iter_mut().flatten() {
        t.decoder.flush();
    }

    Ok(())
}

/// Queue one decoded/resampled audio frame and emit as many complete encoder
/// frames as the FIFO now contains. Applies any audio-sync events (global +
/// per-range offsets) due at the frame's nominal (source) position, and
/// consumes pending drops from the front of the incoming frame.
/// `seg_end_samples` is the segment end in output-rate samples; catch-up
/// drops are never applied to frames at or past it, so a range that ends at
/// the segment end does not eat its own tail (source-window sync semantics).
fn enqueue_audio_frame(
    t: &mut AudioTranscoder,
    octx: &mut format::context::Output,
    frame: &mut ffmpeg_next::util::frame::Audio,
    seg_end_samples: i64,
) -> Result<()> {
    // 1. Advance the nominal (source-sample) counter by this frame and
    // apply sync events due at its start. Events and drop deadlines live
    // on the nominal timeline; judging them by the presented counter
    // (`next_pts`) mis-fires range ends by exactly the accumulated shift
    // (inserted silence ends a positive range early, dropped samples let
    // a negative range overrun its end). The event cursor is monotonic
    // across export segments, so each event is applied exactly once.
    let frame_source_start = t.source_pts;
    t.source_pts += frame.samples() as i64;
    for ev in t.sync.take_due(frame_source_start) {
        if ev.delta > 0 {
            // Closing a negative range restores exactly the samples that were
            // actually dropped; other positive deltas insert silence as-is.
            let applied = t.sync.settle_restore(ev.at);
            let inserted = if applied > 0 { applied } else { ev.delta };
            write_audio_silence(t, octx, inserted as usize)?;
            t.sync.record_silence(inserted);
        } else if ev.delta < 0 {
            t.sync.request_drop(-ev.delta, ev.restore_at);
        }
    }

    // 2. Consume pending drops from the front of the incoming frame. A
    // drop is registered when the source position reaches its start, so
    // the samples it must remove are at or after that position — exactly
    // the incoming frame and its successors, never samples already
    // queued in the FIFO (those precede the drop position).
    // Frames at or past seg_end are not eligible: a range ending at the
    // segment end has no post-range audio to absorb the delay, so the
    // output runs long instead of eating the range tail.
    if t.sync.pending_drop() > 0 && frame_source_start < seg_end_samples {
        let drop = t.sync.take_drop(frame.samples());
        if drop > 0 {
            if drop >= frame.samples() {
                return Ok(());
            }
            *frame = drop_front_samples(frame, drop, t.fifo_layout)?;
        }
    }

    if t.fifo.is_none() {
        frame.set_pts(Some(t.next_pts));
        t.next_pts += frame.samples() as i64;
        t.encoder.send_frame(frame).map_err(|e| {
            FrameForgeError::Export(format!(
                "audio send_frame failed (direct, samples={}): {e}",
                frame.samples()
            ))
        })?;
        return write_audio_packets(t, octx);
    }

    {
        let fifo = t.fifo.as_mut().expect("fifo checked above");
        fifo.write_frame(frame)?;
    }

    drain_audio_fifo(t, octx)
}

/// Return a copy of `frame` with its first `drop` samples removed.
///
/// Used to consume sync drops from the incoming frame (see
/// [`enqueue_audio_frame`]). Routing the frame through a temporary FIFO
/// reuses the tested planar/packed copy logic in `AudioFifo` instead of
/// hand-rolling per-format plane arithmetic. Caller guarantees
/// `0 < drop < frame.samples()`.
fn drop_front_samples(
    frame: &ffmpeg_next::util::frame::Audio,
    drop: usize,
    layout: ffmpeg_next::channel_layout::ChannelLayout,
) -> Result<ffmpeg_next::util::frame::Audio> {
    let total = frame.samples();
    debug_assert!(drop > 0 && drop < total);
    let mut fifo = AudioFifo::new(frame.format(), layout.channels())?;
    fifo.write_frame(frame)?;
    let mut scratch = ffmpeg_next::util::frame::Audio::new(frame.format(), drop, layout);
    let discarded = fifo.read_into(&mut scratch, drop)?;
    if discarded != drop {
        return Err(FrameForgeError::Export(format!(
            "audio FIFO returned {discarded} of {drop} samples at trim"
        )));
    }
    let mut out = ffmpeg_next::util::frame::Audio::new(frame.format(), total - drop, layout);
    let read = fifo.read_into(&mut out, total - drop)?;
    if read != total - drop {
        return Err(FrameForgeError::Export(format!(
            "audio FIFO returned {read} of {} samples at trim",
            total - drop
        )));
    }
    Ok(out)
}

/// Insert `samples` of silence into the audio timeline (positive sync delta).
fn write_audio_silence(
    t: &mut AudioTranscoder,
    octx: &mut format::context::Output,
    samples: usize,
) -> Result<()> {
    if samples == 0 {
        return Ok(());
    }
    let mut frame = ffmpeg_next::util::frame::Audio::new(t.fifo_format, samples, t.fifo_layout);
    for plane in 0..frame.planes() {
        frame.data_mut(plane).fill(0);
    }
    if t.fifo.is_some() {
        t.fifo.as_mut().expect("fifo checked").write_frame(&frame)?;
        drain_audio_fifo(t, octx)
    } else {
        frame.set_pts(Some(t.next_pts));
        t.next_pts += samples as i64;
        t.encoder.send_frame(&frame).map_err(|e| {
            FrameForgeError::Export(format!("audio silence send_frame failed: {e}"))
        })?;
        write_audio_packets(t, octx)
    }
}

fn drain_audio_fifo(t: &mut AudioTranscoder, octx: &mut format::context::Output) -> Result<()> {
    let frame_size = t.frame_size;
    if frame_size == 0 {
        return Ok(());
    }

    loop {
        let available = t.fifo.as_ref().map(AudioFifo::size).unwrap_or(0);
        if available < frame_size {
            break;
        }
        let mut out =
            ffmpeg_next::util::frame::Audio::new(t.fifo_format, frame_size, t.fifo_layout);
        let read = t
            .fifo
            .as_mut()
            .expect("fifo checked by caller")
            .read_into(&mut out, frame_size)?;
        if read != frame_size {
            return Err(FrameForgeError::Export(format!(
                "audio FIFO returned {read} of {frame_size} samples"
            )));
        }
        out.set_samples(frame_size);
        out.set_pts(Some(t.next_pts));
        t.next_pts += frame_size as i64;

        t.encoder.send_frame(&out).map_err(|e| {
            FrameForgeError::Export(format!(
                "audio send_frame failed (fifo, samples={}, format={:?}): {e}",
                out.samples(),
                out.format()
            ))
        })?;
        write_audio_packets(t, octx)?;
    }
    Ok(())
}

/// Emit the final partial FIFO frame, padded with silence.  Encoders with a
/// fixed frame size (AAC) reject larger frames but accept one final padded
/// frame, so the tail of the timeline is not dropped.
fn flush_audio_fifo(t: &mut AudioTranscoder, octx: &mut format::context::Output) -> Result<()> {
    let frame_size = t.frame_size;
    if frame_size == 0 {
        return Ok(());
    }

    // Apply sync events due at the final source position. A range ending
    // exactly at the end of the stream has no following frame to trigger
    // its end event in enqueue_audio_frame; without this pass the closing
    // drop (positive range) or restoring silence (negative range) would
    // never be applied and the output would run long by the offset.
    for ev in t.sync.take_due(t.source_pts) {
        if ev.delta > 0 {
            let applied = t.sync.settle_restore(ev.at);
            let inserted = if applied > 0 { applied } else { ev.delta };
            write_audio_silence(t, octx, inserted as usize)?;
            t.sync.record_silence(inserted);
        } else if ev.delta < 0 {
            t.sync.request_drop(-ev.delta, ev.restore_at);
        }
    }

    // Expire drops whose range ended at the final source position: no
    // post-range audio remains to absorb the correction, so the drop must
    // not eat the tail (source-window sync semantics).
    t.sync.begin_segment(t.source_pts);

    // Honor any remaining negative-delta drop by discarding that many
    // samples from the stream tail, so a correction that reaches the end
    // of the output is still applied. The tail is the correct end to
    // trim: every sample still queued precedes the drop's source
    // position, so removing from the FIFO front would delete audio the
    // correction was never aimed at.
    let avail = t.fifo.as_ref().map(AudioFifo::size).unwrap_or(0);
    let drop_tail = t.sync.take_drop(avail);
    let mut budget = avail - drop_tail;

    loop {
        if budget == 0 {
            break;
        }
        let available = t.fifo.as_ref().map(AudioFifo::size).unwrap_or(0);
        if available == 0 {
            break;
        }
        let take = available.min(frame_size).min(budget);
        budget -= take;
        let mut out =
            ffmpeg_next::util::frame::Audio::new(t.fifo_format, frame_size, t.fifo_layout);
        if take < frame_size {
            for plane in 0..out.planes() {
                out.data_mut(plane).fill(0);
            }
        }
        let read = t
            .fifo
            .as_mut()
            .expect("fifo checked by caller")
            .read_into(&mut out, take)?;
        if read != take {
            return Err(FrameForgeError::Export(format!(
                "audio FIFO returned {read} of {take} samples at flush"
            )));
        }
        out.set_samples(frame_size);
        out.set_pts(Some(t.next_pts));
        t.next_pts += take as i64;
        t.encoder
            .send_frame(&out)
            .map_err(|e| FrameForgeError::Export(format!("audio flush send_frame failed: {e}")))?;
        write_audio_packets(t, octx)?;
    }
    Ok(())
}

fn write_audio_packets(t: &mut AudioTranscoder, octx: &mut format::context::Output) -> Result<()> {
    let mut out_pkt = packet::Packet::empty();
    while match t.encoder.receive_packet(&mut out_pkt) {
        Ok(()) => true,
        Err(e) if is_drain_end(&e) => false,
        Err(e) => {
            return Err(FrameForgeError::Export(format!(
                "audio encoder receive failed: {e}"
            )))
        }
    } {
        out_pkt.set_stream(t.ost_index);
        out_pkt.set_position(-1);
        let out_tb = octx.stream(t.ost_index).unwrap().time_base();
        out_pkt.rescale_ts(t.time_base, out_tb);
        out_pkt
            .write_interleaved(octx)
            .map_err(|e| FrameForgeError::Export(format!("audio write failed: {e}")))?;
    }
    Ok(())
}

/// Open a video encoder, degrading a requested hardware encoder to software
/// when the runtime cannot open it.  Returns the encoder, optional VAAPI frames
/// context, and the spec that actually opened.
fn open_encoder_with_fallback(
    spec: &VideoEncoderSpec,
    params: &VideoEncoderParams,
    quality_preset: &str,
    requested: &str,
) -> Result<(
    encoder::Video,
    Option<crate::vaapi::VaapiFrames>,
    VideoEncoderSpec,
)> {
    let mut spec = spec.clone();
    match open_video_encoder(
        codec::Context::new_with_codec(spec.codec),
        params,
        &spec,
        quality_preset,
    ) {
        Ok((enc, hw)) => Ok((enc, hw, spec)),
        Err(e) => {
            if !spec.hardware {
                return Err(e);
            }
            let failed = spec.name.clone();
            let sw = software_h264().ok_or_else(|| {
                FrameForgeError::Export(format!(
                    "hardware encoder '{failed}' failed ({e}) and no software H.264 encoder is available"
                ))
            })?;
            let reason = format!("'{failed}' failed at runtime ({e}); using software H.264");
            spec = VideoEncoderSpec {
                name: sw.name().to_string(),
                codec: sw,
                hardware: false,
                fallback_reason: Some(reason),
            };
            set_last_encoder_report(EncoderReport {
                requested: requested.to_string(),
                encoder: spec.name.clone(),
                hardware: false,
                fallback_reason: spec.fallback_reason.clone(),
            });
            let (enc, hw) = open_video_encoder(
                codec::Context::new_with_codec(spec.codec),
                params,
                &spec,
                quality_preset,
            )?;
            Ok((enc, hw, spec))
        }
    }
}

unsafe fn codec_extradata(ptr: *const ffmpeg_next::ffi::AVCodecContext) -> Option<Vec<u8>> {
    let p = (*ptr).extradata;
    let size = (*ptr).extradata_size;
    if p.is_null() || size <= 0 {
        return None;
    }
    Some(std::slice::from_raw_parts(p, size as usize).to_vec())
}

unsafe fn parameters_extradata(ptr: *const ffmpeg_next::ffi::AVCodecParameters) -> Option<Vec<u8>> {
    let p = (*ptr).extradata;
    let size = (*ptr).extradata_size;
    if p.is_null() || size <= 0 {
        return None;
    }
    Some(std::slice::from_raw_parts(p, size as usize).to_vec())
}

/// Convert an AVCDecoderConfigurationRecord (`avcC`) into the sequence of
/// length-prefixed NAL units (SPS/PPS) used inside `avc3` samples.
/// Split an H.264 extradata blob (AVCDecoderConfigurationRecord or Annex B)
/// into its SPS and PPS NAL units.
#[allow(clippy::type_complexity)]
fn extract_parameter_sets(extradata: &[u8]) -> Option<(Vec<Vec<u8>>, Vec<Vec<u8>>)> {
    let mut sps = Vec::new();
    let mut pps = Vec::new();
    if extradata.is_empty() {
        return None;
    }

    if extradata.starts_with(&[0, 0, 0, 1]) || extradata.starts_with(&[0, 0, 1]) {
        let mut i = 0;
        while i + 3 <= extradata.len() {
            let nalu_start = if extradata[i..].starts_with(&[0, 0, 0, 1]) {
                i + 4
            } else if extradata[i..].starts_with(&[0, 0, 1]) {
                i + 3
            } else {
                i += 1;
                continue;
            };
            let mut j = nalu_start;
            while j < extradata.len() {
                if j + 3 <= extradata.len() && extradata[j..].starts_with(&[0, 0, 0, 1]) {
                    break;
                }
                if j + 2 <= extradata.len() && extradata[j..].starts_with(&[0, 0, 1]) {
                    break;
                }
                j += 1;
            }
            let nalu = &extradata[nalu_start..j];
            let nal_type = nalu.first().map(|b| b & 0x1f).unwrap_or(0);
            if nal_type == 7 {
                sps.push(nalu.to_vec());
            } else if nal_type == 8 {
                pps.push(nalu.to_vec());
            }
            i = j;
        }
    } else if extradata[0] == 1 {
        // AVCDecoderConfigurationRecord: version(1) + profile + compatibility +
        // level + length_size_byte + num_sps(5 bits) = 6 bytes minimum before
        // the first SPS length prefix. Guard against truncated extradata so a
        // malformed stream cannot panic the export thread (H1).
        if extradata.len() < 6 {
            return None;
        }
        let num_sps = (extradata[5] & 0x1f) as usize;
        let mut i = 6;
        for _ in 0..num_sps {
            if i + 2 > extradata.len() {
                return None;
            }
            let len = u16::from_be_bytes([extradata[i], extradata[i + 1]]) as usize;
            i += 2;
            if i + len > extradata.len() {
                return None;
            }
            if len > 0 {
                sps.push(extradata[i..i + len].to_vec());
            }
            i += len;
        }
        if i >= extradata.len() {
            return None;
        }
        let num_pps = extradata[i] as usize;
        i += 1;
        for _ in 0..num_pps {
            if i + 2 > extradata.len() {
                return None;
            }
            let len = u16::from_be_bytes([extradata[i], extradata[i + 1]]) as usize;
            i += 2;
            if i + len > extradata.len() {
                return None;
            }
            if len > 0 {
                pps.push(extradata[i..i + len].to_vec());
            }
            i += len;
        }
    } else {
        return None;
    }

    if sps.is_empty() || pps.is_empty() {
        None
    } else {
        Some((sps, pps))
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    fn u(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.data.get(self.bit / 8)?;
            let bit = (byte >> (7 - (self.bit % 8))) & 1;
            v = (v << 1) | bit as u32;
            self.bit += 1;
        }
        Some(v)
    }

    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.u(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        if zeros == 0 {
            Some(0)
        } else {
            Some((1 << zeros) - 1 + self.u(zeros)?)
        }
    }

    #[allow(dead_code)]
    fn se(&mut self) -> Option<i32> {
        let k = self.ue()?;
        Some(if k % 2 == 1 {
            k.div_ceil(2) as i32
        } else {
            -((k / 2) as i32)
        })
    }
}

/// Remove H.264 emulation-prevention bytes (`00 00 03` -> `00 00`).
fn nal_rbsp(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut i = 0;
    while i < nal.len() {
        if i + 2 < nal.len() && nal[i] == 0 && nal[i + 1] == 0 && nal[i + 2] == 3 {
            out.push(0);
            out.push(0);
            i += 3;
        } else {
            out.push(nal[i]);
            i += 1;
        }
    }
    out
}

/// Return the SPS RBSP bits that precede `vui_parameters_present_flag`.
///
/// Two SPS with identical core bits can be used interchangeably for decoding;
/// the VUI only carries display/timing hints and does not affect slice
/// parsing.  This lets smart rendering use the encoder's `avcC` for copied
/// packets whose SPS differs only in VUI.
fn sps_core_bits(nal: &[u8]) -> Option<Vec<u8>> {
    if nal.len() < 4 {
        return None;
    }
    let rbsp = nal_rbsp(&nal[1..]);
    let mut r = BitReader::new(&rbsp);
    let profile = r.u(8)?;
    r.u(8)?; // constraint flags
    r.u(8)?; // level
    r.ue()?; // sps_id

    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        r.ue()?; // chroma_format_idc
        r.ue()?; // bit_depth_luma_minus8
        r.ue()?; // bit_depth_chroma_minus8
        r.u(1)?; // qpprime_y_zero_transform_bypass_flag
        if r.u(1)? == 1 {
            // Scaling matrices are rare; if present, bail out to the safe
            // full re-encode path.
            return None;
        }
    }

    r.ue()?; // log2_max_frame_num_minus4
    let poc_type = r.ue()?;
    if poc_type == 0 {
        r.ue()?; // log2_max_pic_order_cnt_lsb_minus4
    } else if poc_type == 1 {
        r.u(1)?; // delta_pic_order_always_zero_flag
        r.se()?; // offset_for_non_ref_pic
        r.se()?; // offset_for_top_to_bottom_field
        let n = r.ue()?;
        for _ in 0..n {
            r.se()?;
        }
    }

    r.ue()?; // max_num_ref_frames
    r.u(1)?; // gaps_in_frame_num_value_allowed_flag
    r.ue()?; // pic_width_in_mbs_minus1
    r.ue()?; // pic_height_in_map_units_minus1
    let frame_mbs_only = r.u(1)?;
    if frame_mbs_only == 0 {
        r.u(1)?; // mb_adaptive_frame_field_flag
    }
    r.u(1)?; // direct_8x8_inference_flag
    if r.u(1)? == 1 {
        r.ue()?; // frame_crop_left_offset
        r.ue()?; // frame_crop_right_offset
        r.ue()?; // frame_crop_top_offset
        r.ue()?; // frame_crop_bottom_offset
    }

    let core_bits = r.bit;
    let full = core_bits / 8;
    let rem = core_bits % 8;
    let mut out = rbsp[..full].to_vec();
    if rem > 0 {
        let mask = 0xFFu8 << (8 - rem);
        out.push(rbsp[full] & mask);
    }
    Some(out)
}

#[allow(dead_code)]
fn pps_compatible(a: &[u8], b: &[u8]) -> bool {
    fn parse(nal: &[u8]) -> Option<(u32, u32, u32)> {
        if nal.len() < 2 {
            return None;
        }
        let rbsp = nal_rbsp(&nal[1..]);
        let mut r = BitReader::new(&rbsp);
        r.ue()?; // pps_id
        r.ue()?; // sps_id
        let entropy = r.u(1)?;
        r.u(1)?; // bottom_field_pic_order
        let slice_groups = r.ue()?;
        if slice_groups > 0 {
            return None;
        }
        r.ue()?; // num_ref_idx_l0_default_active_minus1
        r.ue()?; // num_ref_idx_l1_default_active_minus1
        let wp = r.u(1)?;
        let wbp = r.u(2)?;
        Some((entropy, wp, wbp))
    }
    let pa = parse(a).map(|(e, _, _)| e);
    let pb = parse(b).map(|(e, _, _)| e);
    match (pa, pb) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Compare SPS fields that affect decoding.  Returns true if the two SPS are
/// compatible for decoding (the decoder can parse the slice headers).
#[allow(dead_code)]
fn sps_decode_compatible(a: &[u8], b: &[u8]) -> bool {
    // Parse both SPS into a minimal set of fields.
    #[allow(clippy::type_complexity)]
    fn parse(nal: &[u8]) -> Option<(u8, u8, u32, u32, u8, bool, bool, bool)> {
        if nal.len() < 4 {
            return None;
        }
        let rbsp = nal_rbsp(&nal[1..]);
        let mut r = BitReader::new(&rbsp);
        let profile = r.u(8)? as u8;
        r.u(8)?; // constraint flags
        let level = r.u(8)? as u8;
        r.ue()?; // sps_id

        if matches!(
            profile,
            100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
        ) {
            r.ue()?; // chroma_format_idc
            r.ue()?; // bit_depth_luma_minus8
            r.ue()?; // bit_depth_chroma_minus8
            r.u(1)?; // qpprime_y_zero_transform_bypass_flag
            if r.u(1)? == 1 {
                // scaling matrices present: skip them
                for _ in 0..8 {
                    if r.u(1)? == 1 {
                        let size = 16usize;
                        let mut last = 8i32;
                        for _ in 0..size {
                            let delta = r.se()?;
                            if delta != 0 {
                                last = (last + delta + 256) % 256;
                            }
                        }
                    }
                }
                if profile != 83 && profile != 86 && profile != 118 && profile != 128 {
                    // chroma scaling matrices (only for non-4:4:4)
                }
            }
        }

        let _ = r.ue()?; // log2_max_frame_num_minus4 (skip, GOP size doesn't affect decode)
        let poc_type = r.ue()? as u8;
        if poc_type == 0 {
            r.ue()?; // log2_max_pic_order_cnt_lsb_minus4 (skip)
        } else if poc_type == 1 {
            r.u(1)?;
            r.se()?;
            r.se()?;
            let n = r.ue()?;
            for _ in 0..n {
                r.se()?;
            }
        }
        let _ = r.ue()?; // max_num_ref_frames (skip, decoder tolerates fewer refs)
        r.u(1)?; // gaps_in_frame_num_value_allowed_flag (skip)
        let w = r.ue()?; // pic_width_in_mbs_minus1
        let h = r.ue()?; // pic_height_in_map_units_minus1
        let frame_mbs_only = r.u(1)? == 1;
        if !frame_mbs_only {
            r.u(1)?; // mb_adaptive_frame_field_flag
        }
        let direct_8x8 = r.u(1)? == 1;
        let crop = r.u(1)? == 1;
        let mut _crop_l = 0u32;
        let mut _crop_r = 0u32;
        let mut _crop_t = 0u32;
        let mut _crop_b = 0u32;
        if crop {
            _crop_l = r.ue()?;
            _crop_r = r.ue()?;
            _crop_t = r.ue()?;
            _crop_b = r.ue()?;
        }
        Some((
            profile,
            level,
            w,
            h,
            poc_type,
            frame_mbs_only,
            direct_8x8,
            crop,
        ))
    }
    let a = match parse(a) {
        Some(v) => v,
        None => return false,
    };
    let b = match parse(b) {
        Some(v) => v,
        None => return false,
    };
    // Compare the fields that affect decoding.
    a.0 == b.0
        && a.1 == b.1
        && a.2 == b.2
        && a.3 == b.3
        && a.4 == b.4
        && a.5 == b.5
        && a.6 == b.6
        && a.7 == b.7
}

/// Extract weighted_pred and weighted_bipred settings from the source's PPS.
/// Parse weighted_pred and weighted_bipred_idc from a PPS NAL unit.
/// Returns (weightp, weightb, cabac) for x264.
fn parse_pps_refs(pps: &[u8]) -> Option<usize> {
    if pps.len() < 2 {
        return None;
    }
    let rbsp = nal_rbsp(&pps[1..]);
    let mut r = BitReader::new(&rbsp);
    r.ue(); // pps_id
    r.ue(); // sps_id
    r.u(1); // entropy
    r.u(1); // bottom_field
    let _slice_groups = r.ue().unwrap_or(0);
    if _slice_groups > 0 {
        return None;
    }
    let ref_l0 = r.ue().unwrap_or(0);
    Some(ref_l0 as usize + 1)
}

fn parse_weighted_pred(pps: &[u8]) -> (u32, u32, bool) {
    if pps.len() < 2 {
        return (0, 0, false);
    }
    let rbsp = nal_rbsp(&pps[1..]);
    let mut r = BitReader::new(&rbsp);
    r.ue(); // pps_id
    r.ue(); // sps_id
    let entropy = r.u(1).unwrap_or(0); // entropy_coding_mode
    r.u(1); // bottom_field_pic_order
    let _slice_groups = r.ue().unwrap_or(0);
    if _slice_groups > 0 {
        return (1, 0, entropy == 1);
    }
    r.ue(); // num_ref_idx_l0
    r.ue(); // num_ref_idx_l1
    let wp = r.u(1).unwrap_or(0);
    let wbp = r.u(2).unwrap_or(0);
    let weightp = if wp == 1 {
        if wbp == 2 {
            2
        } else {
            1
        }
    } else {
        0
    };
    let weightb = if wbp == 2 { 1 } else { 0 };
    (weightp, weightb, entropy == 1)
}

/// Decode-relevant PPS fields needed to replicate the source parameter set
/// in a boundary encoder. Every field here is written into slice headers or
/// drives CABAC initialization, so a mismatch corrupts copied/re-encoded
/// GOPs spliced into a single avc1 stream.
#[derive(Debug, Clone, PartialEq)]
struct PpsFields {
    entropy_coding_mode: u32,
    num_ref_idx_l0_default_minus1: u32,
    weighted_pred: u32,
    weighted_bipred_idc: u32,
    pic_init_qp: i32,
    chroma_qp_index_offset: i32,
    deblocking_filter_control_present: bool,
    redundant_pic_cnt_present: bool,
    transform_8x8_mode: Option<bool>,
}

/// Parse the slice-affecting fields of a PPS NAL unit. Returns `None` for
/// syntax this engine cannot replicate (slice groups) or truncated RBSP.
fn parse_pps_fields(nal: &[u8]) -> Option<PpsFields> {
    if nal.len() < 2 {
        return None;
    }
    let rbsp = nal_rbsp(&nal[1..]);
    let mut r = BitReader::new(&rbsp);
    r.ue()?; // pps_id
    r.ue()?; // sps_id
    let entropy_coding_mode = r.u(1)?;
    r.u(1)?; // bottom_field_pic_order_in_frame_present_flag
    let num_slice_groups_minus1 = r.ue()?;
    if num_slice_groups_minus1 > 0 {
        return None; // libx264 always writes a single slice group
    }
    let num_ref_idx_l0_default_minus1 = r.ue()?;
    r.ue()?; // num_ref_idx_l1_default_active_minus1
    let weighted_pred = r.u(1)?;
    let weighted_bipred_idc = r.u(2)?;
    let pic_init_qp_minus26 = r.se()?;
    r.se()?; // pic_init_qs_minus26 (CAVLC chroma QP init; libx264 writes 0)
    let chroma_qp_index_offset = r.se()?;
    let deblocking_filter_control_present = r.u(1)? == 1;
    r.u(1)?; // constrained_intra_pred_flag
    let redundant_pic_cnt_present = r.u(1)? == 1;
    // PPS extension (`more_rbsp_data`): `transform_8x8_mode_flag`. Extension
    // data is present iff the RBSP stop bit (highest set bit of the last
    // non-zero byte) lies beyond the current position; otherwise the
    // remaining bits are just the stop bit and alignment padding. Reading
    // the padding as the flag would set 8x8dct=1 for baseline sources and
    // silently promote the boundary encoder to High profile.
    let transform_8x8_mode = if more_rbsp_data(&rbsp, r.bit) {
        r.u(1).map(|v| v == 1)
    } else {
        None
    };
    Some(PpsFields {
        entropy_coding_mode,
        num_ref_idx_l0_default_minus1,
        weighted_pred,
        weighted_bipred_idc,
        pic_init_qp: (26 + pic_init_qp_minus26).clamp(0, 51),
        chroma_qp_index_offset,
        deblocking_filter_control_present,
        redundant_pic_cnt_present,
        transform_8x8_mode,
    })
}

/// H.264 `more_rbsp_data()`: true when bits beyond the RBSP trailing stop
/// bit remain at `bitpos` (i.e. an extension follows). The stop bit is the
/// highest set bit of the last non-zero byte.
fn more_rbsp_data(rbsp: &[u8], bitpos: usize) -> bool {
    let Some(last) = rbsp.iter().rposition(|&b| b != 0) else {
        return false;
    };
    let stop_pos = last * 8 + rbsp[last].leading_zeros() as usize;
    stop_pos > bitpos
}

/// Read `pic_order_cnt_type` from an SPS NAL unit. Returns `None` when the
/// SPS carries scaling matrices (libx264 cannot be steered to replicate
/// them) or the RBSP is truncated.
fn parse_sps_poc_type(nal: &[u8]) -> Option<u32> {
    if nal.len() < 4 {
        return None;
    }
    let rbsp = nal_rbsp(&nal[1..]);
    let mut r = BitReader::new(&rbsp);
    let profile = r.u(8)?;
    r.u(8)?; // constraint flags
    r.u(8)?; // level
    r.ue()?; // sps_id
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        r.ue()?; // chroma_format_idc
        r.ue()?; // bit_depth_luma_minus8
        r.ue()?; // bit_depth_chroma_minus8
        r.u(1)?; // qpprime_y_zero_transform_bypass_flag
        if r.u(1)? == 1 {
            return None; // sequence scaling matrices present
        }
    }
    r.ue()?; // log2_max_frame_num_minus4
    r.ue() // pic_order_cnt_type
}

/// True when a probe encoder's extradata replicates the source parameter
/// sets exactly enough for copied and boundary slices to share one avc1
/// configuration record: SPS compared on decode-relevant core bits (VUI
/// excluded), PPS compared byte-for-byte (it carries `pic_init_qp`, entropy
/// mode, weighted prediction and default ref counts that slice headers are
/// parsed against).
fn probe_sets_match(src: &(Vec<Vec<u8>>, Vec<Vec<u8>>), enc_extradata: &[u8]) -> bool {
    let Some(enc) = extract_parameter_sets(enc_extradata) else {
        return false;
    };
    if src.0.len() != 1 || src.1.len() != 1 || enc.0.len() != 1 || enc.1.len() != 1 {
        return false;
    }
    match (sps_core_bits(&src.0[0]), sps_core_bits(&enc.0[0])) {
        (Some(a), Some(b)) if a == b => src.1[0] == enc.1[0],
        _ => false,
    }
}

fn profile_name(id: i32) -> Option<String> {
    match id {
        66 | 578 => Some("baseline".into()),
        77 => Some("main".into()),
        100 => Some("high".into()),
        110 => Some("high10".into()),
        122 => Some("high422".into()),
        244 => Some("high444".into()),
        _ => None,
    }
}

fn pixel_format_name(p: ffmpeg_next::format::Pixel) -> String {
    format!("{:?}", p).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SyncRange;
    use frameforge_core_types::{Timebase, Timestamp};

    fn idx(seconds: &[f64]) -> KeyframeIndex {
        let tb = Timebase::new(1, 1000);
        KeyframeIndex {
            entries: seconds
                .iter()
                .map(|s| frameforge_media_probe::KeyframeEntry {
                    pts: Timestamp::from_seconds(*s, tb),
                    file_offset: 0,
                })
                .collect(),
        }
    }

    fn ev(at: i64, delta: i64, restore_at: Option<i64>) -> SyncEvent {
        SyncEvent {
            at,
            delta,
            restore_at,
        }
    }

    #[test]
    fn split_exact_keyframes_is_all_copy() {
        let idx = idx(&[0.0, 5.0, 10.0, 15.0, 20.0]);
        let parts = split_segment(&idx, 5.0, 15.0);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].kind, PartKind::Copy);
        assert!((parts[0].start - 5.0).abs() < 1e-9);
        assert!((parts[0].end - 15.0).abs() < 1e-9);
    }

    #[test]
    fn split_middle_cut_has_reencode_copy_reencode() {
        let idx = idx(&[0.0, 5.0, 10.0, 15.0, 20.0]);
        let parts = split_segment(&idx, 7.0, 17.0);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].kind, PartKind::Reencode);
        assert!((parts[0].start - 7.0).abs() < 1e-9);
        assert!((parts[0].end - 10.0).abs() < 1e-9);
        assert_eq!(parts[1].kind, PartKind::Copy);
        assert!((parts[1].start - 10.0).abs() < 1e-9);
        assert!((parts[1].end - 15.0).abs() < 1e-9);
        assert_eq!(parts[2].kind, PartKind::Reencode);
        assert!((parts[2].start - 15.0).abs() < 1e-9);
        assert!((parts[2].end - 17.0).abs() < 1e-9);
    }

    #[test]
    fn split_inside_one_gop_is_one_reencode() {
        let idx = idx(&[0.0, 10.0, 20.0]);
        let parts = split_segment(&idx, 3.0, 7.0);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].kind, PartKind::Reencode);
        assert!((parts[0].start - 3.0).abs() < 1e-9);
        assert!((parts[0].end - 7.0).abs() < 1e-9);
    }

    #[test]
    fn split_start_keyframe_end_inside() {
        let idx = idx(&[0.0, 5.0, 10.0, 15.0]);
        let parts = split_segment(&idx, 5.0, 12.0);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].kind, PartKind::Copy);
        assert!((parts[0].end - 10.0).abs() < 1e-9);
        assert_eq!(parts[1].kind, PartKind::Reencode);
        assert!((parts[1].start - 10.0).abs() < 1e-9);
        assert!((parts[1].end - 12.0).abs() < 1e-9);
    }

    #[test]
    fn sync_events_are_applied_exactly_once_across_segments() {
        let mut state = SyncState::new(vec![ev(100, 50, None), ev(200, -50, None)]);

        assert!(state.take_due(50).is_empty());
        assert_eq!(state.take_due(100), vec![ev(100, 50, None)]);
        // Same position again: nothing is replayed.
        assert!(state.take_due(100).is_empty());
        assert_eq!(state.take_due(300), vec![ev(200, -50, None)]);
        assert!(state.take_due(1000).is_empty());
    }

    type SyncSimResult = (Vec<(i64, i64)>, Vec<(i64, i64)>, i64);

    /// Simulate `enqueue_audio_frame`'s sync bookkeeping over synthetic
    /// source frames: events are judged by source position and drops
    /// consume the incoming frame front. Returns (dropped source
    /// intervals, silence insertions as (source position, len), end shift).
    fn simulate_sync(events: Vec<SyncEvent>, frame_len: i64, total_source: i64) -> SyncSimResult {
        let mut state = SyncState::new(events);
        let mut dropped: Vec<(i64, i64)> = Vec::new();
        let mut silence: Vec<(i64, i64)> = Vec::new();
        let mut source_pos: i64 = 0;
        while source_pos < total_source {
            let this = frame_len.min(total_source - source_pos);
            for ev in state.take_due(source_pos) {
                if ev.delta > 0 {
                    let applied = state.settle_restore(ev.at);
                    let inserted = if applied > 0 { applied } else { ev.delta };
                    silence.push((source_pos, inserted));
                    state.record_silence(inserted);
                } else if ev.delta < 0 {
                    state.request_drop(-ev.delta, ev.restore_at);
                }
            }
            if state.pending_drop() > 0 {
                let take = state.take_drop(this as usize) as i64;
                if take > 0 {
                    match dropped.last_mut() {
                        Some((start, len)) if *start + *len == source_pos => *len += take,
                        _ => dropped.push((source_pos, take)),
                    }
                }
            }
            source_pos += this;
        }
        (dropped, silence, state.shift())
    }

    #[test]
    fn positive_range_drop_fires_at_source_range_end() {
        // Range [48000, 144000) delayed by 24000: silence at the range
        // start, and the catch-up drop must remove samples starting at
        // the range *source* end — never the range tail before it.
        let events = vec![ev(48000, 24000, None), ev(144000, -24000, None)];
        let (dropped, silence, shift) = simulate_sync(events, 1000, 240000);
        assert_eq!(silence, vec![(48000, 24000)]);
        assert_eq!(dropped, vec![(144000, 24000)]);
        assert_eq!(shift, 0);
    }

    #[test]
    fn negative_range_restore_fires_at_source_range_end() {
        // Range [144000, 240000) advanced by 24000: the head is dropped
        // and the restoring silence lands exactly at the source range
        // end (not 24000 samples later, past the range).
        let events = vec![ev(144000, -24000, Some(240000)), ev(240000, 24000, None)];
        let (dropped, silence, shift) = simulate_sync(events, 1000, 360000);
        assert_eq!(dropped, vec![(144000, 24000)]);
        assert_eq!(silence, vec![(240000, 24000)]);
        assert_eq!(shift, 0);
    }

    #[test]
    fn short_negative_range_drop_never_leaks_past_end() {
        // Range [144000, 156000) only holds 12000 samples but asks to drop
        // 24000: just the in-range 12000 are dropped, the restore inserts
        // exactly that much, and the leftover request is discarded instead
        // of eating audio after the range.
        let events = vec![ev(144000, -24000, Some(156000)), ev(156000, 24000, None)];
        let (dropped, silence, shift) = simulate_sync(events, 1000, 240000);
        assert_eq!(dropped, vec![(144000, 12000)]);
        assert_eq!(silence, vec![(156000, 12000)]);
        assert_eq!(shift, 0);
    }

    #[test]
    fn negative_drop_expires_at_segment_start_past_range_end() {
        let mut state = SyncState::default();
        state.request_drop(1000, Some(5000));
        assert_eq!(state.pending_drop(), 1000);

        // Part of the drop is applied inside the range.
        assert_eq!(state.take_drop(300), 300);
        assert_eq!(state.pending_drop(), 700);

        // New segment begins at the range end: the remainder must not leak
        // into this segment's audio.
        state.begin_segment(5000);
        assert_eq!(state.pending_drop(), 0);

        // Restoration silence is exactly what was actually dropped.
        assert_eq!(state.settle_restore(5000), 300);
    }

    #[test]
    fn negative_drop_continues_while_range_is_active_across_segment_boundary() {
        let mut state = SyncState::default();
        state.request_drop(1000, Some(9000));

        assert_eq!(state.take_drop(200), 200);

        // Segment boundary inside the active range: pending drop survives.
        state.begin_segment(4000);
        assert_eq!(state.pending_drop(), 800);

        // Boundary at the range end: drop expires.
        state.begin_segment(9000);
        assert_eq!(state.pending_drop(), 0);
    }

    #[test]
    fn shift_tracks_net_sync_correction() {
        let mut state = SyncState::default();
        assert_eq!(state.shift(), 0);

        // Negative global-style drop: shift goes negative as samples drop.
        state.request_drop(1000, None);
        assert_eq!(state.take_drop(400), 400);
        assert_eq!(state.shift(), -400);
        assert_eq!(state.take_drop(600), 600);
        assert_eq!(state.shift(), -1000);

        // Positive insertion cancels part of it.
        state.record_silence(250);
        assert_eq!(state.shift(), -750);

        // Zero/negative records are ignored.
        state.record_silence(0);
        state.record_silence(-10);
        assert_eq!(state.shift(), -750);
    }

    #[test]
    fn shift_returns_to_zero_after_range_restore() {
        let mut state = SyncState::default();
        // Negative range: drop 500 inside the range.
        state.request_drop(500, Some(200));
        assert_eq!(state.take_drop(500), 500);
        assert_eq!(state.shift(), -500);
        // Restore silence of exactly the dropped amount cancels the shift.
        let restored = state.settle_restore(200);
        state.record_silence(restored);
        assert_eq!(state.shift(), 0);
    }

    #[test]
    fn settle_restore_uses_actually_dropped_samples() {
        let mut state = SyncState::default();

        // Opening event requests a drop of 500 samples.
        state.request_drop(500, Some(200));
        assert_eq!(state.pending_drop(), 500);

        // Only part of the drop is satisfied before the range ends.
        assert_eq!(state.take_drop(300), 300);
        assert_eq!(state.pending_drop(), 200);

        // Closing event restores exactly what was dropped; the rest is gone.
        assert_eq!(state.settle_restore(200), 300);
        assert_eq!(state.pending_drop(), 0);
    }

    #[test]
    fn build_sync_events_encodes_global_and_ranges() {
        let sync = SyncPlan {
            global: -0.5,
            ranges: vec![
                SyncRange {
                    start: 0.0,
                    end: 5.0,
                    offset: -1.0,
                },
                SyncRange {
                    start: 10.0,
                    end: 15.0,
                    offset: 2.0,
                },
            ],
        };
        let rate: u32 = 48000;
        // One exported segment covering the whole source: source and
        // output timelines coincide.
        let events = build_sync_events(Some(&sync), rate, &[(0.0, 20.0)]);
        assert_eq!(
            events,
            vec![
                // Global negative offset: drop 24000 samples at output start.
                ev(0, -24000, None),
                // Range [0, 5] offset -1s: drop 48000 at start, restore at end.
                ev(0, -48000, Some(240000)),
                ev(240000, 48000, None),
                // Range [10, 15] offset +2s: silence at start, drop at end.
                ev(480000, 96000, None),
                ev(720000, -96000, Some(720000)),
            ]
        );
    }

    #[test]
    fn build_sync_events_empty_when_plan_inactive() {
        assert!(build_sync_events(None, 48000, &[(0.0, 20.0)]).is_empty());
        let inactive = SyncPlan {
            global: 0.0,
            ranges: vec![],
        };
        assert!(build_sync_events(Some(&inactive), 48000, &[(0.0, 20.0)]).is_empty());
    }

    fn rng(start: f64, end: f64, offset: f64) -> SyncRange {
        SyncRange { start, end, offset }
    }

    fn out(start: f64, end: f64, offset: f64) -> OutputSyncRange {
        OutputSyncRange { start, end, offset }
    }

    #[test]
    fn map_ranges_trimmed_export_rebases_to_output_zero() {
        // Exporting [60, 90] of the source: range [60, 90] sits at the
        // very start of the 30s output, not beyond its end.
        let mapped = map_sync_ranges_to_output(&[rng(60.0, 90.0, 1.0)], &[(60.0, 90.0)]);
        assert_eq!(mapped, vec![out(0.0, 30.0, 1.0)]);
    }

    #[test]
    fn map_ranges_intersects_segment_edges() {
        // Range starts before the exported segment.
        let mapped = map_sync_ranges_to_output(&[rng(30.0, 75.0, -0.5)], &[(60.0, 90.0)]);
        assert_eq!(mapped, vec![out(0.0, 15.0, -0.5)]);
        // Range ends after the exported segment.
        let mapped = map_sync_ranges_to_output(&[rng(75.0, 120.0, -0.5)], &[(60.0, 90.0)]);
        assert_eq!(mapped, vec![out(15.0, 30.0, -0.5)]);
        // Range entirely outside the exported segment applies nowhere.
        let mapped = map_sync_ranges_to_output(&[rng(0.0, 30.0, -0.5)], &[(60.0, 90.0)]);
        assert!(mapped.is_empty());
    }

    #[test]
    fn map_ranges_merges_across_contiguous_segment_join() {
        // Two exported pieces of one continuous source stretch: the range
        // is one output interval, not two.
        let segments = [(60.0, 75.0), (75.0, 90.0)];
        let mapped = map_sync_ranges_to_output(&[rng(60.0, 90.0, 1.0)], &segments);
        assert_eq!(mapped, vec![out(0.0, 30.0, 1.0)]);
    }

    #[test]
    fn map_ranges_do_not_merge_across_source_gap() {
        // The middle [30, 60] is not exported, so the range applies in two
        // separate output intervals.
        let segments = [(0.0, 30.0), (60.0, 90.0)];
        let mapped = map_sync_ranges_to_output(&[rng(0.0, 90.0, 1.0)], &segments);
        assert_eq!(mapped, vec![out(0.0, 30.0, 1.0), out(30.0, 60.0, 1.0)]);
    }

    #[test]
    fn map_ranges_apply_per_occurrence_of_repeated_segment() {
        let segments = [(60.0, 90.0), (60.0, 90.0)];
        let mapped = map_sync_ranges_to_output(&[rng(60.0, 90.0, 1.0)], &segments);
        assert_eq!(mapped, vec![out(0.0, 30.0, 1.0), out(30.0, 60.0, 1.0)]);
    }

    #[test]
    fn build_sync_events_maps_ranges_through_trimmed_segment() {
        let sync = SyncPlan {
            global: 0.0,
            ranges: vec![rng(60.0, 90.0, 1.0), rng(0.0, 30.0, 2.0)],
        };
        // Only [60, 90] is exported; the [0, 30] range must not appear,
        // and [60, 90] must fire at output sample 0.
        let events = build_sync_events(Some(&sync), 48000, &[(60.0, 90.0)]);
        assert_eq!(
            events,
            vec![ev(0, 48000, None), ev(30 * 48000, -48000, Some(30 * 48000))]
        );
    }

    #[test]
    fn build_sync_events_negative_range_carries_mapped_restore_deadline() {
        let sync = SyncPlan {
            global: 0.0,
            ranges: vec![rng(60.0, 90.0, -1.0)],
        };
        let events = build_sync_events(Some(&sync), 48000, &[(60.0, 90.0)]);
        assert_eq!(
            events,
            vec![ev(0, -48000, Some(30 * 48000)), ev(30 * 48000, 48000, None),]
        );
    }

    #[test]
    fn mp2_copy_only_without_active_sync() {
        assert!(audio_stream_copied(
            true, true, false, true, false, false, None, None, None, None
        ));
        // The regression: an active sync plan must force re-encoding.
        assert!(!audio_stream_copied(
            true, true, false, true, false, true, None, None, None, None
        ));
        assert!(!audio_stream_copied(
            false, true, false, true, false, false, None, None, None, None
        ));
        assert!(!audio_stream_copied(
            true, false, false, true, false, false, None, None, None, None
        ));
    }

    #[test]
    fn segment_alignment_gap_preserves_inter_stream_start_offset() {
        // Audio stream starts 0.3s after the video stream (common origin):
        // 14400 samples of silence must precede its first frame.
        assert_eq!(segment_alignment_gap_samples(0.3, 0.0, 48000.0), 14400);
        // Frame exactly at the segment start: no gap.
        assert_eq!(segment_alignment_gap_samples(60.0, 60.0, 48000.0), 0);
        // Frame starting before the segment (straddling frame already
        // dropped by segment filtering): never a negative gap.
        assert_eq!(segment_alignment_gap_samples(59.9, 60.0, 48000.0), 0);
    }

    #[test]
    fn resolve_render_container_mp4_direct_no_intermediate() {
        let output = Path::new("/tmp/out.mp4");
        let (path, fmt, is_mp4, is_mp4_container) = resolve_render_container(output, true, "mp4");
        // Direct MP4 write: no intermediate MKV, no external ffmpeg CLI.
        assert_eq!(fmt, "mp4");
        assert!(is_mp4);
        assert!(is_mp4_container);
        assert_eq!(path, output);
        assert_eq!(path.extension().and_then(|s| s.to_str()), Some("mp4"));
    }

    #[test]
    fn resolve_render_container_matroska_passthrough() {
        let output = Path::new("/tmp/out.mkv");
        let (path, fmt, is_mp4, is_mp4_container) =
            resolve_render_container(output, false, "matroska");
        assert_eq!(fmt, "matroska");
        assert!(!is_mp4);
        assert!(!is_mp4_container);
        assert_eq!(path, output);
    }

    #[test]
    fn profile_name_known_values() {
        assert_eq!(profile_name(66), Some("baseline".to_string()));
        assert_eq!(profile_name(77), Some("main".to_string()));
        assert_eq!(profile_name(100), Some("high".to_string()));
        assert_eq!(profile_name(110), Some("high10".to_string()));
        assert_eq!(profile_name(122), Some("high422".to_string()));
        assert_eq!(profile_name(244), Some("high444".to_string()));
        assert_eq!(profile_name(999), None);
    }

    #[test]
    fn split_nals_annexb_roundtrip() {
        let data = [0u8, 0, 0, 1, 7, 1, 2, 3, 0, 0, 0, 1, 5, 4, 5, 6];
        let nals = split_nals(&data);
        assert_eq!(nals.len(), 2);
        assert_eq!(nals[0].0, 7);
        assert_eq!(nals[1].0, 5);
    }

    #[test]
    fn inject_sps_pps_adds_when_idr_missing_sps() {
        // packet with single IDR nal (type 5), no sps
        let pkt = vec![0u8, 0, 0, 1, 5, 9, 9];
        let sps = vec![vec![7u8, 1, 2], vec![8u8, 3, 4]];
        let out = inject_sps_pps(&pkt, &sps);
        // should now contain sps (type7) and pps (type8) before idr
        let nals = split_nals(&out);
        assert!(nals.iter().any(|(t, _)| *t == 7));
        assert!(nals.iter().any(|(t, _)| *t == 8));
        assert!(nals.iter().any(|(t, _)| *t == 5));
    }

    #[test]
    fn inject_sps_pps_noop_when_sps_present() {
        let pkt = vec![0u8, 0, 0, 1, 7, 1, 2, 0, 0, 0, 1, 5, 9];
        let sps = vec![vec![7u8, 9, 9]];
        let out = inject_sps_pps(&pkt, &sps);
        assert_eq!(out, pkt);
    }

    #[test]
    fn extract_sps_pps_nals_avcc() {
        // avcC with 1 sps (len 3) + 1 pps (len 2)
        let mut avcc = vec![1u8, 0x42, 0, 0x1e, 0xff, 1]; // version/profile/compat/level + num_sps count in low 5 bits? Actually extradata[5]=num_sps
                                                          // extradata[5] should be 0xE1? Let's build manually: bytes: 0 version, profile, compat, level, length_size-1=3 (0xff), num_sps=1 (0x01? low 5 bits). Use 0x01.
        let mut v = vec![1u8, 0x42, 0x00, 0x1e, 0xff, 0x01];
        v.extend_from_slice(&[0, 3, 7, 1, 2]);
        v.push(1);
        v.extend_from_slice(&[0, 2, 8, 3]);
        let nals = extract_sps_pps_nals(&v);
        assert_eq!(nals.len(), 2);
        assert_eq!(nals[0][0] & 0x1f, 7);
        assert_eq!(nals[1][0] & 0x1f, 8);
    }
}

/// Alias for the TS→MP4 conversion mode of the smart render executor.
/// Remux `input` to `output` applying +faststart (moov at front). In-process.
pub fn apply_faststart(input: &Path, output: &Path) -> Result<()> {
    let mut ictx = format::input(input)
        .map_err(|e| FrameForgeError::Export(format!("faststart: open input failed: {e}")))?;
    let mut octx = format::output_as(output, "mp4")
        .map_err(|e| FrameForgeError::Export(format!("faststart: create output failed: {e}")))?;
    // Map streams.
    let input_streams: Vec<ffmpeg_next::Stream> = ictx.streams().collect();
    let mut stream_map: Vec<i32> = vec![-1; input_streams.len()];
    let mut out_idx = 0i32;
    for (i, ist) in input_streams.iter().enumerate() {
        let medium = ist.parameters().medium();
        if medium != media::Type::Video && medium != media::Type::Audio {
            continue;
        }
        stream_map[i] = out_idx;
        out_idx += 1;
        let mut ost = octx
            .add_stream(ffmpeg_next::encoder::find(ffmpeg_next::codec::Id::None))
            .map_err(|e| FrameForgeError::Export(format!("faststart: add_stream failed: {e}")))?;
        ost.set_parameters(ist.parameters());
        ost.set_time_base(ist.time_base());
    }
    let mut opts = Dictionary::new();
    opts.set("movflags", "+faststart");
    octx.write_header_with(opts)
        .map_err(|e| FrameForgeError::Export(format!("faststart: write_header failed: {e}")))?;
    for (stream, mut pkt) in ictx.packets() {
        let idx = stream.index();
        if idx >= stream_map.len() || stream_map[idx] < 0 {
            continue;
        }
        let ost_i = stream_map[idx] as usize;
        pkt.set_stream(ost_i);
        pkt.write_interleaved(&mut octx)
            .map_err(|e| FrameForgeError::Export(format!("faststart: write failed: {e}")))?;
    }
    octx.write_trailer()
        .map_err(|e| FrameForgeError::Export(format!("faststart: trailer failed: {e}")))?;
    Ok(())
}

pub type TsToMp4Executor = SmartRenderExecutor;
pub type ConvertTsToMp4Executor = SmartRenderExecutor;
