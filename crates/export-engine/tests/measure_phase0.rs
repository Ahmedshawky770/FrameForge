//! Phase 0 measurement (ignored). Run:
//!   FRAMEFORGE_MEASURE_TS=/tmp/ffmeas/big40.ts cargo test -p frameforge-export-engine --test measure_phase0 -- --ignored --nocapture

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Timebase,
    Timestamp, Track, TrackKind,
};
use frameforge_export_engine::{ExportExecutor, SmartRenderExecutor};
use std::path::PathBuf;
use std::time::Instant;

fn ts(s: f64) -> Timestamp {
    Timestamp::from_seconds(s, Timebase::new(1, 1_000_000))
}

#[test]
#[ignore = "measurement; needs FRAMEFORGE_MEASURE_TS (default /tmp/ffmeas/big40.ts)"]
fn phase0_measure_whole_file_ts_to_mp4() {
    let src = std::env::var("FRAMEFORGE_MEASURE_TS")
        .unwrap_or_else(|_| "/tmp/ffmeas/big40.ts".to_string());
    let src = PathBuf::from(src);
    assert!(src.exists(), "source missing: {:?}", src);

    let probe = frameforge_media_probe::probe(&src).expect("probe");
    let dur = probe.format.duration_sec.unwrap_or(0.0);
    println!(
        "SOURCE size={} bytes duration={:.3}s",
        std::fs::metadata(&src).unwrap().len(),
        dur
    );

    // Sequential read bound.
    let t0 = Instant::now();
    let mut buf = vec![0u8; 1 << 20];
    let mut f = std::fs::File::open(&src).unwrap();
    use std::io::Read;
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        total += n as u64;
    }
    let seq_read = t0.elapsed();
    println!(
        "SEQ_READ bytes={} time={:.3}s throughput={:.1} MB/s",
        total,
        seq_read.as_secs_f64(),
        total as f64 / 1e6 / seq_read.as_secs_f64()
    );

    let dir = std::env::temp_dir().join("ff_meas_out");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out.mp4");

    let edl = Edl {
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
            destination: out.clone(),
        },
    };
    let plan = frameforge_edit_engine::plan_export(&edl).expect("plan");

    // same device check
    use std::os::unix::fs::MetadataExt;
    let src_dev = std::fs::metadata(&src).unwrap().dev();
    let dst_dir_dev = std::fs::metadata(&dir).unwrap().dev();
    println!(
        "DEVICE src_dev={} dst_dir_dev={} same={}",
        src_dev,
        dst_dir_dev,
        src_dev == dst_dir_dev
    );

    let t1 = Instant::now();
    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "copy".into(), "fast".into());
    let res = exec.run(
        &plan,
        &|_| {},
        &frameforge_export_engine::CancelToken::new(),
    );
    let conv = t1.elapsed();
    println!(
        "CONVERSION result={:?} time={:.3}s",
        res,
        conv.as_secs_f64()
    );
    if let Some(r) = frameforge_export_engine::last_ts_to_mp4_report() {
        println!(
            "REPORT mode={} encoder={} fallback={:?} duration={:.3} elapsed={:.3} speed_x={:.3}",
            r.mode, r.encoder, r.fallback_reason, r.duration_sec, r.elapsed_sec, r.speed_x
        );
    }
    let src_size = std::fs::metadata(&src).unwrap().len();
    let out_size = std::fs::metadata(&out).unwrap().len();
    println!(
        "SIZES src={} out={} ratio={:.3}",
        src_size,
        out_size,
        out_size as f64 / src_size as f64
    );
    println!(
        "RATIO conv/seqread = {:.3}",
        conv.as_secs_f64() / seq_read.as_secs_f64()
    );

    let _ = std::fs::remove_dir_all(&dir);
}
