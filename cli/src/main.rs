//! Headless CLI: probe, build-index, diagnose-hw, export smoke.

use clap::{Parser, Subcommand};
use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, FrameForgeError, Segment, SourceId,
    TimeRange, Timebase, Timestamp, Track, TrackKind,
};
use frameforge_edit_engine::{plan_export, validate_edl};
use frameforge_export_engine::{
    disk_space_free, ExportExecutor, ReencodeExecutor, SmartRenderExecutor, StreamCopyExecutor,
};
use frameforge_hw_diagnostics::probe_hw;
use serde_json::{from_str, to_string_pretty};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "frameforge-cli", about = "FrameForge headless tool")]
struct Cli {
    #[command(subcommand)]
    cmd: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Probe a media file and print stream/format info.
    Probe { path: PathBuf },
    /// Build a keyframe index for a media file.
    BuildIndex { path: PathBuf },
    /// Print hardware diagnostics.
    DiagnoseHw,
    /// Validate an EDL JSON file.
    ValidateEdl { path: PathBuf },
    /// Save an EDL to a JSON file.
    SaveEdl {
        /// Input media file path
        #[arg(long)]
        input: PathBuf,
        /// Output EDL JSON file path
        #[arg(long)]
        output: PathBuf,
        /// Segments as start,end seconds pairs (e.g. "0,5 10,15")
        #[arg(long)]
        segments: String,
    },
    /// Load an EDL JSON file and print summary.
    LoadEdl { path: PathBuf },
    /// Check free disk space at a path.
    DiskSpace { path: PathBuf },
    /// Export (stream-copy) segments from an input file to an output file.
    /// --clips specifies input file path; --segments specifies start,end pairs in seconds.
    Export {
        /// Input media file path
        #[arg(long)]
        input: PathBuf,
        /// Output media file path
        #[arg(long)]
        output: PathBuf,
        /// Segments as start,end seconds pairs (e.g. "0,5 10,15")
        #[arg(long)]
        segments: Option<String>,
        /// Load EDL from a JSON file instead of --segments
        #[arg(long)]
        edl: Option<PathBuf>,
    },
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli.cmd) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Parse `--segments` pairs ("start,end start,end") and validate each one:
/// both numbers must be finite (Rust's f64 parser accepts "inf"/"NaN"),
/// non-negative, and start < end. An inverted segment such as "8,3" is
/// rejected here instead of flowing into a plan/export that silently
/// produces a corrupt file.
fn parse_segments(segments: &str) -> Result<Vec<(f64, f64)>, FrameForgeError> {
    let seg_pairs: Vec<(f64, f64)> = segments
        .split_whitespace()
        .map(|pair| {
            let parts: Vec<&str> = pair.split(',').collect();
            if parts.len() != 2 {
                return Err(FrameForgeError::Export(format!(
                    "invalid segment format: {pair} (expected start,end)"
                )));
            }
            let start = parts[0]
                .parse::<f64>()
                .map_err(|e| FrameForgeError::Export(format!("invalid number: {e}")))?;
            let end = parts[1]
                .parse::<f64>()
                .map_err(|e| FrameForgeError::Export(format!("invalid number: {e}")))?;
            if !start.is_finite() || !end.is_finite() {
                return Err(FrameForgeError::Export(format!(
                    "invalid segment '{pair}': start and end must be finite numbers"
                )));
            }
            if start < 0.0 || end < 0.0 {
                return Err(FrameForgeError::Export(format!(
                    "invalid segment '{pair}': start and end must be >= 0"
                )));
            }
            if start >= end {
                return Err(FrameForgeError::Export(format!(
                    "invalid segment '{pair}': start must be before end"
                )));
            }
            Ok((start, end))
        })
        .collect::<Result<Vec<_>, _>>()?;

    if seg_pairs.is_empty() {
        return Err(FrameForgeError::Export("no segments specified".into()));
    }
    Ok(seg_pairs)
}

fn run(cmd: Commands) -> Result<(), FrameForgeError> {
    match cmd {
        Commands::Probe { path } => {
            let result = frameforge_media_probe::probe(&path)?;
            println!("=== Probe: {:?} ===", path);
            println!("Format: {}", result.format.format_name);
            if let Some(d) = result.format.duration_sec {
                println!("Duration: {:.3} s", d);
            }
            if let Some(br) = result.format.bit_rate {
                println!("Bit rate: {} bps", br);
            }
            println!("\nStreams:");
            for s in &result.streams {
                println!(
                    "  [{}] {:?} codec={} {:?} {}",
                    s.index,
                    s.kind,
                    s.codec,
                    s.codec_type,
                    match (s.width, s.height) {
                        (Some(w), Some(h)) => format!("{}x{}", w, h),
                        _ => "".into(),
                    }
                );
                if let Some(fps_num) = s.fps_num {
                    if let Some(fps_den) = s.fps_den {
                        if fps_den > 0 {
                            println!("      fps={:.3}", fps_num as f64 / fps_den as f64);
                        }
                    }
                }
                println!("      timebase={}/{}", s.timebase_num, s.timebase_den);
            }
            Ok(())
        }
        Commands::BuildIndex { path } => {
            let idx = frameforge_media_probe::build_keyframe_index(&path)?;
            println!("=== Keyframe Index: {:?} ===", path);
            println!("Keyframes: {}", idx.entries.len());
            for (i, entry) in idx.entries.iter().enumerate().take(20) {
                println!(
                    "  {}: pts={}@{}/{} offset={}",
                    i, entry.pts.value, entry.pts.tb.num, entry.pts.tb.den, entry.file_offset
                );
            }
            if idx.entries.len() > 20 {
                println!("  ... and {} more", idx.entries.len() - 20);
            }
            Ok(())
        }
        Commands::DiagnoseHw => {
            let d = probe_hw();
            println!("{:#?}", d);
            Ok(())
        }
        Commands::ValidateEdl { path } => {
            let json = std::fs::read_to_string(&path)?;
            let edl: Edl = serde_json::from_str(&json)?;
            validate_edl(&edl)?;
            println!("edl valid: {path:?}");
            Ok(())
        }
        Commands::SaveEdl {
            input,
            output,
            segments,
        } => {
            let seg_pairs = parse_segments(&segments)?;

            let tb = Timebase::new(1, 1_000_000);
            let mut edl_segments = Vec::new();

            for (start_s, end_s) in seg_pairs.iter() {
                let start_ts = Timestamp::from_seconds(*start_s, tb);
                let end_ts = Timestamp::from_seconds(*end_s, tb);
                edl_segments.push(Segment {
                    range: TimeRange::new(start_ts, end_ts),
                    source_id: SourceId(1),
                });
            }

            let edl = Edl {
                version: 1,
                clips: vec![Clip {
                    id: SourceId(1),
                    path: input.clone(),
                    segments: edl_segments,
                }],
                tracks: vec![
                    Track {
                        kind: TrackKind::Video,
                        enabled: true,
                        index: Some(0),
                        name: "Video 1".into(),
                        height: 80.0,
                        muted: false,
                        solo: false,
                        locked: false,
                        items: Vec::new(),
                    },
                    Track {
                        kind: TrackKind::Audio,
                        enabled: true,
                        index: Some(1),
                        name: "Audio 1".into(),
                        height: 60.0,
                        muted: false,
                        solo: false,
                        locked: false,
                        items: Vec::new(),
                    },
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
                    destination: output.clone(),
                },
            };

            validate_edl(&edl)?;
            let json = to_string_pretty(&edl)
                .map_err(|e| FrameForgeError::Export(format!("edl serialize failed: {e}")))?;
            std::fs::write(&output, json).map_err(FrameForgeError::Io)?;
            println!("EDL saved: {:?}", output);
            Ok(())
        }
        Commands::LoadEdl { path } => {
            let json = std::fs::read_to_string(&path)?;
            let edl: Edl = serde_json::from_str(&json)?;
            validate_edl(&edl)?;
            println!("=== EDL: {:?} ===", path);
            println!("Version: {}", edl.version);
            println!("Clips: {}", edl.clips.len());
            for clip in &edl.clips {
                println!(
                    "  Clip {}: {} ({} segments)",
                    clip.id.0,
                    clip.path.display(),
                    clip.segments.len()
                );
                for seg in &clip.segments {
                    println!(
                        "    [{:.3} - {:3} s]",
                        seg.range.start.to_seconds(),
                        seg.range.end.to_seconds()
                    );
                }
            }
            println!(
                "Export: mode={:?}, container={:?}, dest={:?}",
                edl.export.mode, edl.export.container, edl.export.destination
            );
            Ok(())
        }
        Commands::DiskSpace { path } => {
            let free = disk_space_free(&path)?;
            println!("free bytes approx: {free}");
            Ok(())
        }
        Commands::Export {
            input,
            output,
            segments,
            edl,
        } => {
            let edl = if let Some(edl_path) = edl {
                let json = std::fs::read_to_string(&edl_path)?;
                from_str(&json)
                    .map_err(|e| FrameForgeError::Export(format!("edl parse failed: {e}")))?
            } else {
                let seg_str = segments.ok_or_else(|| {
                    FrameForgeError::Export("either --segments or --edl is required".into())
                })?;
                let seg_pairs = parse_segments(&seg_str)?;

                let tb = Timebase::new(1, 1_000_000);
                let mut edl_segments = Vec::new();

                for (start_s, end_s) in seg_pairs.iter() {
                    let start_ts = Timestamp::from_seconds(*start_s, tb);
                    let end_ts = Timestamp::from_seconds(*end_s, tb);
                    edl_segments.push(Segment {
                        range: TimeRange::new(start_ts, end_ts),
                        source_id: SourceId(1),
                    });
                }

                Edl {
                    version: 1,
                    clips: vec![Clip {
                        id: SourceId(1),
                        path: input.clone(),
                        segments: edl_segments,
                    }],
                    tracks: vec![
                        Track {
                            kind: TrackKind::Video,
                            enabled: true,
                            index: Some(0),
                            name: "Video 1".into(),
                            height: 80.0,
                            muted: false,
                            solo: false,
                            locked: false,
                            items: Vec::new(),
                        },
                        Track {
                            kind: TrackKind::Audio,
                            enabled: true,
                            index: Some(1),
                            name: "Audio 1".into(),
                            height: 60.0,
                            muted: false,
                            solo: false,
                            locked: false,
                            items: Vec::new(),
                        },
                    ],
                    export: ExportSettings {
                        mode: ExportMode::StreamCopy,
                        preset: "fast".into(),
                        container: Container::from_extension(
                            output.extension().and_then(|e| e.to_str()).unwrap_or(""),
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
                        destination: output.clone(),
                    },
                }
            };

            validate_edl(&edl)?;

            // Plan the export.
            let plan = plan_export(&edl)?;

            println!("=== Export Plan ===");
            println!("Lossless possible: {}", plan.merge_plan.lossless);
            if !plan.merge_plan.reasons.is_empty() {
                println!("Reasons:");
                for r in &plan.merge_plan.reasons {
                    println!("  - {r}");
                }
            }
            println!("Segments: {}", plan.segments.len());

            // Choose the cheapest correct path:
            //   1. all cuts keyframe-aligned -> pure stream copy
            //   2. compatible inputs, cuts not aligned -> smart render
            //   3. otherwise -> full re-encode
            let progress = |_p: f32| {};
            let cancel = frameforge_export_engine::CancelToken::new();
            let is_mp4 = matches!(
                frameforge_export_engine::output_format_from_extension(&output),
                Some("mp4") | Some("mov")
            );
            let is_mkv = matches!(
                frameforge_export_engine::output_format_from_extension(&output),
                Some("matroska")
            );

            if is_mp4 && plan.merge_plan.video_copy_compatible {
                println!("Using smart rendering (copy GOPs + boundary re-encode)");
                let mut executor = SmartRenderExecutor::new(
                    edl.clips.clone(),
                    output.clone(),
                    "auto".into(),
                    "fast".into(),
                );
                match executor.run(&plan, &progress, &cancel) {
                    Ok(()) => {}
                    Err(frameforge_core_types::FrameForgeError::SmartRenderUnsupported(reason)) => {
                        println!("Smart rendering unsupported ({reason}); falling back to full re-encode");
                        let mut fallback = SmartRenderExecutor::new(
                            edl.clips.clone(),
                            output.clone(),
                            "auto".into(),
                            "fast".into(),
                        )
                        .with_force_reencode(true);
                        fallback.run(&plan, &progress, &cancel)?;
                    }
                    Err(e) => return Err(e),
                }
            } else if plan.merge_plan.lossless {
                let mut executor = StreamCopyExecutor::new(edl.clips.clone(), output.clone());
                executor.run(&plan, &progress, &cancel)?;
            } else if is_mp4 || is_mkv {
                let mut executor = SmartRenderExecutor::new(
                    edl.clips.clone(),
                    output.clone(),
                    "auto".into(),
                    "fast".into(),
                )
                .with_force_reencode(true);
                executor.run(&plan, &progress, &cancel)?;
            } else {
                let mut executor = ReencodeExecutor::new(
                    edl.clips.clone(),
                    output.clone(),
                    "auto".into(),
                    "fast".into(),
                );
                executor.run(&plan, &progress, &cancel)?;
            }

            println!("Export complete: {:?}", output);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_segments_accepts_valid_pairs() {
        assert_eq!(
            parse_segments("0,5 10,15").unwrap(),
            vec![(0.0, 5.0), (10.0, 15.0)]
        );
        assert_eq!(parse_segments("0,0.5").unwrap(), vec![(0.0, 0.5)]);
    }

    #[test]
    fn parse_segments_rejects_inverted_and_empty_ranges() {
        // The audit repro: "8,3" previously exported with exit 0.
        let err = parse_segments("8,3").unwrap_err();
        assert!(err.to_string().contains("8,3"), "unexpected error: {err}");
        assert!(parse_segments("5,5").is_err());
    }

    #[test]
    fn parse_segments_rejects_negative_and_non_finite() {
        assert!(parse_segments("-1,5").is_err());
        assert!(parse_segments("0,-1").is_err());
        assert!(parse_segments("NaN,5").is_err());
        assert!(parse_segments("0,inf").is_err());
        assert!(parse_segments("-inf,5").is_err());
        assert!(parse_segments("").is_err());
        assert!(parse_segments("5").is_err());
        assert!(parse_segments("a,b").is_err());
    }
}
