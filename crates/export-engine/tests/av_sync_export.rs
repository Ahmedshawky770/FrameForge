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
use fixtures::ts;

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track,
    TrackKind,
};
use frameforge_edit_engine::plan_export;
use frameforge_export_engine::{
    CancelToken, ExportExecutor, ReencodeExecutor, SmartRenderExecutor, SyncPlan, SyncRange,
};
use std::path::{Path, PathBuf};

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

/// Decode the (mono) audio of `path` into normalized f32 samples plus the
/// sample rate. Used by the range-boundary tests, which need to know *which
/// source second* is sounding at each output position (the fixture encodes
/// the second index as a tone frequency: 200 Hz + 100 Hz × second).
fn decode_audio_mono(path: &Path) -> (Vec<f32>, u32) {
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

    let mut rate: u32 = 0;
    let mut out: Vec<f32> = Vec::new();
    let mut frame = ffmpeg_next::util::frame::Audio::empty();
    for (stream, pkt) in ictx.packets() {
        if stream.index() != stream_index {
            continue;
        }
        decoder.send_packet(&pkt).ok();
        while decoder.receive_frame(&mut frame).is_ok() {
            if rate == 0 {
                rate = frame.rate();
            }
            let samples = frame.samples();
            match frame.format() {
                Sample::F32(_) => {
                    for b in frame.data(0).as_chunks::<4>().0.iter().take(samples) {
                        out.push(f32::from_ne_bytes(*b));
                    }
                }
                Sample::F64(_) => {
                    for b in frame.data(0).as_chunks::<8>().0.iter().take(samples) {
                        out.push(f64::from_ne_bytes(*b) as f32);
                    }
                }
                Sample::I16(_) => {
                    for b in frame.data(0).as_chunks::<2>().0.iter().take(samples) {
                        out.push(i16::from_ne_bytes(*b) as f32 / 32768.0);
                    }
                }
                Sample::I32(_) => {
                    for b in frame.data(0).as_chunks::<4>().0.iter().take(samples) {
                        out.push(i32::from_ne_bytes(*b) as f32 / 2147483648.0);
                    }
                }
                other => panic!("unsupported decoded sample format: {other:?}"),
            }
        }
    }
    assert!(rate > 0, "no audio frames decoded from {path:?}");
    (out, rate)
}

fn window_bounds(samples: &[f32], rate: u32, t0: f64, t1: f64) -> &[f32] {
    let a = ((t0 * rate as f64) as usize).min(samples.len());
    let b = ((t1 * rate as f64) as usize).min(samples.len()).max(a);
    &samples[a..b]
}

fn window_rms(samples: &[f32], rate: u32, t0: f64, t1: f64) -> f64 {
    let win = window_bounds(samples, rate, t0, t1);
    if win.is_empty() {
        return 0.0;
    }
    (win.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / win.len() as f64).sqrt()
}

/// Dominant tone frequency (Hz) in a window via Goertzel over the fixture's
/// per-second candidates (200..=700 Hz).
fn window_dominant_freq(samples: &[f32], rate: u32, t0: f64, t1: f64) -> u32 {
    let win = window_bounds(samples, rate, t0, t1);
    let mut best = (0u32, f64::MIN);
    for f in [200u32, 300, 400, 500, 600, 700] {
        let w = 2.0 * std::f64::consts::PI * f as f64 / rate as f64;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for &x in win {
            let s = x as f64 + coeff * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
        if power > best.1 {
            best = (f, power);
        }
    }
    best.0
}

fn assert_window_silent(samples: &[f32], rate: u32, t0: f64, t1: f64, what: &str) {
    let rms = window_rms(samples, rate, t0, t1);
    assert!(
        rms < 0.03,
        "{what}: expected silence in [{t0}, {t1}), rms={rms:.4}"
    );
}

fn assert_window_tone(samples: &[f32], rate: u32, t0: f64, t1: f64, freq: u32, what: &str) {
    let rms = window_rms(samples, rate, t0, t1);
    let dom = window_dominant_freq(samples, rate, t0, t1);
    assert!(
        rms > 0.05,
        "{what}: expected tone in [{t0}, {t1}), rms={rms:.4}"
    );
    assert_eq!(
        dom, freq,
        "{what}: expected {freq} Hz in [{t0}, {t1}), dominant={dom} Hz (rms={rms:.4})"
    );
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
    // ~0.5s of inserted silence. The catch-up drop at the range end would
    // discard post-range audio, but the range runs to the end of the
    // stream — there is nothing after it to drop — so the output runs
    // ~0.5s long instead of eating the range tail (source-window sync
    // semantics: the correction applies exactly while the source playhead
    // is inside the range, matching runtime playback).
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
        (control_total - 2.0).abs() < 0.2,
        "control total must stay ~2s: {control_total:.3}"
    );
    assert!(
        synced_total - control_total > 0.35 && synced_total - control_total < 0.65,
        "sync delay at stream end has no post-range audio to catch up on, \
         so the output must run ~0.5s long: synced={synced_total:.3} control={control_total:.3}"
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

/// Regression (late audio start): when the audio stream begins after the
/// video origin, process_audio inserts alignment silence for the gap. The
/// nominal sync clock must include that gap; otherwise a range starting
/// exactly at the first audio sample fires `gap` samples late (after
/// 0.3s of tone that should already be delayed).
#[test]
fn sync_range_at_late_audio_start_fires_at_nominal_position() {
    let dir = temp_dir("latedelay");
    let src = dir.join("src.ts");
    // Audio starts 0.3s after the video origin (shared container clock).
    fixtures::gen_ts_mp2(&src, 120, 0.3);

    let out = dir.join("out.mp4");
    // Range begins exactly at the first audio sample (nominal 0.3s),
    // delayed by +0.5s.
    let sync = SyncPlan {
        global: 0.0,
        ranges: vec![SyncRange {
            start: 0.3,
            end: 2.3,
            offset: 0.5,
        }],
    };
    export(&src, &out, &[(0.0, 4.0)], Some(sync));
    let (samples, rate) = decode_audio_mono(&out);
    let total = samples.len() as f64 / rate as f64;
    eprintln!("late-delay total={total:.3}s rate={rate}");

    // Presented timeline: alignment gap [0, 0.3) + sync silence
    // [0.3, 0.8), so [0.35, 0.75) must still be silent. Without counting
    // the gap in the nominal clock the sync silence starts at 0.6 and the
    // first 0.3s of tone leaks into this window.
    assert_window_silent(
        &samples,
        rate,
        0.35,
        0.75,
        "sync silence at late audio start",
    );
    // Tone resumes right after the inserted silence.
    let rms = window_rms(&samples, rate, 0.85, 1.15);
    assert!(
        rms > 0.05,
        "tone must resume after sync silence in [0.85, 1.15), rms={rms:.4}"
    );
    assert!(
        (4.0..4.7).contains(&total),
        "total duration implausible for late-start sync export: {total:.3}"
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

/// Regression (range-end timing): a positive range offset inserts silence at
/// the range start and must drop its catch-up samples at/after the *source*
/// range end, preserving the range tail. Judging the end event by the
/// presented counter (shifted +0.5s by the inserted silence) fired the drop
/// 0.5s early, deleting the tail of the range instead.
#[test]
fn positive_range_end_preserves_range_tail() {
    let dir = temp_dir("posend");
    let src = dir.join("src.mp4");
    fixtures::gen_av_second_tones(&src, 6).unwrap();

    let out = dir.join("out.mp4");
    let sync = SyncPlan {
        global: 0.0,
        ranges: vec![SyncRange {
            start: 1.0,
            end: 3.0,
            offset: 0.5,
        }],
    };
    export(&src, &out, &[(0.0, 6.0)], Some(sync));
    let (samples, rate) = decode_audio_mono(&out);
    let total = samples.len() as f64 / rate as f64;
    eprintln!("positive-end total={total:.3}s rate={rate}");

    // Delay silence right after the range start (sanity, inset from 1.0).
    assert_window_silent(&samples, rate, 1.05, 1.30, "delay silence at range start");
    // Distinguishing window: output [3.1, 3.4) must still carry the range
    // tail (source second 2 → 400 Hz). The old presented-counter timing
    // dropped the tail and presented source second 3 (500 Hz) here instead.
    assert_window_tone(
        &samples,
        rate,
        3.10,
        3.35,
        400,
        "range tail preserved at end",
    );
    // After the catch-up drop (source [3.0, 3.5) discarded) the nominal
    // timeline resumes: output [3.6, 3.9) is source second 3 (500 Hz).
    assert_window_tone(
        &samples,
        rate,
        3.60,
        3.90,
        500,
        "nominal timeline after range",
    );
    assert!(
        (5.7..6.3).contains(&total),
        "total duration must stay ~6s: {total:.3}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Regression (range-end timing): a negative range offset drops samples at
/// the range start and must insert the restoring silence when the *source*
/// reaches the range end. Judging the restore by the presented counter
/// (retarded by the drop) fired it 0.5s late: post-range audio leaked into
/// the range window and the silence landed after it.
#[test]
fn negative_range_restores_at_range_end() {
    let dir = temp_dir("negend");
    let src = dir.join("src.mp4");
    fixtures::gen_av_second_tones(&src, 6).unwrap();

    let out = dir.join("out.mp4");
    let sync = SyncPlan {
        global: 0.0,
        ranges: vec![SyncRange {
            start: 3.0,
            end: 5.0,
            offset: -0.5,
        }],
    };
    export(&src, &out, &[(0.0, 6.0)], Some(sync));
    let (samples, rate) = decode_audio_mono(&out);
    let total = samples.len() as f64 / rate as f64;
    eprintln!("negative-end total={total:.3}s rate={rate}");

    // Inside the range the audio is advanced: output [3.1, 3.4) is still
    // source second 3 (500 Hz) (head [3.0, 3.5) was dropped).
    assert_window_tone(
        &samples,
        rate,
        3.10,
        3.35,
        500,
        "advanced audio inside range",
    );
    // Distinguishing window: output [4.6, 4.9) must be the restoring
    // silence (source reaches 5.0 at presented 4.5). The old timing
    // presented source second 5 (700 Hz) here and silenced [5.0, 5.5).
    assert_window_silent(&samples, rate, 4.60, 4.90, "restore silence at range end");
    // After the restore the nominal timeline resumes at source second 5.
    assert_window_tone(
        &samples,
        rate,
        5.10,
        5.40,
        700,
        "nominal timeline after range",
    );
    assert!(
        (5.7..6.3).contains(&total),
        "total duration must stay ~6s: {total:.3}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
