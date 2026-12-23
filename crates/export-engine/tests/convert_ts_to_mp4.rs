mod fixtures;
use fixtures::ts as seconds_to_timestamp;

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track, TrackKind,
};
use frameforge_export_engine::{ExportExecutor, SmartRenderExecutor};
use frameforge_media_probe;

fn generate_ts(path: &std::path::Path) {
    fixtures::gen_ts_video(path, 150, 30, 0.0).expect("gen_ts_video");
}

#[test]
fn convert_ts_to_mp4_duration_sync_decodable() {

    let dir = std::env::temp_dir().join(format!("ff_conv_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    generate_ts(&src);

    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![Segment {
                range: TimeRange::new(seconds_to_timestamp(0.0), seconds_to_timestamp(5.0)),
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
            destination: out.clone(),
        },
    };
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    exec.run(&plan, &|_| {}, &frameforge_export_engine::CancelToken::new()).expect("export");

    // decodable + duration sanity
    frameforge_media_probe::validate_output(&out, Some(5.0)).expect("validate_output");

    let probe = frameforge_media_probe::probe(&out).expect("probe");
    let dur = probe.format.duration_sec.unwrap_or(0.0);
    assert!((dur - 5.0).abs() < 0.75, "duration {dur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn convert_ts_aac_audio_survives() {
    use frameforge_core_types::{Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track, TrackKind, Timestamp, Timebase};
    let dir = std::env::temp_dir().join(format!("ff_conv_aac_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    fixtures::gen_ts_aac(&src, 90);

    let ts = |s: f64| Timestamp::from_seconds(s, Timebase::new(1, 1_000_000));
    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![Segment {
                range: TimeRange::new(ts(0.0), ts(2.0)),
                source_id: SourceId(1),
            }],
        }],
        tracks: vec![Track { kind: TrackKind::Video, enabled: true, index: Some(0), name: "V".into(), height: 80.0, muted: false, solo: false, locked: false, items: vec![] }],
        export: ExportSettings {
            mode: ExportMode::StreamCopy,
            preset: "fast".into(),
            container: Container::Mp4,
            vcodec: None, acodec: None, width: None, height: None, fps_num: None, fps_den: None,
            audio_sample_rate: None, audio_channels: None, destination: out.clone(),
        },
    };
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    exec.run(&plan, &|_| {}, &frameforge_export_engine::CancelToken::new()).expect("export");

    let probe = frameforge_media_probe::probe(&out).expect("probe");
    assert!(
        probe.streams.iter().any(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio)),
        "AAC TS conversion dropped audio"
    );
    frameforge_media_probe::validate_output(&out, Some(2.0)).expect("validate_output");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn convert_ts_mp2_audio_survives() {
    use frameforge_core_types::{Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track, TrackKind, Timestamp, Timebase};
    let dir = std::env::temp_dir().join(format!("ff_conv_mp2_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    fixtures::gen_ts_mp2(&src, 90, 0.3);

    let ts = |s: f64| Timestamp::from_seconds(s, Timebase::new(1, 1_000_000));
    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![Segment {
                range: TimeRange::new(ts(0.0), ts(2.0)),
                source_id: SourceId(1),
            }],
        }],
        tracks: vec![Track { kind: TrackKind::Video, enabled: true, index: Some(0), name: "V".into(), height: 80.0, muted: false, solo: false, locked: false, items: vec![] }],
        export: ExportSettings {
            mode: ExportMode::StreamCopy,
            preset: "fast".into(),
            container: Container::Mp4,
            vcodec: None, acodec: None, width: None, height: None, fps_num: None, fps_den: None,
            audio_sample_rate: None, audio_channels: None, destination: out.clone(),
        },
    };
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    exec.run(&plan, &|_| {}, &frameforge_export_engine::CancelToken::new()).expect("export");

    let probe = frameforge_media_probe::probe(&out).expect("probe");
    assert!(
        probe.streams.iter().any(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio)),
        "MP2 TS conversion dropped audio"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn convert_ts_multi_segment_audio_continuity() {
    use frameforge_core_types::{Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track, TrackKind, Timestamp, Timebase};
    let dir = std::env::temp_dir().join(format!("ff_conv_multi_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.ts");
    let out = dir.join("out.mp4");
    fixtures::gen_ts_aac(&src, 120);

    let ts = |s: f64| Timestamp::from_seconds(s, Timebase::new(1, 1_000_000));
    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![
                Segment { range: TimeRange::new(ts(0.0), ts(1.0)), source_id: SourceId(1) },
                Segment { range: TimeRange::new(ts(2.0), ts(3.0)), source_id: SourceId(1) },
            ],
        }],
        tracks: vec![Track { kind: TrackKind::Video, enabled: true, index: Some(0), name: "V".into(), height: 80.0, muted: false, solo: false, locked: false, items: vec![] }],
        export: ExportSettings {
            mode: ExportMode::StreamCopy,
            preset: "fast".into(),
            container: Container::Mp4,
            vcodec: None, acodec: None, width: None, height: None, fps_num: None, fps_den: None,
            audio_sample_rate: None, audio_channels: None, destination: out.clone(),
        },
    };
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    exec.run(&plan, &|_| {}, &frameforge_export_engine::CancelToken::new()).expect("export");

    let probe = frameforge_media_probe::probe(&out).expect("probe");
    assert!(probe.streams.iter().any(|s| matches!(s.kind, frameforge_media_probe::StreamKind::Audio)), "multi-segment dropped audio");
    frameforge_media_probe::validate_output(&out, Some(2.0)).expect("validate_output");
    let _ = std::fs::remove_dir_all(&dir);
}
