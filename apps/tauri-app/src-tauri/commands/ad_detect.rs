use frameforge_ad_detector::{
    detect_ads as ad_detector_run,
    fingerprint::db::{
        confirm_fingerprint, delete_fingerprint, get_fingerprints, insert_fingerprint, open_db,
        AdFingerprint,
    },
    AdDetectorConfig,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{command, AppHandle, Emitter};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdDetectConfig {
    pub min_ad_duration_sec: f64,
    pub max_ad_duration_sec: f64,
    pub confidence_threshold: f32,
    pub black_threshold: u8,
    pub min_black_run_sec: f64,
    pub scene_change_threshold: f64,
    pub silence_rms_threshold: f64,
    pub loudness_jump_threshold: f64,
    pub logo_change_threshold: u32,
    pub weight_black: f32,
    pub weight_scene: f32,
    pub weight_silence: f32,
    pub weight_loudness: f32,
    pub weight_aspect: f32,
    pub weight_logo: f32,
    pub weight_cc: f32,
    pub weight_fingerprint: f32,
    /// Optional path to ad fingerprint SQLite database
    pub fingerprint_db_path: Option<String>,
    /// Run fingerprint matching during detection (disabled by default for speed).
    pub enable_fingerprint: bool,
}

impl Default for AdDetectConfig {
    fn default() -> Self {
        Self {
            min_ad_duration_sec: 15.0,
            max_ad_duration_sec: 600.0,
            confidence_threshold: 0.60,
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

/// Detect ad breaks in a media file.
#[command]
pub async fn detect_ads(
    app: AppHandle,
    source_path: String,
    config: AdDetectConfig,
) -> Result<AdDetectionResult, String> {
    if source_path.is_empty() {
        return Err("source_path is empty".into());
    }
    if source_path.starts_with('-') {
        return Err("source_path cannot start with '-'".into());
    }

    let source_path_clone = source_path.clone();
    let config_owned = config;
    let app_handle = app.clone();

    let result: Result<AdDetectionResult, String> =
        tokio::task::spawn_blocking(move || -> Result<AdDetectionResult, String> {
            let path = Path::new(&source_path_clone);

            let config = AdDetectorConfig {
                min_ad_duration_sec: config_owned.min_ad_duration_sec,
                max_ad_duration_sec: config_owned.max_ad_duration_sec,
                confidence_threshold: config_owned.confidence_threshold,
                merge_gap_sec: 2.0,
                black_threshold: config_owned.black_threshold,
                min_black_run_sec: config_owned.min_black_run_sec,
                scene_change_threshold: config_owned.scene_change_threshold,
                silence_rms_threshold: config_owned.silence_rms_threshold,
                loudness_jump_threshold: config_owned.loudness_jump_threshold,
                logo_change_threshold: config_owned.logo_change_threshold,
                weight_black: config_owned.weight_black,
                weight_scene: config_owned.weight_scene,
                weight_silence: config_owned.weight_silence,
                weight_loudness: config_owned.weight_loudness,
                weight_aspect: config_owned.weight_aspect,
                weight_logo: config_owned.weight_logo,
                weight_cc: config_owned.weight_cc,
                weight_fingerprint: config_owned.weight_fingerprint,
                fingerprint_db_path: None, // fingerprint disabled during initial detection
                enable_fingerprint: false, // only enabled on explicit user confirmation
            };

            // Probe the file first
            let probed =
                frameforge_media_probe::probe(path).map_err(|e| format!("probe failed: {e}"))?;

            let video_stream = probed
                .streams
                .iter()
                .find(|s| s.kind == frameforge_media_probe::StreamKind::Video)
                .ok_or("no video stream found")?;

            let audio_stream = probed
                .streams
                .iter()
                .find(|s| s.kind == frameforge_media_probe::StreamKind::Audio);

            let video_codec = video_stream.codec.clone();
            let audio_codec = audio_stream
                .map(|s| s.codec.clone())
                .unwrap_or_else(|| "none".to_string());
            let duration_sec = probed.format.duration_sec.unwrap_or(0.0);

            // Run ad detection with progress reporting
            let candidates = ad_detector_run(
                path,
                &config,
                Some(&|pct| {
                    let _ = app_handle
                        .emit("ad-detect-progress", serde_json::json!({ "progress": pct }));
                }),
            )
            .map_err(|e| format!("ad detection failed: {e}"))?;

            // Convert candidates
            let candidates: Vec<AdCandidate> = candidates
                .into_iter()
                .map(|c| AdCandidate {
                    start_sec: c.start_sec,
                    end_sec: c.end_sec,
                    confidence: c.confidence,
                    signals: c.signals.into_iter().map(|s| format!("{:?}", s)).collect(),
                })
                .collect();

            Ok(AdDetectionResult {
                candidates,
                duration_sec,
                video_codec,
                audio_codec,
            })
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?;

    Ok(result?)
}

/// Input for adding a new ad fingerprint (called after user confirms an ad).
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintAddInput {
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    /// Optional source path — if provided, real perceptual hashes are extracted.
    /// If omitted, the provided video_hash/audio_hash are used as-is.
    pub source_path: Option<String>,
    pub video_hash: String,
    pub audio_hash: String,
    pub channel_id: Option<String>,
    pub program_id: Option<String>,
    pub confidence: f32,
    pub db_path: String,
}

/// Result of adding a fingerprint.
#[derive(Debug, Deserialize, Serialize)]
pub struct FingerprintAddResult {
    pub id: i64,
    pub success: bool,
    pub video_hash: String,
    pub audio_hash: String,
}

/// Input for getting all fingerprints for a channel/program.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintGetAllInput {
    pub channel_id: Option<String>,
    pub program_id: Option<String>,
    pub db_path: String,
}

/// Input for deleting a fingerprint.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintDeleteInput {
    pub id: i64,
    pub db_path: String,
}

/// Input for confirming a fingerprint (marking as user-confirmed).
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintConfirmInput {
    pub id: i64,
    pub db_path: String,
}

/// Add a new confirmed ad fingerprint to the database.
#[command]
pub async fn fingerprint_add(input: FingerprintAddInput) -> Result<FingerprintAddResult, String> {
    let conn =
        open_db(Path::new(&input.db_path)).map_err(|e| format!("open fingerprint DB: {e}"))?;

    // Extract real perceptual hashes if source_path is provided.
    let (video_hash, audio_hash) = if let Some(source_path) = input.source_path {
        let path = Path::new(&source_path);
        let probed =
            frameforge_media_probe::probe(path).map_err(|e| format!("probe failed: {e}"))?;
        let video_stream = probed
            .streams
            .iter()
            .find(|s| s.kind == frameforge_media_probe::StreamKind::Video)
            .ok_or("no video stream found")?;
        let audio_stream = probed
            .streams
            .iter()
            .find(|s| s.kind == frameforge_media_probe::StreamKind::Audio);

        use frameforge_ad_detector::AdDetectorConfig;
        let config = AdDetectorConfig::default();

        let video_hash = frameforge_ad_detector::fingerprint::video_hash::extract_video_hash(
            path,
            video_stream.index as usize,
            input.start_sec,
            input.end_sec,
            &config,
        )
        .map_err(|e| format!("video hash: {e}"))?;

        let audio_hash = if let Some(audio_stream) = audio_stream {
            frameforge_ad_detector::fingerprint::audio_hash::extract_audio_hash(
                path,
                audio_stream.index as usize,
                input.start_sec,
                input.end_sec,
                &config,
            )
            .map_err(|e| format!("audio hash: {e}"))?
        } else {
            "0".repeat(16)
        };

        (video_hash, audio_hash)
    } else {
        (input.video_hash, input.audio_hash)
    };

    let fp = AdFingerprint {
        id: None,
        start_sec: input.start_sec,
        end_sec: input.end_sec,
        duration_sec: input.duration_sec,
        video_hash: video_hash.clone(),
        audio_hash: audio_hash.clone(),
        channel_id: input.channel_id,
        program_id: input.program_id,
        confidence: input.confidence,
        confirmed_by_user: true,
        created_at: None,
    };

    let id = insert_fingerprint(&conn, &fp).map_err(|e| format!("insert fingerprint: {e}"))?;

    Ok(FingerprintAddResult {
        id,
        success: true,
        video_hash,
        audio_hash,
    })
}

/// Get all fingerprints for a channel/program.
#[command]
pub async fn fingerprint_get_all(
    input: FingerprintGetAllInput,
) -> Result<Vec<AdFingerprint>, String> {
    let conn =
        open_db(Path::new(&input.db_path)).map_err(|e| format!("open fingerprint DB: {e}"))?;

    get_fingerprints(
        &conn,
        input.channel_id.as_deref(),
        input.program_id.as_deref(),
    )
    .map_err(|e| format!("get fingerprints: {e}"))
}

/// Delete a fingerprint by ID.
#[command]
pub async fn fingerprint_delete(input: FingerprintDeleteInput) -> Result<bool, String> {
    let conn =
        open_db(Path::new(&input.db_path)).map_err(|e| format!("open fingerprint DB: {e}"))?;

    delete_fingerprint(&conn, input.id).map_err(|e| format!("delete fingerprint: {e}"))?;
    Ok(true)
}

/// Mark a fingerprint as user-confirmed.
#[command]
pub async fn fingerprint_confirm(input: FingerprintConfirmInput) -> Result<bool, String> {
    let conn =
        open_db(Path::new(&input.db_path)).map_err(|e| format!("open fingerprint DB: {e}"))?;

    confirm_fingerprint(&conn, input.id).map_err(|e| format!("confirm fingerprint: {e}"))?;
    Ok(true)
}

/// Input for exporting detected candidates.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdExportInput {
    pub candidates: Vec<AdCandidateInput>,
    pub format: String, // ranges-json, edl, chapters, csv, json
    pub output_path: String,
}

/// Input candidate for export (from frontend).
#[derive(Debug, Deserialize, Serialize)]
pub struct AdCandidateInput {
    pub start_sec: f64,
    pub end_sec: f64,
    pub confidence: f32,
    pub signals: Vec<String>,
}

/// Result of export operation.
#[derive(Debug, Deserialize, Serialize)]
pub struct AdExportResult {
    pub success: bool,
    pub output_path: String,
    pub count: usize,
}

/// Export detected candidates to a file in the specified format.
#[command]
pub async fn ad_detect_export(input: AdExportInput) -> Result<AdExportResult, String> {
    use frameforge_ad_detector::{
        edl::{export_candidates, ExportFormat},
        AdCandidate,
    };

    let format = match input.format.to_lowercase().as_str() {
        "edl" => ExportFormat::Edl,
        "chapters" => ExportFormat::Chapters,
        "csv" => ExportFormat::Csv,
        "json" => ExportFormat::Json,
        _ => ExportFormat::RangesJson,
    };

    let candidates: Vec<AdCandidate> = input
        .candidates
        .iter()
        .map(|c| AdCandidate {
            start_sec: c.start_sec,
            end_sec: c.end_sec,
            confidence: c.confidence,
            signals: c
                .signals
                .iter()
                .map(|s| frameforge_ad_detector::signal_type_from_str(s))
                .collect(),
        })
        .collect();

    let content = export_candidates(&candidates, format);

    std::fs::write(&input.output_path, &content).map_err(|e| format!("write export: {e}"))?;

    Ok(AdExportResult {
        success: true,
        output_path: input.output_path,
        count: candidates.len(),
    })
}

/// Input for evaluation against ground truth.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdEvaluateInput {
    pub candidates: Vec<AdCandidateInput>,
    pub truth_path: String,
    pub iou_threshold: f64,
    pub duration_sec: f64,
}

/// Result of evaluation.
#[derive(Debug, Deserialize, Serialize)]
pub struct AdEvaluateResult {
    pub hits: usize,
    pub total_gt: usize,
    pub total_candidates: usize,
    pub hit_rate: f64,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
    pub false_alarms: usize,
    pub fa_per_hour: f64,
    pub mean_iou: f64,
    pub mean_boundary_error_sec: f64,
}

/// Evaluate detected candidates against ground truth file.
#[command]
pub async fn ad_detect_evaluate(input: AdEvaluateInput) -> Result<AdEvaluateResult, String> {
    use frameforge_ad_detector::{
        evaluation::evaluate_iou, load_truth as eval_load_truth, AdCandidate,
    };

    let truth =
        eval_load_truth(Path::new(&input.truth_path)).map_err(|e| format!("load truth: {e}"))?;

    let candidates: Vec<AdCandidate> = input
        .candidates
        .iter()
        .map(|c| AdCandidate {
            start_sec: c.start_sec,
            end_sec: c.end_sec,
            confidence: c.confidence,
            signals: c
                .signals
                .iter()
                .map(|s| frameforge_ad_detector::signal_type_from_str(s))
                .collect(),
        })
        .collect();

    let eval = evaluate_iou(&candidates, &truth, input.iou_threshold, input.duration_sec);

    Ok(AdEvaluateResult {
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
    })
}

/// Input for loading ground truth file.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdLoadTruthInput {
    pub truth_path: String,
}

/// Result of loading ground truth.
#[derive(Debug, Deserialize, Serialize)]
pub struct AdLoadTruthResult {
    pub total_ads: usize,
    pub ads: Vec<[f64; 2]>, // [start, end]
}

/// Load ground truth from a text file.
#[command]
pub async fn ad_detect_load_truth(input: AdLoadTruthInput) -> Result<AdLoadTruthResult, String> {
    use frameforge_ad_detector::load_truth;

    let truth = load_truth(Path::new(&input.truth_path)).map_err(|e| format!("load truth: {e}"))?;

    let ads: Vec<[f64; 2]> = truth.iter().map(|(s, e, _)| [*s, *e]).collect();

    Ok(AdLoadTruthResult {
        total_ads: truth.len(),
        ads,
    })
}
