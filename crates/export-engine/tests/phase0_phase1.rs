//! Phase 0 (baseline + operational safety).
//!
//! These tests use libav (ffmpeg-next) for fixture generation and for reading
//! back the written MP4.  They never invoke the `ffmpeg` CLI.

mod fixtures;
use fixtures::make_edl;

use frameforge_core_types::{Clip, ExportMode, SourceId};
use frameforge_edit_engine::{plan_export, ExportPlan};
use frameforge_export_engine::{
    ensure_disk_space, CancelToken, ExportExecutor, StreamCopyExecutor,
};
use std::path::Path;

fn make_plan(path: &Path, start: f64, end: f64, mode: ExportMode) -> ExportPlan {
    let edl = make_edl(path, start, end, mode);
    plan_export(&edl).expect("plan_export")
}

#[test]
fn phase0_disk_space_precheck_fails() {
    let dir = std::env::temp_dir();
    let dest = dir.join(format!("ff_disk_{}.mp4", std::process::id()));
    let err = ensure_disk_space(&dest, u64::MAX).expect_err("must fail");
    eprintln!("DISK PRECHECK: {err}");
    assert!(err.to_string().contains("disk space"));
}

#[test]
fn phase0_cancel_cleans_temp() {
    let dir = std::env::temp_dir().join(format!("ff_cancel_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");
    fixtures::gen_video(&src, 600, 50, 0.0, false).unwrap();
    let out = dir.join("out.mp4");
    let plan = make_plan(&src, 0.0, 20.0, ExportMode::StreamCopy);

    let cancel = CancelToken::new();
    let cancel2 = cancel.clone();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1));
        cancel2.cancel();
    });
    let progress = |_p: f32| {};
    let mut exec = StreamCopyExecutor::new(
        vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![],
        }],
        out.clone(),
    );
    let result = exec.run(&plan, &progress, &cancel);
    let _ = handle.join();
    eprintln!(
        "CANCEL RESULT: {:?}",
        result.as_ref().err().map(|e| e.to_string())
    );
    assert!(result.is_err(), "cancelled export must fail");

    let leftovers: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    eprintln!("CANCEL LEFTOVER TMP: {:?}", leftovers);
    assert!(leftovers.is_empty(), "no .tmp files may remain");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn phase0_fixtures_nonzero_start_time() {
    let dir = std::env::temp_dir().join(format!("ff_start_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("start.mp4");
    fixtures::gen_video(&src, 120, 50, 1.0, false).unwrap();
    let info = frameforge_media_probe::probe(&src).unwrap();
    eprintln!(
        "NON-ZERO START fixture: duration={:?} streams={}",
        info.format.duration_sec,
        info.streams.len()
    );
    assert!(info.format.duration_sec.unwrap_or(0.0) > 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}
