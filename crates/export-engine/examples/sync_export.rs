//! Manual test: export with an audio-sync range and print the result path.
//! Usage: cargo run -p frameforge-export-engine --example sync_export -- <in> <out> <start> <end> <offset>
use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Timebase,
    Timestamp, Track, TrackKind,
};
use frameforge_edit_engine::{plan_export, validate_edl};
use frameforge_export_engine::{ExportExecutor, SmartRenderExecutor, SyncPlan, SyncRange};
use std::path::PathBuf;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let input = PathBuf::from(&a[1]);
    let output = PathBuf::from(&a[2]);
    let start: f64 = a[3].parse().unwrap();
    let end: f64 = a[4].parse().unwrap();
    let offset: f64 = a[5].parse().unwrap();

    let tb = Timebase::new(1, 1_000_000);
    let seg = Segment {
        range: TimeRange::new(
            Timestamp::from_seconds(0.0, tb),
            Timestamp::from_seconds(1_000_000.0, tb),
        ),
        source_id: SourceId(1),
    };
    let edl = Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: input,
            segments: vec![seg],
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
            destination: output.clone(),
        },
    };
    validate_edl(&edl).unwrap();
    let plan = plan_export(&edl).unwrap();

    let sync = SyncPlan {
        global: 0.0,
        ranges: vec![SyncRange { start, end, offset }],
    };
    let mut ex = SmartRenderExecutor::new(
        edl.clips.clone(),
        output.clone(),
        "x264".into(),
        "fast".into(),
    )
    .with_force_reencode(true)
    .with_audio_sync(Some(sync));
    let cancel = frameforge_export_engine::CancelToken::new();
    let progress = |_p: f32| {};
    ex.run(&plan, &progress, &cancel).unwrap();
    println!("OK {}", output.display());
}
