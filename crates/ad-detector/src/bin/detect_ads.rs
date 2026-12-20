//! CLI command: detect-ads <input> [--output ranges.json] [--truth truth.txt]
//!
//! Supports comprehensive evaluation (IoU-based), multi-format export (EDL,
//! chapters, ranges.json, CSV, JSON), and phase comparison.

use clap::Parser;
use frameforge_ad_detector::{
    detect_ads, edl::{export_candidates, ExportFormat}, evaluation::compare_phases,
    load_truth, AdCandidate, AdDetectorConfig,
};
use frameforge_ad_detector::evaluation::{evaluate_iou, EvaluationResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "detect-ads", about = "Detect TV ad breaks in a media file")]
struct Args {
    /// Input media file
    #[arg(value_name = "INPUT")]
    input: PathBuf,

    /// Output file for detected candidates
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,

    /// Export format (ranges-json, edl, chapters, csv, json)
    #[arg(long, default_value = "ranges-json")]
    format: String,

    /// Ground truth file for evaluation
    #[arg(long, value_name = "FILE")]
    truth: Option<PathBuf>,

    /// IoU threshold for matching (0.0-1.0)
    #[arg(long, default_value = "0.5")]
    iou_threshold: f64,

    /// Path to ad fingerprint SQLite database (optional)
    #[arg(long, value_name = "FILE")]
    fingerprint_db: Option<PathBuf>,

    /// Second ground truth file for phase comparison
    #[arg(long, value_name = "FILE")]
    truth_b: Option<PathBuf>,

    /// Label for phase A in comparison
    #[arg(long, default_value = "Phase A")]
    phase_a_label: String,

    /// Label for phase B in comparison
    #[arg(long, default_value = "Phase B")]
    phase_b_label: String,

    /// Minimum ad duration (seconds)
    #[arg(long, default_value = "15")]
    min_duration: f64,

    /// Maximum ad duration (seconds)
    #[arg(long, default_value = "600")]
    max_duration: f64,

    /// Confidence threshold (0.0-1.0)
    #[arg(long, default_value = "0.60")]
    confidence_threshold: f32,

    /// Black frame threshold (0-255)
    #[arg(long, default_value = "22")]
    black_threshold: u8,

    /// Minimum black run duration (seconds)
    #[arg(long, default_value = "0.5")]
    min_black_run: f64,

    /// Scene change threshold
    #[arg(long, default_value = "35")]
    scene_threshold: f64,

    /// Silence RMS threshold (0.0-1.0)
    #[arg(long, default_value = "0.018")]
    silence_threshold: f64,

    /// Loudness jump threshold
    #[arg(long, default_value = "0.05")]
    loudness_threshold: f64,

    /// Logo hamming distance change threshold
    #[arg(long, default_value = "25")]
    logo_threshold: u32,

    /// Weight for black signal
    #[arg(long, default_value = "0.20")]
    weight_black: f32,

    /// Weight for scene change signal
    #[arg(long, default_value = "0.15")]
    weight_scene: f32,

    /// Weight for silence signal
    #[arg(long, default_value = "0.20")]
    weight_silence: f32,

    /// Weight for loudness jump signal
    #[arg(long, default_value = "0.20")]
    weight_loudness: f32,

    /// Weight for aspect change signal
    #[arg(long, default_value = "0.05")]
    weight_aspect: f32,

    /// Weight for logo change signal
    #[arg(long, default_value = "0.35")]
    weight_logo: f32,

    /// Weight for CC absence signal
    #[arg(long, default_value = "0.10")]
    weight_cc: f32,

    /// Weight for fingerprint match
    #[arg(long, default_value = "0.40")]
    weight_fingerprint: f32,
}

#[derive(Debug, Serialize)]
struct EvalOutput {
    hits: usize,
    total_gt: usize,
    total_candidates: usize,
    hit_rate: f64,
    precision: f64,
    recall: f64,
    f1: f64,
    false_alarms: usize,
    fa_per_hour: f64,
    mean_iou: f64,
    mean_boundary_error_sec: f64,
    duration_sec: f64,
}

fn parse_export_format(s: &str) -> ExportFormat {
    match s.to_lowercase().as_str() {
        "edl" => ExportFormat::Edl,
        "chapters" => ExportFormat::Chapters,
        "csv" => ExportFormat::Csv,
        "json" => ExportFormat::Json,
        _ => ExportFormat::RangesJson,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    let config = AdDetectorConfig {
        min_ad_duration_sec: args.min_duration,
        max_ad_duration_sec: args.max_duration,
        confidence_threshold: args.confidence_threshold,
        merge_gap_sec: 2.0,
        black_threshold: args.black_threshold,
        min_black_run_sec: args.min_black_run,
        scene_change_threshold: args.scene_threshold,
        silence_rms_threshold: args.silence_threshold,
        loudness_jump_threshold: args.loudness_threshold,
        logo_change_threshold: args.logo_threshold,
        weight_black: args.weight_black,
        weight_scene: args.weight_scene,
        weight_silence: args.weight_silence,
        weight_loudness: args.weight_loudness,
        weight_aspect: args.weight_aspect,
        weight_logo: args.weight_logo,
        weight_cc: args.weight_cc,
        weight_fingerprint: args.weight_fingerprint,
        fingerprint_db_path: args.fingerprint_db.map(PathBuf::from),
        enable_fingerprint: false,
    };

    println!("Scanning {}...", args.input.display());
    let candidates = frameforge_ad_detector::detect_ads(&args.input, &config, None)?;

    let duration_sec = candidates
        .iter()
        .last()
        .map(|c| c.end_sec)
        .unwrap_or(0.0);

    // Evaluation against ground truth A
    let eval_a: Option<EvaluationResult> = if let Some(truth_path) = &args.truth {
        let truth = load_truth(truth_path)?;
        Some(evaluate_iou(
            &candidates,
            &truth,
            args.iou_threshold,
            duration_sec,
        ))
    } else {
        None
    };

    if let Some(ref eval) = eval_a {
        let truth_label = args.truth.as_deref().map_or("".to_string(), |p| p.to_string_lossy().to_string());
        println!("\nEvaluation against ground truth A ({}):", truth_label);
        println!(
            "  Hits: {}/{} (hit rate: {:.2}%)",
            eval.hits, eval.total_gt, eval.hit_rate * 100.0
        );
        println!(
            "  Precision: {:.2}%  Recall: {:.2}%  F1: {:.2}%",
            eval.precision * 100.0,
            eval.recall * 100.0,
            eval.f1 * 100.0
        );
        println!(
            "  False alarms: {} ({:.1}/hour)",
            eval.false_alarms, eval.fa_per_hour
        );
        println!(
            "  Mean IoU: {:.3}  Mean boundary error: {:.2}s",
            eval.mean_iou, eval.mean_boundary_error_sec
        );
    }

    // Phase comparison if both ground truths provided
    if let (Some(truth_a_path), Some(truth_b_path)) = (&args.truth, &args.truth_b) {
        let truth_a = load_truth(truth_a_path)?;
        let truth_b = load_truth(truth_b_path)?;

        let eval_b = evaluate_iou(&candidates, &truth_b, args.iou_threshold, duration_sec);

        if let Some(eval_a) = eval_a.clone() {
            let comp = compare_phases(
                &args.phase_a_label,
                &args.phase_b_label,
                eval_a,
                eval_b,
            );
            println!("\nPhase Comparison ({} vs {}):", comp.phase_a_label, comp.phase_b_label);
            println!(
                "  Recall change: {:+.2}%",
                comp.recall_improvement * 100.0
            );
            println!(
                "  Precision change: {:+.2}%",
                comp.precision_change * 100.0
            );
            println!(
                "  F1 change: {:+.2}%",
                comp.f1_change * 100.0
            );
            println!(
                "  False alarms change: {:+.1}",
                comp.fa_change
            );
        }
    }

    println!("\nFound {} ad candidates:", candidates.len());
    for (i, c) in candidates.iter().enumerate() {
        println!(
            "  {}: {:.2}s - {:.2}s (dur: {:.1}s, conf: {:.2}, signals: {:?})",
            i + 1,
            c.start_sec,
            c.end_sec,
            c.duration_sec(),
            c.confidence,
            c.signals
        );
    }

    // Export output
    if let Some(output_path) = &args.output {
        let format = parse_export_format(&args.format);
        let content = export_candidates(&candidates, format);
        std::fs::write(output_path, &content)?;
        println!("\nSaved {} export to {}", args.format, output_path.display());

        // Also save evaluation results if ground truth provided
        if let Some(eval) = eval_a.clone() {
            let eval_path = output_path.with_extension("eval.json");
            let eval_output = EvalOutput {
                hits: eval.hits,
                total_gt: eval.total_gt,
                total_candidates: eval.total_candidates,
                hit_rate: eval.hit_rate,
                precision: eval.precision,
                recall: eval.recall,
                f1: eval.f1,
                false_alarms: eval.false_alarms,
                fa_per_hour: eval.fa_per_hour,
                mean_iou: eval.mean_iou,
                mean_boundary_error_sec: eval.mean_boundary_error_sec,
                duration_sec: eval.duration_sec,
            };
            let eval_json = serde_json::to_string_pretty(&eval_output)?;
            std::fs::write(&eval_path, eval_json)?;
            println!("Saved evaluation to {}", eval_path.display());
        }
    }

    Ok(())
}
