//! frameforge-ad-detector: Multi-signal TV ad-break detection ensemble.
//!
//! Architecture (Phase 1): Comskip/VideoReDo-style multi-signal detection.
//!
//! Instead of relying on a single heuristic, the detector runs independent
//! signal extractors in parallel and fuses their votes through a weighted
//! decision engine:
//!
//!   - Black frames (frame goes to near-black for >= 0.5s)
//!   - Audio silence / loudness jump (RMS windows)
//!   - Channel logo disappearance/reappearance (corner perceptual hash)
//!   - Scene change spikes (histogram / keyframe diff)
//!   - Aspect ratio / stream property changes
//!   - Closed-captions absence (ads usually carry no CC)
//!
//! Each signal produces `SignalEvent`s. Adjacent events are merged into
//! `AdBlock`s, which are then scored by the decision engine. Blocks whose
//! confidence exceeds a threshold are emitted as `AdCandidate`s.
//!
//! Output: Vec<AdCandidate> compatible with project_export_delete_ranges.

pub mod decision;
pub mod edl;
pub mod evaluation;
pub mod fingerprint;
pub mod signals;

use frameforge_core_types::FrameForgeError;
use frameforge_media_probe::{probe, StreamKind};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Errors for ad detection.
#[derive(Debug, Error)]
pub enum AdDetectorError {
    #[error("media probe error: {0}")]
    Probe(#[from] FrameForgeError),

    #[error("ffmpeg error: {0}")]
    Ffmpeg(String),

    #[error("no video stream found")]
    NoVideoStream,

    #[error("decode error: {0}")]
    Decode(String),

    #[error("invalid parameter: {0}")]
    InvalidParam(String),
}

/// Individual signal detection result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SignalType {
    /// Black frame run detected
    Black,
    /// Scene change spike detected
    SceneChange,
    /// Audio silence window
    AudioSilence,
    /// Loudness jump between blocks
    LoudnessJump,
    /// Aspect ratio / stream property change
    AspectChange,
    /// Channel logo appearance/disappearance
    LogoChange,
    /// Closed captions absence (ads usually carry no CC)
    CcAbsence,
}

/// Convert a string representation to SignalType.
/// Used for deserializing signal names from frontend.
pub fn signal_type_from_str(s: &str) -> SignalType {
    match s {
        "Black" => SignalType::Black,
        "SceneChange" => SignalType::SceneChange,
        "AudioSilence" => SignalType::AudioSilence,
        "LoudnessJump" => SignalType::LoudnessJump,
        "AspectChange" => SignalType::AspectChange,
        "LogoChange" => SignalType::LogoChange,
        "CcAbsence" => SignalType::CcAbsence,
        _ => SignalType::Black,
    }
}

/// A single signal event with time span and strength (0.0 ..= 1.0).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SignalEvent {
    pub signal_type: SignalType,
    pub start_sec: f64,
    pub end_sec: f64,
    /// Strength of this signal (0.0 = weak, 1.0 = definitive)
    pub strength: f32,
}

/// A merged ad block composed of multiple signal events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdBlock {
    pub start_sec: f64,
    pub end_sec: f64,
    pub signal_events: Vec<SignalEvent>,
    pub fingerprint_match: bool,
}

/// Ad candidate boundary with confidence and contributing signals.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdCandidate {
    pub start_sec: f64,
    pub end_sec: f64,
    pub confidence: f32,
    pub signals: Vec<SignalType>,
}

impl AdCandidate {
    pub fn duration_sec(&self) -> f64 {
        self.end_sec - self.start_sec
    }

    pub fn midpoint_sec(&self) -> f64 {
        (self.start_sec + self.end_sec) / 2.0
    }
}

/// Configuration for ad detection.
#[derive(Debug, Clone)]
pub struct AdDetectorConfig {
    /// Minimum ad duration in seconds
    pub min_ad_duration_sec: f64,
    /// Maximum ad duration in seconds
    pub max_ad_duration_sec: f64,
    /// Confidence threshold to emit a candidate (0.0 ..= 1.0)
    pub confidence_threshold: f32,
    /// Maximum gap (seconds) to merge adjacent signal events into one block
    pub merge_gap_sec: f64,
    /// Black frame mean Y threshold (0-255)
    pub black_threshold: u8,
    /// Minimum black run duration (seconds)
    pub min_black_run_sec: f64,
    /// Scene change threshold (mean abs diff, 0-255)
    pub scene_change_threshold: f64,
    /// Silence RMS threshold (0.0-1.0)
    pub silence_rms_threshold: f64,
    /// Loudness jump threshold (RMS difference)
    pub loudness_jump_threshold: f64,
    /// Logo hamming distance change threshold
    pub logo_change_threshold: u32,
    /// Confidence weight for black signal
    pub weight_black: f32,
    /// Confidence weight for scene change signal
    pub weight_scene: f32,
    /// Confidence weight for silence signal
    pub weight_silence: f32,
    /// Confidence weight for loudness jump signal
    pub weight_loudness: f32,
    /// Confidence weight for aspect change signal
    pub weight_aspect: f32,
    /// Confidence weight for logo change signal
    pub weight_logo: f32,
    /// Confidence weight for CC absence signal
    pub weight_cc: f32,
    /// Extra confidence boost when a fingerprint match is found
    pub weight_fingerprint: f32,
    /// Optional path to ad fingerprint database
    pub fingerprint_db_path: Option<std::path::PathBuf>,
    /// Run fingerprint matching during detection (disabled by default for speed).
    /// Enable only when matching against a known-ads database is required.
    pub enable_fingerprint: bool,
}

impl Default for AdDetectorConfig {
    fn default() -> Self {
        Self {
            min_ad_duration_sec: 15.0,
            max_ad_duration_sec: 600.0,
            confidence_threshold: 0.60,
            merge_gap_sec: 2.0,
            black_threshold: 22,
            min_black_run_sec: 0.5,
            scene_change_threshold: 35.0,
            silence_rms_threshold: 0.018,
            loudness_jump_threshold: 0.05,
            logo_change_threshold: 25,
            weight_black: 0.20,
            weight_scene: 0.15,
            weight_silence: 0.20,
            weight_loudness: 0.20,
            weight_aspect: 0.05,
            weight_logo: 0.35,
            weight_cc: 0.10,
            weight_fingerprint: 0.40,
            fingerprint_db_path: None,
            enable_fingerprint: false,
        }
    }
}

/// Run the complete multi-signal ad detection pipeline on a media file.
///
/// The video stream is decoded exactly once; all four video signals (black,
/// scene change, logo change, aspect change) are computed per frame in a
/// single pass. Audio is decoded in a second pass. This avoids the 5-6x
/// redundant decode passes of the old per-signal architecture.
///
/// If `config.enable_fingerprint` is true and `config.fingerprint_db_path` is
/// set, detected blocks are matched against stored ad fingerprints.
///
/// `progress` (optional) receives a 0..=100 percentage as decoding progresses.
pub fn detect_ads(
    path: &Path,
    config: &AdDetectorConfig,
    progress: Option<&dyn Fn(f64)>,
) -> Result<Vec<AdCandidate>, AdDetectorError> {
    // Phase 0: Probe once to get stream info and duration
    let probed = probe(path)?;
    let video_stream = probed
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Video)
        .ok_or_else(|| AdDetectorError::InvalidParam("no video stream".into()))?;
    let audio_stream = probed
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Audio);
    let duration_sec = probed.format.duration_sec.unwrap_or(0.0);

    let video_stream_idx = video_stream.index as usize;
    let audio_stream_idx = audio_stream.map(|s| s.index as usize);

    // Phase 1: Single-pass video signals (black + scene + logo + aspect in one decode).
    let video_events = signals::video_multi::detect_video_signals(
        path,
        video_stream_idx,
        config,
        progress,
    )?;

    // Phase 2: Audio signals (silence + loudness jump) in a second decode pass.
    let audio_events = if let Some(audio_idx) = audio_stream_idx {
        signals::audio::detect_audio_signals(path, audio_idx, config)?
    } else {
        Vec::new()
    };

    // CC absence detection is intentionally a no-op (no side-data access in
    // ffmpeg-next); weighted at only 0.10 so it is non-fatal.
    let cc_events: Vec<SignalEvent> = Vec::new();

    // Collect all signal events
    let mut all_events: Vec<SignalEvent> = Vec::new();
    all_events.extend(video_events);
    all_events.extend(audio_events);
    all_events.extend(cc_events);

    // Sort by start time
    all_events.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Phase 2: Merge adjacent signal events into ad blocks
    let mut blocks = merge_events_into_blocks(&all_events, config.merge_gap_sec, duration_sec);

    // Phase 2b: Match blocks against fingerprint database (only if explicitly enabled).
    if config.enable_fingerprint {
        if let Some(db_path) = config.fingerprint_db_path.as_deref() {
            match fingerprint::db::open_db(db_path) {
                Ok(conn) => {
                    let video_stream_idx_for_fp = video_stream_idx;
                    let audio_idx_for_fp = audio_stream_idx;
                    for block in blocks.iter_mut() {
                        let fp = fingerprint::extract_segment_fingerprint(
                            path,
                            video_stream_idx_for_fp,
                            audio_idx_for_fp,
                            block.start_sec,
                            block.end_sec,
                            config,
                        )?;
                        let matches = fingerprint::db::find_matches(
                            &conn,
                            &fp.video_hash,
                            &fp.audio_hash,
                            0.70, // min similarity
                            5,
                        )
                        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
                        if !matches.is_empty() {
                            block.fingerprint_match = true;
                        }
                    }
                }
                Err(e) => {
                    // Fingerprint DB is optional; log and continue without it
                    eprintln!("Warning: could not open fingerprint DB: {e}");
                }
            }
        }
    }

    // Phase 3: Score blocks and emit candidates above threshold
    let candidates = decision::score_blocks(&blocks, config);

    // Phase 4: Filter by duration range
    let candidates: Vec<AdCandidate> = candidates
        .into_iter()
        .filter(|c| {
            let d = c.duration_sec();
            d >= config.min_ad_duration_sec && d <= config.max_ad_duration_sec
        })
        .collect();

    Ok(candidates)
}

/// Merge adjacent signal events into ad blocks.
fn merge_events_into_blocks(
    events: &[SignalEvent],
    merge_gap_sec: f64,
    duration_sec: f64,
) -> Vec<AdBlock> {
    if events.is_empty() {
        return Vec::new();
    }

    let mut blocks: Vec<AdBlock> = Vec::new();
    let mut current_start = events[0].start_sec;
    let mut current_end = events[0].end_sec;
    let mut current_events: Vec<SignalEvent> = vec![events[0]];

    for event in events.iter().skip(1) {
        let gap = event.start_sec - current_end;
        if gap <= merge_gap_sec {
            current_end = current_end.max(event.end_sec);
            current_events.push(*event);
        } else {
            blocks.push(AdBlock {
                start_sec: current_start,
                end_sec: current_end,
                signal_events: current_events.clone(),
                fingerprint_match: false,
            });
            current_start = event.start_sec;
            current_end = event.end_sec;
            current_events = vec![*event];
        }
    }
    blocks.push(AdBlock {
        start_sec: current_start,
        end_sec: current_end,
        signal_events: current_events,
        fingerprint_match: false,
    });

    // Filter out blocks shorter than 1 second (noise)
    blocks.retain(|b| (b.end_sec - b.start_sec) >= 1.0);

    // Clamp to video duration
    for b in blocks.iter_mut() {
        b.start_sec = b.start_sec.max(0.0).min(duration_sec);
        b.end_sec = b.end_sec.max(0.0).min(duration_sec);
        if b.end_sec <= b.start_sec {
            b.end_sec = (b.start_sec + 1.0).min(duration_sec);
        }
    }

    blocks
}

/// Legacy compatibility: re-export the old Signal enum as a type alias for
/// callers that still reference it. New code should use SignalType.
#[deprecated(note = "use SignalType instead")]
pub type Signal = SignalType;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_events_into_blocks() {
        let events = vec![
            SignalEvent {
                signal_type: SignalType::Black,
                start_sec: 10.0,
                end_sec: 11.0,
                strength: 1.0,
            },
            SignalEvent {
                signal_type: SignalType::SceneChange,
                start_sec: 11.5,
                end_sec: 11.6,
                strength: 1.0,
            },
            SignalEvent {
                signal_type: SignalType::Black,
                start_sec: 20.0,
                end_sec: 21.0,
                strength: 1.0,
            },
        ];
        let blocks = merge_events_into_blocks(&events, 2.0, 100.0);
        assert_eq!(blocks.len(), 2);
        // First block merges events at 10.0-11.0 and 11.5-11.6 (gap 0.5 <= 2.0)
        assert!((blocks[0].start_sec - 10.0).abs() < 1e-6);
        assert!((blocks[0].end_sec - 11.6).abs() < 1e-6);
        // Second block is separate (gap 8.4 > 2.0)
        assert!((blocks[1].start_sec - 20.0).abs() < 1e-6);
    }

    #[test]
    fn test_ad_candidate_duration() {
        let c = AdCandidate {
            start_sec: 10.0,
            end_sec: 30.0,
            confidence: 0.9,
            signals: vec![SignalType::Black],
        };
        assert!((c.duration_sec() - 20.0).abs() < 1e-6);
        assert!((c.midpoint_sec() - 20.0).abs() < 1e-6);
    }
}

/// Load ground truth from a text file.
/// Format: HH:MM:SS.mmm HH:MM:SS.mmm type (per line, # comments allowed)
pub fn load_truth(path: &Path) -> Result<Vec<(f64, f64, String)>, AdDetectorError> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| AdDetectorError::Ffmpeg(format!("read truth: {e}")))?;
    let mut out = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let start = parse_hhmmss_mmms(parts[0])
                .ok_or_else(|| AdDetectorError::InvalidParam(format!("invalid start time: {}", parts[0])))?;
            let end = parse_hhmmss_mmms(parts[1])
                .ok_or_else(|| AdDetectorError::InvalidParam(format!("invalid end time: {}", parts[1])))?;
            let label = if parts.len() >= 3 { parts[2].to_string() } else { "ad".to_string() };
            out.push((start, end, label));
        }
    }
    Ok(out)
}

/// Parse HH:MM:SS.mmm to seconds.
fn parse_hhmmss_mmms(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec_part: Vec<&str> = parts[2].split('.').collect();
    let sec: f64 = sec_part[0].parse().ok()?;
    let ms: f64 = if sec_part.len() > 1 {
        sec_part[1].parse().unwrap_or(0.0)
    } else {
        0.0
    };
    let ms_len = if sec_part.len() > 1 {
        sec_part[1].len() as f64
    } else {
        1.0
    };
    Some(h * 3600.0 + m * 60.0 + sec + ms / 10_f64.powf(ms_len))
}

/// Evaluation result against ground truth.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationResult {
    pub hits: usize,
    pub total_gt: usize,
    pub hit_rate: f64,
    pub false_alarms: usize,
    pub fa_per_hour: f64,
    pub precision: f64,
    pub recall: f64,
    pub total_candidates: usize,
    pub duration_sec: f64,
}

/// Evaluate detected candidates against ground truth.
///
/// Each truth ad (start, end) is a single target: a candidate "hits" the ad
/// if its midpoint is within `tolerance_sec` of the ad's midpoint.
pub fn evaluate(
    candidates: &[AdCandidate],
    truth: &[(f64, f64, String)],
    tolerance_sec: f64,
) -> EvaluationResult {
    let mut hits = 0usize;
    let mut matched_gt = std::collections::HashSet::new();
    let mut fa = 0usize;

    for c in candidates {
        let mid = c.midpoint_sec();
        let mut best: Option<(usize, f64)> = None;
        for (i, (s, e, _)) in truth.iter().enumerate() {
            let ad_mid = (s + e) / 2.0;
            let d = (mid - ad_mid).abs();
            if d <= tolerance_sec {
                match best {
                    None => best = Some((i, d)),
                    Some((_, bd)) if d < bd => best = Some((i, d)),
                    _ => {}
                }
            }
        }
        if let Some((i, _)) = best {
            if matched_gt.insert(i) {
                hits += 1;
            }
        } else {
            fa += 1;
        }
    }

    let total_gt = truth.len();
    let hit_rate = if total_gt > 0 {
        hits as f64 / total_gt as f64
    } else {
        0.0
    };
    let duration_sec = candidates
        .last()
        .map(|c| c.end_sec)
        .unwrap_or(0.0);
    let hours = duration_sec / 3600.0;
    let fa_per_hour = if hours > 0.0 {
        fa as f64 / hours
    } else {
        0.0
    };
    let precision = if candidates.len() > 0 {
        hits as f64 / candidates.len() as f64
    } else {
        0.0
    };
    let recall = if total_gt > 0 {
        hits as f64 / total_gt as f64
    } else {
        0.0
    };

    EvaluationResult {
        hits,
        total_gt,
        hit_rate,
        false_alarms: fa,
        fa_per_hour,
        precision,
        recall,
        total_candidates: candidates.len(),
        duration_sec: duration_sec.max(1.0),
    }
}
