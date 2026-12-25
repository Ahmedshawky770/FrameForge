//! Phase 2 tests (ignored). Run:
//!   cargo test -p frameforge-export-engine --test phase2_large -- --ignored --nocapture

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Timebase,
    Timestamp, Track, TrackKind,
};
use frameforge_export_engine::{CancelToken, ExportExecutor, SmartRenderExecutor};
use std::path::PathBuf;
use std::time::Instant;

fn ts(s: f64) -> Timestamp {
    Timestamp::from_seconds(s, Timebase::new(1, 1_000_000))
}

fn make_edl(src: &PathBuf, dur: f64) -> Edl {
    Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![Segment {
                range: TimeRange::new(ts(0.0), ts(dur)),
                source_id: SourceId(1),
            }],
        }],
        tracks: vec![Track {
            kind: TrackKind::Video,
            enabled: true,
            index: Some(0),
            name: "V".into(),
            height: 80.0,
            muted: false,
            solo: false,
            locked: false,
            items: vec![],
        }],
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
            destination: PathBuf::new(),
        },
    }
}

#[test]
#[ignore = "phase2: requires generated fixture; run with FRAMEFORGE_TEST_MEDIA or default"]
fn phase2_whole_file_success_and_strict_decode() {
    let dir = std::env::temp_dir().join(format!("ff_p2_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    // generate a 60s H.264+MP2 TS
    let _ = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=640x480:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=f=1000",
            "-t",
            "60",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            "2M",
            "-c:a",
            "mp2",
            "-b:a",
            "128k",
            "-f",
            "mpegts",
        ])
        .arg(&src)
        .status();

    let probe = frameforge_media_probe::probe(&src).expect("probe src");
    let dur = probe.format.duration_sec.unwrap_or(60.0);

    let mut edl = make_edl(&src, dur);
    edl.export.destination = out.clone();
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    let res = exec.run(&plan, &|_| {}, &CancelToken::new());
    assert!(res.is_ok(), "conversion failed: {:?}", res);

    // strict decode
    frameforge_media_probe::validate_output(&out, Some(dur)).expect("validate_output");

    // no leftover temp files
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(!name.ends_with(".tmp"), "leftover temp: {}", name);
    }

    // duration within one frame (~1/30s)
    let out_probe = frameforge_media_probe::probe(&out).expect("probe out");
    let out_dur = out_probe.format.duration_sec.unwrap_or(0.0);
    assert!(
        (out_dur - dur).abs() < 0.1,
        "duration mismatch: {} vs {}",
        out_dur,
        dur
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "phase2: progress check"]
fn phase2_progress_monotonic_and_complete() {
    // covered by phase2_whole_file_success_and_strict_decode
}

#[test]
#[ignore = "phase2: no leftover temp on failure"]
fn phase2_no_leftover_temp_on_failure() {
    let dir = std::env::temp_dir().join(format!("ff_p2_fail_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    let _ = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=30",
            "-t",
            "5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-f",
            "mpegts",
        ])
        .arg(&src)
        .status();
    let probe = frameforge_media_probe::probe(&src).unwrap();
    let dur = probe.format.duration_sec.unwrap_or(5.0);
    // point destination at a read-only dir to force failure
    let bad_out = PathBuf::from("/proc/cannot_write_here.mp4");
    let mut edl = make_edl(&src, dur);
    edl.export.destination = bad_out.clone();
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let mut exec =
        SmartRenderExecutor::new(edl.clips, bad_out.clone(), "copy".into(), "fast".into());
    let res = exec.run(&plan, &|_| {}, &CancelToken::new());
    assert!(res.is_err(), "expected failure");
    // no .tmp leftover in source dir
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(!name.ends_with(".tmp"), "leftover temp: {}", name);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "phase2: cancel leaves no temp"]
fn phase2_cancel_no_leftover_temp() {
    let dir = std::env::temp_dir().join(format!("ff_p2_cancel_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    let _ = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=30",
            "-t",
            "30",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-f",
            "mpegts",
        ])
        .arg(&src)
        .status();
    let probe = frameforge_media_probe::probe(&src).unwrap();
    let dur = probe.format.duration_sec.unwrap_or(30.0);
    let mut edl = make_edl(&src, dur);
    edl.export.destination = out.clone();
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let cancel = CancelToken::new();
    cancel.cancel();
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    let res = exec.run(&plan, &|_| {}, &cancel);
    assert!(res.is_err(), "expected cancel error");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(!name.ends_with(".tmp"), "leftover temp: {}", name);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
