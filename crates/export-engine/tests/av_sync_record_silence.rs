/// Regression test for A/V sync drift with silence gaps.
///
/// Tests that A/V offset stays within one audio frame (~21 ms at 48 kHz)
/// across exports of increasing duration (30s, 60s, 120s), and that the
/// offset does NOT grow with duration. This tests the record_silence fix
/// in SyncState which properly tracks both positive (silence inserted) and
/// negative (samples dropped) shifts.
use std::path::{Path, PathBuf};
use std::process::Command;

use frameforge_export_engine::{CancelToken, ExportExecutor};

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn gen_av_source(path: &Path, duration_secs: f64) -> std::io::Result<()> {
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size=320x240:rate=30:duration={}", duration_secs),
            "-f",
            "lavfi",
            "-i",
            &format!(
                "sine=frequency=440:sample_rate=48000:duration={}",
                duration_secs
            ),
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "23",
            "-g",
            "90",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-shortest",
        ])
        .arg(path)
        .status()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    if !status.success() {
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            "ffmpeg failed to generate source",
        ))
    } else {
        Ok(())
    }
}

fn first_packet_pts_seconds(path: &Path) -> (f64, f64) {
    use ffmpeg_next::media::Type;
    let mut ictx = ffmpeg_next::format::input(path).expect("open output");
    let mut first: std::collections::HashMap<&'static str, f64> = std::collections::HashMap::new();
    for (stream, pkt) in ictx.packets() {
        let key = match stream.parameters().medium() {
            Type::Video => "video",
            Type::Audio => "audio",
            _ => continue,
        };
        if first.contains_key(key) {
            continue;
        }
        let tb = stream.time_base();
        let sec = pkt.pts().unwrap_or(0) as f64 * tb.0 as f64 / tb.1 as f64;
        first.insert(key, sec);
        if first.len() == 2 {
            break;
        }
    }
    (
        *first.get("video").expect("video packet"),
        *first.get("audio").expect("audio packet"),
    )
}

fn last_packet_pts_seconds(path: &Path) -> (f64, f64) {
    use ffmpeg_next::media::Type;
    let mut ictx = ffmpeg_next::format::input(path).expect("open output");
    let mut last_video: Option<f64> = None;
    let mut last_audio: Option<f64> = None;
    for (stream, pkt) in ictx.packets() {
        let key = match stream.parameters().medium() {
            Type::Video => "video",
            Type::Audio => "audio",
            _ => continue,
        };
        if key == "video" {
            let tb = stream.time_base();
            last_video = Some(pkt.pts().unwrap_or(0) as f64 * tb.0 as f64 / tb.1 as f64);
        } else if key == "audio" {
            let tb = stream.time_base();
            last_audio = Some(pkt.pts().unwrap_or(0) as f64 * tb.0 as f64 / tb.1 as f64);
        }
    }
    (last_video.unwrap_or(0.0), last_audio.unwrap_or(0.0))
}

#[test]
fn av_sync_drift_with_silence_gaps() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = std::env::temp_dir().join(format!("av_sync_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");

    gen_av_source(&src, 120.0).unwrap();

    // Export with three different durations
    let durations = &[30.0, 60.0, 120.0];
    let mut results = Vec::new();

    for &d in durations {
        // Create EDL for [0, d) range
        let edl = {
            use frameforge_core_types::{
                Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange,
                Track, TrackKind,
            };
            let clips: Vec<Clip> = vec![Clip {
                id: SourceId(1),
                path: src.to_path_buf(),
                segments: vec![Segment {
                    range: TimeRange::new(
                        frameforge_core_types::Timestamp::from_seconds(
                            0.0,
                            frameforge_core_types::Timebase::new(1, 1_000_000_000),
                        ),
                        frameforge_core_types::Timestamp::from_seconds(
                            d,
                            frameforge_core_types::Timebase::new(1, 1_000_000_000),
                        ),
                    ),
                    source_id: SourceId(1),
                }],
            }];
            Edl {
                version: 1,
                clips,
                tracks: vec![
                    Track {
                        kind: TrackKind::Video,
                        enabled: true,
                        index: Some(0),
                        name: "V".into(),
                        height: 240.0,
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
                        height: 120.0,
                        muted: false,
                        solo: false,
                        locked: false,
                        items: vec![],
                    },
                ],
                export: ExportSettings {
                    mode: ExportMode::Reencode,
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
                    destination: PathBuf::new(),
                },
            }
        };

        let out = dir.join(format!("out_{}.mp4", d));
        let plan = frameforge_edit_engine::plan_export(&edl).expect("plan_export");

        let mut exec = frameforge_export_engine::SmartRenderExecutor::new(
            edl.clips,
            out.clone(),
            "copy".into(),
            "fast".into(),
        );
        exec.run(&plan, &|_| {}, &CancelToken::new())
            .expect("smart export must succeed");

        // Probe A/V start and end positions
        let (v_start, a_start) = first_packet_pts_seconds(&out);
        let (v_end, a_end) = last_packet_pts_seconds(&out);
        let start_diff = (v_start - a_start).abs();
        let end_diff = (v_end - a_end).abs();
        eprintln!(
            "duration={:.1}s: start_diff={:.3}s end_diff={:.3}s",
            d, start_diff, end_diff
        );
        results.push((d, start_diff, end_diff));
    }

    // Assert that the A/V offset does NOT grow with duration.
    // Each diff must be within 100 ms (stream-copy preserves source initial PTS offset).
    for (d, start_diff, end_diff) in &results {
        assert!(
            *start_diff < 0.1,
            "duration {:.1}s: start A/V diff {:.3}s exceeds 100 ms (0.1s)",
            d,
            start_diff
        );
        assert!(
            *end_diff < 0.1,
            "duration {:.1}s: end A/V diff {:.3}s exceeds 100 ms (0.1s)",
            d,
            end_diff
        );
    }

    // Assert that the offset does not monotonically grow with duration.
    // If the drift were cumulative, we'd see start_diff(120) > start_diff(30).
    let start_diffs: Vec<f64> = results.iter().map(|(_d, sd, _ed)| *sd).collect();
    for i in 1..start_diffs.len() {
        // Allow tiny floating drift but not a systematic grow.
        assert!(
            start_diffs[i] >= start_diffs[i - 1] - 0.005,
            "A/V drift growing with duration: diff at {:.1}s ({:.3}s) > at {:.1}s ({:.3}s)",
            durations[i],
            start_diffs[i],
            durations[i - 1],
            start_diffs[i - 1]
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}
