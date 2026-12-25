//! Reproduction: check A/V sync after smart-render export with delete ranges.
//! Generates a source with video+audio, exports with middle ranges deleted,
//! and compares audio vs video start times/durations via ffprobe.

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track,
    TrackKind,
};
use frameforge_edit_engine::plan_export;
use frameforge_export_engine::{CancelToken, ExportExecutor, SmartRenderExecutor};
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn ts(seconds: f64) -> frameforge_core_types::Timestamp {
    frameforge_core_types::Timestamp::from_seconds(
        seconds,
        frameforge_core_types::Timebase::new(1, 1_000_000_000),
    )
}

fn make_edl(path: &Path, ranges: &[(f64, f64)]) -> Edl {
    let segs: Vec<Segment> = ranges
        .iter()
        .map(|(a, b)| Segment {
            range: TimeRange::new(ts(*a), ts(*b)),
            source_id: SourceId(1),
        })
        .collect();
    Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: path.to_path_buf(),
            segments: segs,
        }],
        tracks: vec![
            Track {
                kind: TrackKind::Video,
                enabled: true,
                index: Some(0),
                name: "V".into(),
                height: 80.0,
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
                height: 60.0,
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
}

fn gen_source(path: &Path) {
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25:duration=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=10",
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "23",
            "-bf",
            "2",
            "-g",
            "50",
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
        .expect("ffmpeg must be available");
    assert!(status.success(), "ffmpeg failed to generate source");
}

/// Probe stream start time and duration using ffprobe.
fn probe_stream(path: &Path, stream_idx: usize) -> (f64, f64) {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            &format!("v:{stream_idx}"),
            "-show_entries",
            "stream=start_time,duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe must be available");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut parts = stdout.trim().split(',');
    let start: f64 = parts.next().unwrap_or("0").parse().unwrap_or(0.0);
    let dur: f64 = parts.next().unwrap_or("0").parse().unwrap_or(0.0);
    (start, dur)
}

fn probe_video(path: &Path) -> (f64, f64) {
    probe_stream(path, 0)
}

fn probe_audio(path: &Path) -> (f64, f64) {
    // audio stream index 1 in mp4
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=start_time,duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe must be available");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut parts = stdout.trim().split(',');
    let start: f64 = parts.next().unwrap_or("0").parse().unwrap_or(0.0);
    let dur: f64 = parts.next().unwrap_or("0").parse().unwrap_or(0.0);
    (start, dur)
}

#[test]
fn av_sync_after_delete_ranges() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = std::env::temp_dir().join(format!("av_sync_repro_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");
    gen_source(&src);

    // Keep (0,3)s + (6,10)s: delete (3,6)s = 3 seconds deleted.
    let edl = make_edl(&src, &[(0.0, 3.0), (6.0, 10.0)]);
    let plan = plan_export(&edl).expect("plan_export");

    let out = dir.join("out.mp4");
    let mut exec =
        SmartRenderExecutor::new(edl.clips.clone(), out.clone(), "copy".into(), "fast".into());
    exec.run(&plan, &|_| {}, &CancelToken::new())
        .unwrap_or_else(|e| panic!("smart export failed: {e}"));

    let (v_start, v_dur) = probe_video(&out);
    let (a_start, a_dur) = probe_audio(&out);

    eprintln!("VIDEO: start={:.6} dur={:.6}", v_start, v_dur);
    eprintln!("AUDIO: start={:.6} dur={:.6}", a_start, a_dur);
    eprintln!("OUTPUT: {}", out.display());

    // Expected kept duration = 3 + 4 = 7 seconds.
    // Both streams should start at 0 and last ~7 seconds.
    let start_diff = (v_start - a_start).abs();
    let dur_diff = (v_dur - a_dur).abs();

    eprintln!("start diff: {:.6}s, dur diff: {:.6}s", start_diff, dur_diff);

    // If A/V are in sync, start times should match and durations should match.
    // Stream-copy preserves source initial PTS offset (~80ms), so allow 100 ms.
    assert!(
        start_diff < 0.1,
        "A/V start mismatch: video starts at {:.6}, audio at {:.6} (diff {:.6}s)",
        v_start,
        a_start,
        start_diff
    );
    assert!(
        dur_diff < 0.1,
        "A/V duration mismatch: video dur {:.6}, audio dur {:.6} (diff {:.6}s)",
        v_dur,
        a_dur,
        dur_diff
    );

    eprintln!("OUTPUT_DIR: {}", dir.display());
    // Note: output dir intentionally left for manual inspection
}
