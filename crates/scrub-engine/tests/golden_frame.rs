//! Hermetic seek-consistency ("golden frame") tests.
//!
//! A small deterministic synthetic video is generated at test time with the
//! ffmpeg-next encoder API (same pattern as export-engine's `fixtures::gen_video`),
//! then frames are decoded through two different seek paths. Cross-path frame
//! bytes and hashes must be identical. No external media corpus and no magic
//! golden constants: the expected hash is recorded from a first decode in the
//! same run and compared against a later decode. Generation or decode
//! failure fails the test — nothing is silently skipped.

use frameforge_core_types::{Timebase, Timestamp};
use frameforge_media_probe::build_keyframe_index;
use frameforge_scrub_engine::{DecodedFrame, ScrubSession};
use std::path::{Path, PathBuf};

/// Generate a deterministic 90-frame (3s @ 30fps) 320x240 H.264 MP4.
fn gen_synthetic_video(path: &Path) {
    use ffmpeg_next::{codec, format, frame, packet::Packet, Dictionary, Rational};
    ffmpeg_next::init().expect("ffmpeg init");
    ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);
    let mut octx = format::output_as(path, "mp4").expect("output_as mp4");
    let codec = codec::encoder::find(codec::Id::H264).expect("no H.264 encoder");
    let mut ost = octx.add_stream(codec).expect("add stream");
    let enc_ctx = codec::Context::new_with_codec(codec);
    let mut enc = enc_ctx.encoder().video().expect("video encoder");
    enc.set_width(320);
    enc.set_height(240);
    enc.set_format(format::Pixel::YUV420P);
    enc.set_frame_rate(Some(Rational(30, 1)));
    enc.set_time_base(Rational(1, 15360));
    enc.set_flags(ffmpeg_next::codec::Flags::GLOBAL_HEADER);
    let mut opts = Dictionary::new();
    opts.set("preset", "ultrafast");
    opts.set("crf", "23");
    opts.set("g", "30");
    let mut opened = enc.open_with(opts).expect("open encoder");
    ost.set_parameters(&opened);
    ost.set_time_base(Rational(1, 15360));
    let video_stream_index = ost.index();
    drop(ost);
    octx.write_header().expect("write header");

    let mut video = frame::Video::new(format::Pixel::YUV420P, 320, 240);
    for i in 0..90i64 {
        for (j, b) in video.data_mut(0).iter_mut().enumerate() {
            *b = ((i * 8 + (j / 16) as i64) % 255) as u8;
        }
        for plane in 1..3 {
            video.data_mut(plane).fill(128);
        }
        video.set_pts(Some(i * 512)); // 30 fps at tb 1/15360
        opened.send_frame(&video).expect("send frame");
        let mut pkt = Packet::empty();
        while opened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(video_stream_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx).expect("write packet");
        }
    }
    opened.send_eof().expect("send eof");
    let mut pkt = Packet::empty();
    while opened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(video_stream_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx).expect("write packet");
    }
    octx.write_trailer().expect("write trailer");
}

fn temp_video(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ff_golden_{tag}_{}.mp4", std::process::id()));
    let _ = std::fs::remove_file(&path);
    gen_synthetic_video(&path);
    assert!(
        path.exists(),
        "synthetic video must be generated at {path:?}"
    );
    path
}

fn ts(seconds: f64) -> Timestamp {
    Timestamp::from_seconds(seconds, Timebase::new(1, 1_000_000))
}

/// Decode the frame at `target` via `seek_to_file` or via explicit
/// `open_file` + `seek`. Panics if no frame is produced.
fn decode_at(path: &Path, target: Timestamp, via_open_seek: bool) -> DecodedFrame {
    let mut session = ScrubSession::new();
    let result = if via_open_seek {
        session.open_file(path).expect("open_file");
        session.seek(target).expect("seek")
    } else {
        session.seek_to_file(path, target).expect("seek_to_file")
    };
    assert!(!result.cancelled, "seek must not be cancelled");
    result.frame.expect("seek must produce a decoded frame")
}

/// Identical seek targets via two different paths must yield identical bytes.
#[test]
fn golden_frame_test() {
    let path = temp_video("golden");
    for target_sec in [0.0f64, 1.0] {
        let first = decode_at(&path, ts(target_sec), false);
        assert_eq!((first.width, first.height), (320, 240));
        let first_hash = compute_frame_hash(&first.data);
        assert!(!first.data.is_empty(), "decoded frame must have pixel data");
        assert!(
            (first.pts.to_seconds() - target_sec).abs() < 0.05,
            "frame pts {} not at target {target_sec}s",
            first.pts.to_seconds()
        );

        let second = decode_at(&path, ts(target_sec), true);
        assert_eq!(
            second.data, first.data,
            "cross-path frames must be byte-identical"
        );
        assert_eq!(
            compute_frame_hash(&second.data),
            first_hash,
            "cross-path frame hashes must match"
        );
        assert_eq!((second.width, second.height), (first.width, first.height));
    }
    let _ = std::fs::remove_file(&path);
}

/// Keyframe index over the generated file is non-empty, sorted, and the
/// binary-search helpers bracket the seek target.
#[test]
fn keyframe_index_test() {
    let path = temp_video("kf");
    let idx = build_keyframe_index(&path).expect("keyframe index should build");
    assert!(
        !idx.entries.is_empty(),
        "generated video must have keyframes"
    );
    for w in idx.entries.windows(2) {
        assert!(
            w[0].pts.to_seconds() <= w[1].pts.to_seconds(),
            "keyframe entries must be sorted"
        );
    }
    let target = ts(1.0);
    let latest = idx
        .latest_keyframe_at_or_before(&target)
        .expect("a keyframe at or before 1s");
    assert!(latest.pts.to_seconds() <= 1.0 + 1e-9);
    let first = idx
        .first_keyframe_at_or_after(&target)
        .expect("a keyframe at or after 1s");
    assert!(first.pts.to_seconds() >= 1.0 - 1e-9);
    assert!(latest.pts.to_seconds() <= first.pts.to_seconds());
    let _ = std::fs::remove_file(&path);
}

/// Seeking to the same PTS in two independent sessions is deterministic.
#[test]
fn seek_consistency_test() {
    let path = temp_video("seek");
    let target = ts(1.0);
    let f1 = decode_at(&path, target, false);
    let f2 = decode_at(&path, target, false);
    assert_eq!(f1.data, f2.data, "same PTS must produce identical frames");
    assert_eq!(compute_frame_hash(&f1.data), compute_frame_hash(&f2.data));
    assert_eq!((f1.width, f1.height), (f2.width, f2.height));
    assert_eq!(f1.pts, f2.pts);
    let _ = std::fs::remove_file(&path);
}

fn compute_frame_hash(data: &[u8]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}
