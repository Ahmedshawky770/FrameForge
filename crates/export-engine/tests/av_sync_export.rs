//! Regression tests for the A/V-sync export timeline contract:
//!
//! 1. Sync ranges are authored on the *source* timeline. A trimmed export
//!    must map them onto the output timeline (segment [60, 90] -> output
//!    [0, 30]); previously the range was applied at its raw seconds on the
//!    output timeline and never fired at all.
//! 2. MP2 audio in a .ts output is stream-copied, which cannot carry a
//!    sync correction. With an active sync plan it must be re-encoded.
//! 3. Audio and video timestamps share one container clock. Measuring
//!    audio from its *own* stream start_time (and placing the first frame
//!    at output sample 0) erased the genuine inter-stream start offset.
//!    A source whose audio starts 0.3s after its video must keep that
//!    0.3s of silence ahead of the audio in the export.

mod fixtures;

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Timebase,
    Timestamp, Track, TrackKind,
};
use frameforge_edit_engine::plan_export;
use frameforge_export_engine::{
    CancelToken, ExportExecutor, ReencodeExecutor, SmartRenderExecutor, SyncPlan, SyncRange,
};
use std::path::{Path, PathBuf};

fn tb() -> Timebase {
    Timebase::new(1, 1_000_000)
}
fn ts(s: f64) -> Timestamp {
    Timestamp::from_seconds(s, tb())
}

fn make_edl(src: &Path, segments: &[(f64, f64)]) -> Edl {
    let clips: Vec<Clip> = segments
        .iter()
        .enumerate()
        .map(|(i, &(start, end))| Clip {
            id: SourceId(i as u64 + 1),
            path: src.to_path_buf(),
            segments: vec![Segment {
                range: TimeRange::new(ts(start), ts(end)),
                source_id: SourceId(i as u64 + 1),
            }],
        })
        .collect();
    Edl {
        version: 1,
        clips,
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

fn export(src: &Path, out: &Path, segments: &[(f64, f64)], sync: Option<SyncPlan>) {
    let edl = make_edl(src, segments);
    let plan = plan_export(&edl).expect("plan_export");
    let mut exec =
        SmartRenderExecutor::new(edl.clips, out.to_path_buf(), "auto".into(), "fast".into())
            .with_force_reencode(true)
            .with_audio_sync(sync);
    exec.run(&plan, &|_| {}, &CancelToken::new()).unwrap();
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_avsync_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Decode the (mono) audio of `path` and return
/// `(leading_silence_seconds, total_seconds)`. Fixture sources are
/// continuous sine tones, so any extended leading silence in the decoded
/// output is inserted silence (sync delay, stream-start gap, encoder
/// priming) — the assertions compare against a no-sync control export
/// made from the same source to cancel priming.
fn decoded_silence_profile(path: &Path) -> (f64, f64) {
    use ffmpeg_next::{codec, format::Sample, media::Type};
    let mut ictx = ffmpeg_next::format::input(path).expect("open output");
    let (stream_index, params) = {
        let s = ictx
            .streams()
            .find(|s| s.parameters().medium() == Type::Audio)
            .expect("audio stream");
        (s.index(), s.parameters())
    };
    let dec_ctx = codec::Context::from_parameters(params).expect("decoder ctx");
    let mut decoder = dec_ctx.decoder().audio().expect("audio decoder");

    let mut rate: i64 = 0;
    let mut total: i64 = 0;
    let mut leading: i64 = 0;
    let mut in_leading = true;
    let threshold = 0.02f32;

    let mut frame = ffmpeg_next::util::frame::Audio::empty();
    for (stream, pkt) in ictx.packets() {
        if stream.index() != stream_index {
            continue;
        }
        decoder.send_packet(&pkt).ok();
        while decoder.receive_frame(&mut frame).is_ok() {
            if rate == 0 {
                rate = frame.rate() as i64;
            }
            let samples = frame.samples() as i64;
            // Per-sample absolute levels of channel 0 (fixtures are mono,
            // so plane 0 holds every sample).
            let levels: Vec<f32> = match frame.format() {
                Sample::F32(_) => frame
                    .data(0)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .take(samples as usize)
                    .map(|b| f32::from_ne_bytes(*b).abs())
                    .collect(),
                Sample::F64(_) => frame
                    .data(0)
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .take(samples as usize)
                    .map(|b| f64::from_ne_bytes(*b).abs() as f32)
                    .collect(),
                Sample::I16(_) => frame
                    .data(0)
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .take(samples as usize)
                    .map(|b| i16::from_ne_bytes(*b).abs() as f32 / 32768.0)
                    .collect(),
                Sample::I32(_) => frame
                    .data(0)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .take(samples as usize)
                    .map(|b| i32::from_ne_bytes(*b).abs() as f32 / 2147483648.0)
                    .collect(),
                other => panic!("unsupported decoded sample format: {other:?}"),
            };
            for level in levels {
                if in_leading && level < threshold {
                    leading += 1;
                } else {
                    in_leading = false;
                }
                total += 1;
            }
        }
    }
    assert!(rate > 0, "no audio frames decoded from {path:?}");
    (leading as f64 / rate as f64, total as f64 / rate as f64)
}

/// First packet pts (seconds) of the first stream of each medium. For a
/// stream-copied TS the audio start offset lives in packet timestamps,
/// not in decoded samples (decoders emit samples per packet regardless
/// of pts), so the copy path is measured this way.
fn first_packet_pts_seconds(path: &Path) -> (f64, f64) {
    use ffmpeg_next::media::Type;
    let mut ictx = ffmpeg_next::format::input(path).expect("open output");
    let mut first: std::collections::HashMap<&'static str, f64> = Default::default();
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

fn audio_codec_id(path: &Path) -> ffmpeg_next::codec::Id {
    let ictx = ffmpeg_next::format::input(path).expect("open output");
    let stream = ictx
        .streams()
        .find(|s| s.parameters().medium() == ffmpeg_next::media::Type::Audio)
        .expect("audio stream");
    stream.parameters().id()
}

#[test]
fn trimmed_export_applies_sync_range_on_output_timeline() {
    let dir = temp_dir("trimmed");
    let src = dir.join("src.mp4");
    fixtures::gen_av(&src, 120, 50, 0.0).unwrap();

    // Control: export [2, 4] with no sync plan.
    let control = dir.join("control.mp4");
    export(&src, &control, &[(2.0, 4.0)], None);
    let (control_lead, control_total) = decoded_silence_profile(&control);

    // Export [2, 4] with source range [2, 4] delayed by +0.5s. On the
    // output timeline that range is [0, 2], so the output must begin with
    // ~0.5s of inserted silence (then the closing drop at the mapped end
    // keeps the total duration at ~2s).
    let synced = dir.join("synced.mp4");
    let sync = SyncPlan {
        global: 0.0,
        ranges: vec![SyncRange {
            start: 2.0,
            end: 4.0,
            offset: 0.5,
        }],
    };
    export(&src, &synced, &[(2.0, 4.0)], Some(sync));
    let (synced_lead, synced_total) = decoded_silence_profile(&synced);

    eprintln!(
        "control lead={control_lead:.3}s total={control_total:.3}s; \
         synced lead={synced_lead:.3}s total={synced_total:.3}s"
    );
    assert!(
        synced_lead - control_lead > 0.35,
        "sync silence missing at mapped output start: lead {synced_lead:.3} vs control {control_lead:.3}"
    );
    assert!(
        (synced_total - 2.0).abs() < 0.2 && (control_total - 2.0).abs() < 0.2,
        "totals must stay ~2s: synced={synced_total:.3} control={control_total:.3}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_mp2_copy_preserved_without_sync_but_reencoded_with_sync() {
    let dir = temp_dir("tsmp2");
    let src = dir.join("src.ts");
    fixtures::gen_ts_mp2(&src, 120, 0.3);

    // No sync plan: MP2 is stream-copied into the .ts output.
    let copied = dir.join("copied.ts");
    export(&src, &copied, &[(0.0, 4.0)], None);
    assert_eq!(
        audio_codec_id(&copied),
        ffmpeg_next::codec::Id::MP2,
        "MP2 should be copied when no sync plan is active"
    );

    // Active sync plan: the copy path cannot apply the delay, so the
    // audio must be re-encoded (AAC) instead.
    let synced = dir.join("synced.ts");
    let sync = SyncPlan {
        global: 0.0,
        ranges: vec![SyncRange {
            start: 0.0,
            end: 4.0,
            offset: 0.5,
        }],
    };
    export(&src, &synced, &[(0.0, 4.0)], Some(sync));
    let codec = audio_codec_id(&synced);
    assert_ne!(
        codec,
        ffmpeg_next::codec::Id::MP2,
        "MP2 must not be stream-copied when a sync plan is active"
    );

    // The copied stream must keep the 0.3s late audio start in its packet
    // timestamps, and the synced (re-encoded) stream must carry roughly
    // 0.3s of stream-start gap + 0.5s of sync delay as real silence.
    let (copied_v, copied_a) = first_packet_pts_seconds(&copied);
    let copied_offset = copied_a - copied_v;
    let (synced_lead, _) = decoded_silence_profile(&synced);
    eprintln!("copied pts offset={copied_offset:.3}s synced lead={synced_lead:.3}s");
    assert!(
        (0.18..0.45).contains(&copied_offset),
        "copied MP2 lost the 0.3s audio start offset: pts offset={copied_offset:.3}"
    );
    assert!(
        synced_lead > 0.65,
        "sync delay (+0.5s) on top of the 0.3s stream-start gap missing: lead={synced_lead:.3}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reencoded_export_preserves_audio_start_offset() {
    let dir = temp_dir("startoffset");
    // TS source: audio starts 0.3s after video on the shared clock.
    let src = dir.join("src.ts");
    fixtures::gen_ts_mp2(&src, 120, 0.3);
    let out = dir.join("out.mp4");
    export(&src, &out, &[(0.0, 4.0)], None);
    let (lead, _) = decoded_silence_profile(&out);

    // Control: MP4 source whose audio and video both start at zero.
    let control_src = dir.join("control.mp4");
    fixtures::gen_av(&control_src, 120, 50, 0.0).unwrap();
    let control_out = dir.join("control_out.mp4");
    export(&control_src, &control_out, &[(0.0, 4.0)], None);
    let (control_lead, _) = decoded_silence_profile(&control_out);

    eprintln!("offset lead={lead:.3}s control lead={control_lead:.3}s");
    assert!(
        lead > 0.18,
        "0.3s audio start offset erased in re-encode: lead={lead:.3}"
    );
    assert!(
        lead - control_lead > 0.15,
        "offset lead should exceed zero-offset control: {lead:.3} vs {control_lead:.3}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reencode_executor_handles_mp2_ts_source() {
    // The plain ReencodeExecutor (lib.rs) previously failed on MP2 sources:
    // it forced the decoder's S16P format onto the AAC encoder (open
    // EINVAL) and sent 1152-sample MP2 frames to a 1024-sample encoder
    // without a FIFO. It now resamples and buffers like the smart path.
    let dir = temp_dir("reencmp2");
    let src = dir.join("src.ts");
    fixtures::gen_ts_mp2(&src, 120, 0.3);

    let out = dir.join("out.mkv");
    let edl = make_edl(&src, &[(0.0, 4.0)]);
    let plan = plan_export(&edl).expect("plan_export");
    let mut exec = ReencodeExecutor::new(edl.clips, out.clone(), "x264".into(), "fast".into());
    exec.run(&plan, &|_| {}, &CancelToken::new())
        .expect("re-encode of MP2 TS source must succeed");

    assert_eq!(
        audio_codec_id(&out),
        ffmpeg_next::codec::Id::AAC,
        "MP2 audio must be re-encoded to AAC"
    );
    let (_, total) = decoded_silence_profile(&out);
    eprintln!("reencoded mp2->aac total={total:.3}s");
    assert!(
        (3.3..4.4).contains(&total),
        "audio duration implausible after MP2 re-encode: {total:.3}s"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
