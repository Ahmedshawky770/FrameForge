//! Weighted voting decision engine.
//!
//! Scores merged ad blocks based on the types and strengths of their
//! constituent signal events. Blocks exceeding the confidence threshold
//! are emitted as AdCandidate.

use crate::{
    AdBlock, AdCandidate, AdDetectorConfig, SignalType,
};

/// Score all ad blocks and return candidates above the confidence threshold.
pub fn score_blocks(
    blocks: &[AdBlock],
    config: &AdDetectorConfig,
) -> Vec<AdCandidate> {
    let mut candidates: Vec<AdCandidate> = Vec::new();

    for block in blocks {
        let confidence = compute_confidence(block, config);
        if confidence >= config.confidence_threshold {
            let signals: Vec<SignalType> = block
                .signal_events
                .iter()
                .map(|e| e.signal_type)
                .collect::<std::collections::HashSet<_>>()
                .into_iter()
                .collect();

            candidates.push(AdCandidate {
                start_sec: block.start_sec,
                end_sec: block.end_sec,
                confidence,
                signals,
            });
        }
    }

    candidates
}

/// Compute confidence score for a single ad block.
fn compute_confidence(block: &AdBlock, config: &AdDetectorConfig) -> f32 {
    // Aggregate max strength per signal type
    let mut max_strengths: std::collections::HashMap<SignalType, f32> =
        std::collections::HashMap::new();

    for event in &block.signal_events {
        let entry = max_strengths.entry(event.signal_type).or_insert(0.0);
        *entry = (*entry).max(event.strength);
    }

    let mut score: f32 = 0.0;

    if let Some(s) = max_strengths.get(&SignalType::Black) {
        score += s * config.weight_black;
    }
    if let Some(s) = max_strengths.get(&SignalType::SceneChange) {
        score += s * config.weight_scene;
    }
    if let Some(s) = max_strengths.get(&SignalType::AudioSilence) {
        score += s * config.weight_silence;
    }
    if let Some(s) = max_strengths.get(&SignalType::LoudnessJump) {
        score += s * config.weight_loudness;
    }
    if let Some(s) = max_strengths.get(&SignalType::AspectChange) {
        score += s * config.weight_aspect;
    }
    if let Some(s) = max_strengths.get(&SignalType::LogoChange) {
        score += s * config.weight_logo;
    }
    if let Some(s) = max_strengths.get(&SignalType::CcAbsence) {
        score += s * config.weight_cc;
    }

    // Fingerprint match bonus (set externally before scoring)
    if block.fingerprint_match {
        score += config.weight_fingerprint;
    }

    // Duration bonus: ads are typically 15-120 seconds
    let duration = block.end_sec - block.start_sec;
    let duration_factor = if duration >= 15.0 && duration <= 120.0 {
        1.0
    } else if duration < 15.0 {
        0.5
    } else {
        0.7
    };

    (score * duration_factor).clamp(0.0, 1.0)
}

/// Set fingerprint match flag on blocks that match known ad fingerprints.
pub fn apply_fingerprint_matches(
    blocks: &mut [AdBlock],
    matches: &[(f64, f64)], // (start_sec, end_sec) of known fingerprint matches
) {
    for block in blocks.iter_mut() {
        for (ms, me) in matches {
            if block.start_sec <= *me && block.end_sec >= *ms {
                block.fingerprint_match = true;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SignalEvent;

    fn make_block(start: f64, end: f64, events: Vec<SignalEvent>) -> AdBlock {
        AdBlock {
            start_sec: start,
            end_sec: end,
            signal_events: events,
            fingerprint_match: false,
        }
    }

    #[test]
    fn test_score_blocks_high_confidence() {
        let config = AdDetectorConfig {
            confidence_threshold: 0.50,
            ..Default::default()
        };
        let block = make_block(
            10.0,
            30.0,
            vec![
                SignalEvent {
                    signal_type: SignalType::LogoChange,
                    start_sec: 10.0,
                    end_sec: 10.1,
                    strength: 1.0,
                },
                SignalEvent {
                    signal_type: SignalType::Black,
                    start_sec: 10.0,
                    end_sec: 30.0,
                    strength: 1.0,
                },
            ],
        );
        let candidates = score_blocks(&[block], &config);
        assert!(!candidates.is_empty());
        assert!(candidates[0].confidence > 0.5);
    }

    #[test]
    fn test_score_blocks_low_confidence() {
        let config = AdDetectorConfig::default();
        let block = make_block(
            10.0,
            11.0,
            vec![SignalEvent {
                signal_type: SignalType::AspectChange,
                start_sec: 10.0,
                end_sec: 10.1,
                strength: 0.5,
            }],
        );
        let candidates = score_blocks(&[block], &config);
        // Weak signal alone should be below threshold
        assert!(candidates.is_empty() || candidates[0].confidence < 0.6);
    }
}
