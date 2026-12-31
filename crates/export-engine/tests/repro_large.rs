use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Timebase,
    Timestamp, Track, TrackKind,
};
use frameforge_export_engine::{CancelToken, ExportExecutor, SmartRenderExecutor};
use std::path::PathBuf;

fn ts(s: f64) -> Timestamp {
    Timestamp::from_seconds(s, Timebase::new(1, 1_000_000))
}

#[test]
fn repro_large_smart_copy() {
    let src = PathBuf::from("/mnt/B0BA1AC0BA1A8350/كرتون/5 KIDS_20261216_1809/rcd/0000.ts");
    let out = std::env::temp_dir().join("repro_out.mp4");
    let _ = std::fs::remove_file(&out);
    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.clone(),
            segments: vec![Segment {
                range: TimeRange::new(ts(180.0), ts(240.0)),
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
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into())
        .with_avc3(true);
    match exec.run(&plan, &|_| {}, &CancelToken::new()) {
        Ok(()) => {
            println!("REPRO OK");
            let probe = frameforge_media_probe::probe(&out).unwrap();
            println!("DUR={}", probe.format.duration_sec.unwrap_or(0.0));
        }
        Err(e) => println!("REPRO ERR: {e}"),
    }
}
