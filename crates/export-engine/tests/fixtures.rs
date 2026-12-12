#![allow(dead_code)]
//! Test-only fixture generation using libav (ffmpeg-next), never the CLI.
//!
//! Fixtures plan:
//! - [x] MP4/H.264, GOP=50, generated with libav.
//! - [x] Non-zero start_time.
//! - [x] AAC audio (mono, 48 kHz) via `gen_av`.
//! - [ ] VFR (pending: variable PTS currently trips the MP4 muxer's DTS
//!   monotonicity; needs a proper VFR timebase/encoder setup).
//! - [x] Real .ts with non-zero start_time, MP2 audio, long GOP (`gen_ts_mp2`).

use ffmpeg_next::{codec, format, frame, packet::Packet, Dictionary, Rational};
use std::path::Path;

pub fn gen_video(
    path: &Path,
    frames: usize,
    gop: u32,
    start_time: f64,
    vfr: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    gen_impl(
        path, frames, gop, start_time, vfr, false, None, None, false, None, None, false,
    )
}

pub fn gen_video_profile(
    path: &Path,
    frames: usize,
    gop: u32,
    profile: &str,
    level: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    gen_impl(
        path,
        frames,
        gop,
        0.0,
        false,
        false,
        Some(profile),
        Some(level),
        false,
        None,
        None,
        false,
    )
}

pub fn gen_av(
    path: &Path,
    frames: usize,
    gop: u32,
    start_time: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    gen_impl(
        path, frames, gop, start_time, false, true, None, None, false, None, None, false,
    )
}

/// Like [`gen_av`] but the audio tone frequency steps once per second
/// (200 Hz + 100 Hz × second index, phase-continuous), so a test can tell
/// *which source second* is sounding at any output position. 30 fps video;
/// rendered length is `seconds` seconds.
pub fn gen_av_second_tones(path: &Path, seconds: usize) -> Result<(), Box<dyn std::error::Error>> {
    gen_impl(
        path,
        seconds * 30,
        50,
        0.0,
        false,
        true,
        None,
        None,
        false,
        None,
        None,
        true,
    )
}

pub fn gen_ts_video(
    path: &Path,
    frames: usize,
    gop: u32,
    start_time: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    ffmpeg_next::init()?;
    ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);
    let mut octx = ffmpeg_next::format::output_as(path, "mpegts")?;

    let codec = ffmpeg_next::codec::encoder::find(ffmpeg_next::codec::Id::H264)
        .ok_or("no H.264 encoder")?;
    let mut ost = octx.add_stream(codec)?;
    let enc_ctx = ffmpeg_next::codec::Context::new_with_codec(codec);
    let mut enc = enc_ctx.encoder().video()?;
    enc.set_width(320);
    enc.set_height(240);
    enc.set_format(ffmpeg_next::format::Pixel::YUV420P);
    enc.set_frame_rate(Some(ffmpeg_next::Rational(30, 1)));
    enc.set_time_base(ffmpeg_next::Rational(1, 90000));
    // No GLOBAL_HEADER -> Annex B packets for TS muxer.
    let mut opts = ffmpeg_next::Dictionary::new();
    opts.set("preset", "ultrafast");
    opts.set("crf", "23");
    opts.set("g", &gop.to_string());
    let mut opened = enc.open_with(opts)?;
    ost.set_parameters(&opened);
    ost.set_time_base(ffmpeg_next::Rational(1, 90000));
    let video_stream_index = ost.index();
    let _ = ost;

    octx.write_header()?;

    let mut video = ffmpeg_next::frame::Video::new(ffmpeg_next::format::Pixel::YUV420P, 320, 240);
    let step: i64 = 3000; // 30 fps at 1/90000
    let base = if start_time > 0.0 {
        (start_time * 90000.0) as i64
    } else {
        0
    };
    for i in 0..frames {
        let y = video.data_mut(0);
        for (j, b) in y.iter_mut().enumerate() {
            *b = ((i * 8 + j / 16) % 255) as u8;
        }
        for plane in 1..3 {
            for b in video.data_mut(plane).iter_mut() {
                *b = 128;
            }
        }
        video.set_pts(Some(base + (i as i64) * step));
        opened.send_frame(&video)?;
        let mut pkt = ffmpeg_next::packet::Packet::empty();
        while opened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(video_stream_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }
    opened.send_eof()?;
    let mut pkt = ffmpeg_next::packet::Packet::empty();
    while opened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(video_stream_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx)?;
    }
    octx.write_trailer()?;
    Ok(())
}

pub fn gen_video_open_gop(
    path: &Path,
    frames: usize,
    gop: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    gen_impl(
        path,
        frames,
        gop,
        0.0,
        false,
        false,
        None,
        None,
        true,
        Some("fast"),
        Some("open-gop=1:bframes=3:weightp=1"),
        false,
    )
}

pub fn gen_video_fast(
    path: &Path,
    frames: usize,
    gop: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    gen_impl(
        path,
        frames,
        gop,
        0.0,
        false,
        false,
        Some("baseline"),
        Some("1.3"),
        false,
        Some("fast"),
        Some("weightp=0:weightb=0:bframes=0"),
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn gen_impl(
    path: &Path,
    frames: usize,
    gop: u32,
    start_time: f64,
    vfr: bool,
    with_audio: bool,
    profile: Option<&str>,
    level: Option<&str>,
    open_gop: bool,
    preset: Option<&str>,
    x264_params: Option<&str>,
    second_tones: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    ffmpeg_next::init()?;
    ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);
    let mut octx = format::output_as(path, "mp4")?;

    let codec = codec::encoder::find(codec::Id::H264).ok_or("no H.264 encoder")?;
    let mut ost = octx.add_stream(codec)?;
    let enc_ctx = codec::Context::new_with_codec(codec);
    let mut enc = enc_ctx.encoder().video()?;
    enc.set_width(320);
    enc.set_height(240);
    enc.set_format(format::Pixel::YUV420P);
    enc.set_frame_rate(Some(Rational(30, 1)));
    enc.set_time_base(Rational(1, 15360));
    enc.set_flags(ffmpeg_next::codec::Flags::GLOBAL_HEADER);

    let mut opts = Dictionary::new();
    opts.set(
        "preset",
        preset.unwrap_or(if open_gop { "fast" } else { "ultrafast" }),
    );
    opts.set("crf", "23");
    let g = gop.to_string();
    opts.set("g", &g);
    if let Some(x) = x264_params {
        opts.set("x264-params", x);
    }
    if let Some(p) = profile {
        opts.set("profile", p);
    }
    if let Some(l) = level {
        opts.set("level", l);
    }
    let mut opened = enc.open_with(opts)?;
    ost.set_parameters(&opened);
    ost.set_time_base(Rational(1, 15360));
    let video_stream_index = ost.index();
    let _ = ost;

    let mut audio_stream_index: Option<usize> = None;
    let mut audio_opened = None;
    if with_audio {
        let acodec = codec::encoder::find(codec::Id::AAC).ok_or("no AAC encoder")?;
        let mut aost = octx.add_stream(acodec)?;
        let aenc_ctx = codec::Context::new_with_codec(acodec);
        let mut aenc = aenc_ctx.encoder().audio()?;
        aenc.set_rate(48000);
        aenc.set_channels(1);
        aenc.set_channel_layout(ffmpeg_next::channel_layout::ChannelLayout::MONO);
        aenc.set_format(ffmpeg_next::format::Sample::F32(
            ffmpeg_next::format::sample::Type::Packed,
        ));
        aenc.set_time_base(Rational(1, 48000));
        let aopened = aenc.open_with(Dictionary::new())?;
        aost.set_parameters(&aopened);
        aost.set_time_base(Rational(1, 48000));
        let idx = aost.index();
        let _ = aost;
        audio_stream_index = Some(idx);
        audio_opened = Some(aopened);
    }

    octx.write_header()?;

    let mut video = frame::Video::new(format::Pixel::YUV420P, 320, 240);
    let step: i64 = 512; // 30 fps at 1/15360
    let base = if start_time > 0.0 {
        (start_time * 15360.0) as i64
    } else {
        0
    };
    for i in 0..frames {
        let y = video.data_mut(0);
        for (j, b) in y.iter_mut().enumerate() {
            *b = ((i * 8 + j / 16) % 255) as u8;
        }
        for plane in 1..3 {
            let d = video.data_mut(plane);
            for b in d.iter_mut() {
                *b = 128;
            }
        }
        let pts = base
            + if vfr && i % 3 == 0 {
                (i as i64) * step * 2
            } else {
                (i as i64) * step
            };
        video.set_pts(Some(pts));
        opened.send_frame(&video)?;
        let mut pkt = Packet::empty();
        while opened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(video_stream_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }

    if let (Some(astream_index), Some(mut aopened)) =
        (audio_stream_index.take(), audio_opened.take())
    {
        let mut sample_pts: i64 = 0;
        let mut tone_phase: f64 = 0.0;
        let duration_frames = (frames as f64 / 30.0).ceil() as usize;
        let total_samples = duration_frames * 48000;
        let mut encoded = 0usize;
        while encoded < total_samples {
            let mut audio = frame::Audio::new(
                ffmpeg_next::format::Sample::F32(ffmpeg_next::format::sample::Type::Packed),
                1024,
                ffmpeg_next::channel_layout::ChannelLayout::MONO,
            );
            audio.set_rate(48000);
            let samples = audio.samples();
            let data = audio.data_mut(0);
            let samples_slice =
                unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr() as *mut f32, samples) };
            for (i, s) in samples_slice.iter_mut().enumerate() {
                let t = (sample_pts + i as i64) as f32 / 48000.0;
                if second_tones {
                    let freq = 200.0 + 100.0 * t.floor() as f64;
                    tone_phase += 2.0 * std::f64::consts::PI * freq / 48000.0;
                    *s = tone_phase.sin() as f32 * 0.2;
                } else {
                    *s = (t * 440.0 * 2.0 * std::f32::consts::PI).sin() * 0.2;
                }
            }
            audio.set_pts(Some(sample_pts));
            sample_pts += samples as i64;
            encoded += samples;
            aopened.send_frame(&audio)?;
            let mut pkt = Packet::empty();
            while aopened.receive_packet(&mut pkt).is_ok() {
                pkt.set_stream(astream_index);
                pkt.set_position(-1);
                pkt.write_interleaved(&mut octx)?;
            }
        }
        aopened.send_eof()?;
        let mut pkt = Packet::empty();
        while aopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(astream_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }

    opened.send_eof()?;
    let mut pkt = Packet::empty();
    while opened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(video_stream_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx)?;
    }
    octx.write_trailer()?;
    Ok(())
}

/// Generate a .ts with H.264 video starting at absolute 1.4s and mono MP2
/// sine audio starting `audio_late` seconds *after* the video. Audio and
/// video share the container clock (as in real TS captures), so the late
/// audio start is genuine presentation offset, not container noise.
pub fn gen_ts_mp2(path: &Path, frames: usize, audio_late: f64) {
    use ffmpeg_next::{codec, format, frame, packet::Packet, Dictionary, Rational};
    ffmpeg_next::init().unwrap();
    ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);
    let mut octx = format::output_as(path, "mpegts").unwrap();

    // Video: H.264, tb 1/90000, base pts 1.4s.
    let vcodec = codec::encoder::find(codec::Id::H264).expect("H264 encoder");
    let mut vost = octx.add_stream(vcodec).unwrap();
    let venc_ctx = codec::Context::new_with_codec(vcodec);
    let mut venc = venc_ctx.encoder().video().unwrap();
    venc.set_width(320);
    venc.set_height(240);
    venc.set_format(format::Pixel::YUV420P);
    venc.set_frame_rate(Some(Rational(30, 1)));
    venc.set_time_base(Rational(1, 90000));
    let mut vopts = Dictionary::new();
    vopts.set("preset", "ultrafast");
    vopts.set("crf", "23");
    vopts.set("g", "50");
    let mut vopened = venc.open_with(vopts).unwrap();
    vost.set_parameters(&vopened);
    vost.set_time_base(Rational(1, 90000));
    let video_index = vost.index();
    let _ = vost;

    // Audio: MP2 mono 48kHz. The MPEG-TS muxer stamps every stream at
    // tb 1/90000, so the encoder and output stream must use that tb and
    // frame pts must be expressed in 1/90000 ticks — declaring 1/48000
    // here makes the muxer misinterpret the ticks and shifts the audio
    // by the 90000/48000 ratio.
    let acodec = codec::encoder::find(codec::Id::MP2).expect("MP2 encoder");
    let mut aost = octx.add_stream(acodec).unwrap();
    let aenc_ctx = codec::Context::new_with_codec(acodec);
    let mut aenc = aenc_ctx.encoder().audio().unwrap();
    aenc.set_rate(48000);
    aenc.set_channels(1);
    aenc.set_channel_layout(ffmpeg_next::channel_layout::ChannelLayout::MONO);
    aenc.set_format(format::Sample::I16(format::sample::Type::Packed));
    aenc.set_time_base(Rational(1, 90000));
    let mut aopened = aenc.open_with(Dictionary::new()).unwrap();
    aost.set_parameters(&aopened);
    aost.set_time_base(Rational(1, 90000));
    let audio_index = aost.index();
    let _ = aost;
    let audio_frame_size = aopened.frame_size().max(1) as usize;

    octx.write_header().unwrap();

    let video_base: i64 = (1.4 * 90000.0) as i64;
    let mut video = frame::Video::new(format::Pixel::YUV420P, 320, 240);
    for i in 0..frames {
        for (j, b) in video.data_mut(0).iter_mut().enumerate() {
            *b = ((i * 8 + j / 16) % 255) as u8;
        }
        for plane in 1..3 {
            video.data_mut(plane).fill(128);
        }
        video.set_pts(Some(video_base + (i as i64) * 3000));
        vopened.send_frame(&video).unwrap();
        let mut pkt = Packet::empty();
        while vopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(video_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx).unwrap();
        }
    }

    // Frame pts in 1/90000 ticks: base tick + samples * 90000/48000.
    let audio_base: i64 = ((1.4 + audio_late) * 90000.0) as i64;
    let total_samples = (frames as f64 / 30.0) as i64 * 48000;
    let mut sample_pts: i64 = 0;
    while sample_pts < total_samples {
        let n = audio_frame_size.min((total_samples - sample_pts) as usize);
        let mut audio = frame::Audio::new(
            format::Sample::I16(format::sample::Type::Packed),
            n,
            ffmpeg_next::channel_layout::ChannelLayout::MONO,
        );
        audio.set_rate(48000);
        let data = audio.data_mut(0);
        let slice = unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr() as *mut i16, n) };
        for (i, s) in slice.iter_mut().enumerate() {
            let t = (sample_pts + i as i64) as f64 / 48000.0;
            *s = ((t * 440.0 * 2.0 * std::f64::consts::PI).sin() * 0.2 * 32767.0) as i16;
        }
        audio.set_pts(Some(audio_base + sample_pts * 90000 / 48000));
        sample_pts += n as i64;
        aopened.send_frame(&audio).unwrap();
        let mut pkt = Packet::empty();
        while aopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(audio_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx).unwrap();
        }
    }
    vopened.send_eof().unwrap();
    let mut pkt = Packet::empty();
    while vopened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(video_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx).unwrap();
    }
    aopened.send_eof().unwrap();
    let mut pkt = Packet::empty();
    while aopened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(audio_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx).unwrap();
    }
    octx.write_trailer().unwrap();
}

pub fn tb() -> frameforge_core_types::Timebase {
    frameforge_core_types::Timebase::new(1, 1_000_000)
}

pub fn ts(s: f64) -> frameforge_core_types::Timestamp {
    frameforge_core_types::Timestamp::from_seconds(s, tb())
}

pub fn make_edl(
    path: &Path,
    start: f64,
    end: f64,
    mode: frameforge_core_types::ExportMode,
) -> frameforge_core_types::Edl {
    use frameforge_core_types::{
        Clip, Container, Edl, ExportSettings, Segment, SourceId, TimeRange, Track, TrackKind,
    };
    Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: path.to_path_buf(),
            segments: vec![Segment {
                range: TimeRange::new(ts(start), ts(end)),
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
            mode,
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
            destination: std::path::PathBuf::new(),
        },
    }
}

pub fn make_edl_streamcopy(path: &Path, start: f64, end: f64) -> frameforge_core_types::Edl {
    make_edl(
        path,
        start,
        end,
        frameforge_core_types::ExportMode::StreamCopy,
    )
}

pub fn make_edl_reencode(path: &Path, start: f64, end: f64) -> frameforge_core_types::Edl {
    make_edl(
        path,
        start,
        end,
        frameforge_core_types::ExportMode::Reencode,
    )
}
