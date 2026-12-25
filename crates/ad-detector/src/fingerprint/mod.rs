//! Ad fingerprinting module.
//!
//! Extracts perceptual hashes from video and audio segments, stores them in
//! a SQLite database, and matches unknown segments against known ads.
//!
//! Phase 3: Real perceptual hashing — video dHash on sampled keyframes and
//! audio chroma fingerprinting. Replaces the placeholder all-zeros hashes.

pub mod audio_hash;
pub mod db;
pub mod video_hash;

use crate::{AdDetectorConfig, AdDetectorError};
use std::path::Path;

/// Extracted fingerprint from a media segment.
#[derive(Debug, Clone)]
pub struct SegmentFingerprint {
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub video_hash: String, // hex-encoded dHash (64 bits = 16 hex chars)
    pub audio_hash: String, // hex-encoded chroma fingerprint (64 bits = 16 hex chars)
}

/// Extract a fingerprint from a media segment using real perceptual hashing.
///
/// Samples keyframes and audio windows across [start_sec, end_sec] to build
/// a compact fingerprint that can be matched against known advertisements.
pub fn extract_segment_fingerprint(
    path: &Path,
    video_stream_idx: usize,
    audio_stream_idx: Option<usize>,
    start_sec: f64,
    end_sec: f64,
    config: &AdDetectorConfig,
) -> Result<SegmentFingerprint, AdDetectorError> {
    let video_hash =
        video_hash::extract_video_hash(path, video_stream_idx, start_sec, end_sec, config)?;

    let audio_hash = if let Some(audio_idx) = audio_stream_idx {
        audio_hash::extract_audio_hash(path, audio_idx, start_sec, end_sec, config)?
    } else {
        "0".repeat(16)
    };

    Ok(SegmentFingerprint {
        start_sec,
        end_sec,
        duration_sec: end_sec - start_sec,
        video_hash,
        audio_hash,
    })
}

/// Compute similarity between two segment fingerprints (0.0 ..= 1.0).
pub fn fingerprint_similarity(a: &SegmentFingerprint, b: &SegmentFingerprint) -> f32 {
    let video_sim = hamming_similarity(&a.video_hash, &b.video_hash);
    let audio_sim = hamming_similarity(&a.audio_hash, &b.audio_hash);
    (video_sim * 0.6 + audio_sim * 0.4).clamp(0.0, 1.0)
}

fn hamming_similarity(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let dist = crate::fingerprint::db::hamming_distance_hex(a, b);
    let max_bits = (a.len().min(b.len()) * 4) as f32;
    if max_bits == 0.0 {
        return 0.0;
    }
    1.0 - (dist as f32 / max_bits)
}
