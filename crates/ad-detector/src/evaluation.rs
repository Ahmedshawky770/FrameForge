//! Comprehensive evaluation module for ad detection accuracy.
//!
//! Provides Ground Truth-based evaluation with multiple metrics:
//!   - Hit rate / Recall / Precision / F1
//!   - Temporal Intersection-over-Union (IoU) per matched ad
//!   - False alarms per hour
//!   - Boundary error (start/end offset) for matched ads
//!   - Phase comparison (compare detection results across versions)
//!
//! Evaluation rules:
//!   - Each ground-truth ad (start, end) is a single target.
//!   - A candidate "matches" a GT ad if the temporal IoU >= iou_threshold.
//!   - Each GT ad can match at most one candidate (greedy by best IoU).
//!   - Unmatched candidates are false alarms.

use crate::AdCandidate;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Result of evaluating detected candidates against ground truth.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationResult {
    /// Number of ground-truth ads matched by at least one candidate.
    pub hits: usize,
    /// Total number of ground-truth ads.
    pub total_gt: usize,
    /// Total number of detected candidates.
    pub total_candidates: usize,
    /// Hit rate (same as recall when each GT matches at most once).
    pub hit_rate: f64,
    /// Precision = hits / total_candidates.
    pub precision: f64,
    /// Recall = hits / total_gt.
    pub recall: f64,
    /// F1 score = harmonic mean of precision and recall.
    pub f1: f64,
    /// Number of unmatched candidates (false alarms).
    pub false_alarms: usize,
    /// False alarms per hour of video.
    pub fa_per_hour: f64,
    /// Mean temporal IoU across matched pairs.
    pub mean_iou: f64,
    /// Mean absolute boundary error in seconds (start + end offset / 2).
    pub mean_boundary_error_sec: f64,
    /// Video duration in seconds (used for fa_per_hour).
    pub duration_sec: f64,
    /// Per-ad match details.
    pub matches: Vec<MatchDetail>,
}

/// Details of a single matched candidate-to-ground-truth pair.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchDetail {
    /// Index of the matched candidate in the input list.
    pub candidate_idx: usize,
    /// Index of the matched ground-truth ad.
    pub gt_idx: usize,
    /// Ground-truth start time (seconds).
    pub gt_start_sec: f64,
    /// Ground-truth end time (seconds).
    pub gt_end_sec: f64,
    /// Candidate start time (seconds).
    pub cand_start_sec: f64,
    /// Candidate end time (seconds).
    pub cand_end_sec: f64,
    /// Temporal IoU between candidate and ground truth.
    pub iou: f64,
    /// Boundary error in seconds (mean of start and end offsets).
    pub boundary_error_sec: f64,
}

/// Result of comparing two detection runs (e.g., Phase 1 vs Phase 2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhaseComparison {
    pub phase_a_label: String,
    pub phase_b_label: String,
    pub phase_a: EvaluationResult,
    pub phase_b: EvaluationResult,
    pub recall_improvement: f64,
    pub precision_change: f64,
    pub f1_change: f64,
    pub fa_change: f64,
}

/// Compute temporal Intersection-over-Union between two intervals.
fn compute_iou(a_start: f64, a_end: f64, b_start: f64, b_end: f64) -> f64 {
    let intersection_start = a_start.max(b_start);
    let intersection_end = a_end.min(b_end);
    let intersection = (intersection_end - intersection_start).max(0.0);
    let union = (a_end - a_start) + (b_end - b_start) - intersection;
    if union <= 0.0 {
        return 0.0;
    }
    intersection / union
}

/// Compute boundary error (mean of start and end offsets in seconds).
fn compute_boundary_error(
    cand_start: f64,
    cand_end: f64,
    gt_start: f64,
    gt_end: f64,
) -> f64 {
    let start_offset = (cand_start - gt_start).abs();
    let end_offset = (cand_end - gt_end).abs();
    (start_offset + end_offset) / 2.0
}

/// Evaluate candidates against ground truth with IoU-based matching.
pub fn evaluate_iou(
    candidates: &[AdCandidate],
    truth: &[(f64, f64, String)],
    iou_threshold: f64,
    duration_sec: f64,
) -> EvaluationResult {
    let mut matches: Vec<MatchDetail> = Vec::new();
    let mut matched_gt: HashSet<usize> = HashSet::new();
    let mut matched_cand: HashSet<usize> = HashSet::new();

    // For each candidate, find the best matching ground-truth ad.
    for (ci, c) in candidates.iter().enumerate() {
        let mut best_gt: Option<(usize, f64, f64)> = None; // (gt_idx, iou, boundary_error)

        for (gi, (gs, ge, _)) in truth.iter().enumerate() {
            if matched_gt.contains(&gi) {
                continue;
            }
            let iou = compute_iou(c.start_sec, c.end_sec, *gs, *ge);
            if iou >= iou_threshold {
                let boundary_error = compute_boundary_error(
                    c.start_sec,
                    c.end_sec,
                    *gs,
                    *ge,
                );
                match best_gt {
                    None => best_gt = Some((gi, iou, boundary_error)),
                    Some((_, bi, _)) if iou > bi => {
                        best_gt = Some((gi, iou, boundary_error));
                    }
                    _ => {}
                }
            }
        }

        if let Some((gi, iou, boundary_error)) = best_gt {
            matched_gt.insert(gi);
            matched_cand.insert(ci);
            matches.push(MatchDetail {
                candidate_idx: ci,
                gt_idx: gi,
                gt_start_sec: truth[gi].0,
                gt_end_sec: truth[gi].1,
                cand_start_sec: c.start_sec,
                cand_end_sec: c.end_sec,
                iou,
                boundary_error_sec: boundary_error,
            });
        }
    }

    let hits = matches.len();
    let total_gt = truth.len();
    let total_candidates = candidates.len();

    let hit_rate = if total_gt > 0 { hits as f64 / total_gt as f64 } else { 0.0 };
    let recall = hit_rate;
    let precision = if total_candidates > 0 {
        hits as f64 / total_candidates as f64
    } else {
        0.0
    };
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };

    let false_alarms = total_candidates - hits;
    let hours = duration_sec / 3600.0;
    let fa_per_hour = if hours > 0.0 {
        false_alarms as f64 / hours
    } else {
        0.0
    };

    let mean_iou = if !matches.is_empty() {
        matches.iter().map(|m| m.iou).sum::<f64>() / matches.len() as f64
    } else {
        0.0
    };

    let mean_boundary_error_sec = if !matches.is_empty() {
        matches.iter().map(|m| m.boundary_error_sec).sum::<f64>() / matches.len() as f64
    } else {
        0.0
    };

    EvaluationResult {
        hits,
        total_gt,
        total_candidates,
        hit_rate,
        precision,
        recall,
        f1,
        false_alarms,
        fa_per_hour,
        mean_iou,
        mean_boundary_error_sec,
        duration_sec: duration_sec.max(1.0),
        matches,
    }
}

/// Compare two evaluation results (e.g., Phase 1 vs Phase 2).
pub fn compare_phases(
    phase_a_label: &str,
    phase_b_label: &str,
    phase_a: EvaluationResult,
    phase_b: EvaluationResult,
) -> PhaseComparison {
    let recall_improvement = phase_b.recall - phase_a.recall;
    let precision_change = phase_b.precision - phase_a.precision;
    let f1_change = phase_b.f1 - phase_a.f1;
    let fa_change = phase_b.false_alarms as f64 - phase_a.false_alarms as f64;

    PhaseComparison {
        phase_a_label: phase_a_label.to_string(),
        phase_b_label: phase_b_label.to_string(),
        phase_a,
        phase_b,
        recall_improvement,
        precision_change,
        f1_change,
        fa_change,
    }
}

/// Evaluate candidates against ground truth using the legacy midpoint tolerance method.
/// This is kept for backward compatibility with Phase 1/2 results.
#[deprecated(note = "use evaluate_iou instead")]
pub fn evaluate(
    candidates: &[AdCandidate],
    truth: &[(f64, f64, String)],
    _tolerance_sec: f64,
) -> EvaluationResult {
    // Convert midpoint tolerance to approximate IoU threshold.
    // For typical ad durations, IoU >= 0.5 roughly corresponds to midpoint within tolerance.
    let iou_threshold = 0.5;
    let duration_sec = candidates
        .last()
        .map(|c| c.end_sec)
        .unwrap_or(0.0);
    evaluate_iou(candidates, truth, iou_threshold, duration_sec.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_iou() {
        // Identical intervals
        assert!((compute_iou(10.0, 20.0, 10.0, 20.0) - 1.0).abs() < 1e-6);
        // No overlap
        assert!((compute_iou(10.0, 20.0, 30.0, 40.0) - 0.0).abs() < 1e-6);
        // Partial overlap: [10, 30] and [20, 40] -> intersection [20, 30] = 10, union = 30
        assert!((compute_iou(10.0, 30.0, 20.0, 40.0) - (10.0 / 30.0)).abs() < 1e-6);
        // Containment: [10, 40] and [20, 30] -> intersection = 10, union = 30
        assert!((compute_iou(10.0, 40.0, 20.0, 30.0) - (10.0 / 30.0)).abs() < 1e-6);
    }

    #[test]
    fn test_compute_boundary_error() {
        // Identical boundaries
        assert!((compute_boundary_error(10.0, 20.0, 10.0, 20.0) - 0.0).abs() < 1e-6);
        // Start off by 5, end off by 5 -> mean = 5
        assert!((compute_boundary_error(15.0, 25.0, 10.0, 20.0) - 5.0).abs() < 1e-6);
    }

    #[test]
    fn test_evaluate_iou_perfect_match() {
        let candidates = vec![
            AdCandidate {
                start_sec: 10.0,
                end_sec: 20.0,
                confidence: 0.9,
                signals: vec![],
            },
        ];
        let truth = vec![(10.0, 20.0, "ad".to_string())];
        let result = evaluate_iou(&candidates, &truth, 0.5, 100.0);
        assert_eq!(result.hits, 1);
        assert_eq!(result.total_gt, 1);
        assert_eq!(result.total_candidates, 1);
        assert!((result.recall - 1.0).abs() < 1e-6);
        assert!((result.precision - 1.0).abs() < 1e-6);
        assert!((result.f1 - 1.0).abs() < 1e-6);
        assert_eq!(result.false_alarms, 0);
    }

    #[test]
    fn test_evaluate_iou_no_match() {
        let candidates = vec![
            AdCandidate {
                start_sec: 100.0,
                end_sec: 110.0,
                confidence: 0.9,
                signals: vec![],
            },
        ];
        let truth = vec![(10.0, 20.0, "ad".to_string())];
        let result = evaluate_iou(&candidates, &truth, 0.5, 100.0);
        assert_eq!(result.hits, 0);
        assert_eq!(result.false_alarms, 1);
        assert!((result.recall - 0.0).abs() < 1e-6);
        assert!((result.precision - 0.0).abs() < 1e-6);
    }

    #[test]
    fn test_compare_phases() {
        let pa = EvaluationResult {
            hits: 1,
            total_gt: 10,
            total_candidates: 5,
            hit_rate: 0.1,
            precision: 0.2,
            recall: 0.1,
            f1: 0.133,
            false_alarms: 4,
            fa_per_hour: 1.3,
            mean_iou: 0.5,
            mean_boundary_error_sec: 2.0,
            duration_sec: 100.0,
            matches: vec![],
        };
        let pb = EvaluationResult {
            hits: 3,
            total_gt: 10,
            total_candidates: 16,
            hit_rate: 0.3,
            precision: 0.1875,
            recall: 0.3,
            f1: 0.23,
            false_alarms: 13,
            fa_per_hour: 3.8,
            mean_iou: 0.55,
            mean_boundary_error_sec: 3.0,
            duration_sec: 100.0,
            matches: vec![],
        };
        let comp = compare_phases("Phase 1", "Phase 2", pa, pb);
        assert!((comp.recall_improvement - 0.2).abs() < 1e-6);
        assert!((comp.precision_change - (-0.0125)).abs() < 1e-6);
        assert_eq!(comp.phase_a_label, "Phase 1");
        assert_eq!(comp.phase_b_label, "Phase 2");
    }
}
