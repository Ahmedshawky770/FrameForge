mod fixtures;
use fixtures::ts as seconds_to_timestamp;

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track, TrackKind,
};
use frameforge_export_engine::{ExportExecutor, SmartRenderExecutor};
use frameforge_media_probe;
use std::process::Command;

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
