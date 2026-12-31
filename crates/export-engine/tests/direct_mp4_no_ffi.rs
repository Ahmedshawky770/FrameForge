//! Test: direct Smart Render export to .mp4 without intermediate MKV and
//! without spawning an external ffmpeg CLI.
//!
//! This is the test-from-plan: it verifies that the direct MP4 write path
//! (resolve_render_container -> write_header_with -> write_trailer, no
//! remux_copy) produces a valid, decodable, A/V-synced MP4 for both:
//!   (a) a B-frame source (H.264 with bframes > 0)
//!   (b) a real Annex-B .ts source with MP2 audio and non-zero start_time
//!
//! Asserts:
//!   - zero libav decode errors on the output
//!   - first video packet is a keyframe (NAL type 5)
//!   - monotonic DTS per stream
//!   - all sample sizes non-zero
//!   - |video_start - audio_start| <= 1 audio frame
//!   - |video_end - audio_end|   <= 1 audio frame
//!
//! On failure prints: error text, first 6 bytes of first packets,
//! extradata format and first byte, codec_tag.

use ffmpeg_next::{codec, format, format::sample::Type, frame, media, packet::Packet, Rational};
use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ItemId, Segment, SourceId, TimeRange, TimelineItem, Track,
    TrackKind,
};
use frameforge_edit_engine::plan_export;
use frameforge_export_engine::{CancelToken, ExportExecutor, SmartRenderExecutor};
use std::path::Path;

fn ffmpeg_available() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Generate an MP4 with H.264 + B-frames + AAC audio via libav (no CLI).
fn gen_bframe_mp4(path: &Path, frames: usize, gop: u32) -> Result<(), Box<dyn std::error::Error>> {
    ffmpeg_next::init()?;
    ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);

    let mut octx = format::output_as(path, "mp4")?;

    let vcodec = codec::encoder::find(codec::Id::H264).ok_or("no H.264 encoder")?;
    let mut vost = octx.add_stream(vcodec)?;
    let venc_ctx = codec::Context::new_with_codec(vcodec);
    let mut venc = venc_ctx.encoder().video()?;
    venc.set_width(320);
    venc.set_height(240);
    venc.set_format(format::Pixel::YUV420P);
    venc.set_frame_rate(Some(Rational(30, 1)));
    venc.set_time_base(Rational(1, 15360));
    venc.set_flags(ffmpeg_next::codec::Flags::GLOBAL_HEADER);

    let mut vopts = ffmpeg_next::Dictionary::new();
    vopts.set("preset", "ultrafast");
    vopts.set("crf", "23");
    vopts.set("g", &gop.to_string());
    vopts.set("bframes", "3");
    let mut vopened = venc.open_with(vopts)?;
    vost.set_parameters(&vopened);
    vost.set_time_base(Rational(1, 15360));
    let video_index = vost.index();

    let acodec = codec::encoder::find(codec::Id::AAC).ok_or("no AAC encoder")?;
    let mut aost = octx.add_stream(acodec)?;
    let aenc_ctx = codec::Context::new_with_codec(acodec);
    let mut aenc = aenc_ctx.encoder().audio()?;
    aenc.set_rate(48000);
    aenc.set_channels(1);
    aenc.set_channel_layout(ffmpeg_next::channel_layout::ChannelLayout::MONO);
    aenc.set_format(format::Sample::F32(Type::Planar));
    aenc.set_time_base(Rational(1, 48000));
    let mut aopened = aenc.open_with(ffmpeg_next::Dictionary::new())?;
    aost.set_parameters(&aopened);
    aost.set_time_base(Rational(1, 48000));
    let audio_index = aost.index();

    octx.write_header()?;

    let step: i64 = 512; // 30fps at 1/15360
    let mut video = frame::Video::new(format::Pixel::YUV420P, 320, 240);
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
        video.set_pts(Some((i as i64) * step));
        vopened.send_frame(&video)?;
        let mut pkt = Packet::empty();
        while vopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(video_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }

    let total_samples = (frames as f64 / 30.0).ceil() as i64 * 48000;
    let mut sample_pts: i64 = 0;
    while sample_pts < total_samples {
        let n = 1024i64.min(total_samples - sample_pts);
        let mut audio = frame::Audio::new(
            format::Sample::F32(Type::Planar),
            n as usize,
            ffmpeg_next::channel_layout::ChannelLayout::MONO,
        );
        audio.set_rate(48000);
        let data = audio.data_mut(0);
        let slice =
            unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr() as *mut f32, n as usize) };
        for (i, s) in slice.iter_mut().enumerate() {
            let t = (sample_pts + i as i64) as f32 / 48000.0;
            *s = (t * 440.0 * 2.0 * std::f32::consts::PI).sin() * 0.2;
        }
        audio.set_pts(Some(sample_pts));
        sample_pts += n;
        aopened.send_frame(&audio)?;
        let mut pkt = Packet::empty();
        while aopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(audio_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }

    vopened.send_eof()?;
    let mut pkt = Packet::empty();
    while vopened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(video_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx)?;
    }
    aopened.send_eof()?;
    let mut pkt = Packet::empty();
    while aopened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(audio_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx)?;
    }
    octx.write_trailer()?;
    Ok(())
}

/// Generate a .ts with H.264 (Annex-B) + MP2 audio, non-zero start_time.
fn gen_ts_annexb(path: &Path, frames: usize) -> Result<(), Box<dyn std::error::Error>> {
    ffmpeg_next::init()?;
    ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);

    let mut octx = format::output_as(path, "mpegts")?;

    let vcodec = codec::encoder::find(codec::Id::H264).ok_or("no H.264 encoder")?;
    let mut vost = octx.add_stream(vcodec)?;
    let venc_ctx = codec::Context::new_with_codec(vcodec);
    let mut venc = venc_ctx.encoder().video()?;
    venc.set_width(320);
    venc.set_height(240);
    venc.set_format(format::Pixel::YUV420P);
    venc.set_frame_rate(Some(Rational(30, 1)));
    venc.set_time_base(Rational(1, 90000));
    // No GLOBAL_HEADER -> Annex B packets for TS muxer.
    let mut vopts = ffmpeg_next::Dictionary::new();
    vopts.set("preset", "ultrafast");
    vopts.set("crf", "23");
    vopts.set("g", "50");
    let mut vopened = venc.open_with(vopts)?;
    vost.set_parameters(&vopened);
    vost.set_time_base(Rational(1, 90000));
    let video_index = vost.index();

    let acodec = codec::encoder::find(codec::Id::MP2).ok_or("no MP2 encoder")?;
    let mut aost = octx.add_stream(acodec)?;
    let aenc_ctx = codec::Context::new_with_codec(acodec);
    let mut aenc = aenc_ctx.encoder().audio()?;
    aenc.set_rate(48000);
    aenc.set_channels(1);
    aenc.set_channel_layout(ffmpeg_next::channel_layout::ChannelLayout::MONO);
    aenc.set_format(format::Sample::I16(Type::Packed));
    aenc.set_time_base(Rational(1, 90000));
    let mut aopened = aenc.open_with(ffmpeg_next::Dictionary::new())?;
    aost.set_parameters(&aopened);
    aost.set_time_base(Rational(1, 90000));
    let audio_index = aost.index();

    octx.write_header()?;

    let video_base: i64 = (1.4 * 90000.0) as i64; // 1.4s
    let mut video = frame::Video::new(format::Pixel::YUV420P, 320, 240);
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
        video.set_pts(Some(video_base + (i as i64) * 3000));
        vopened.send_frame(&video)?;
        let mut pkt = Packet::empty();
        while vopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(video_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }

    let audio_base: i64 = ((1.4 + 0.05) * 90000.0) as i64; // audio starts 50ms after video
    let total_samples = (frames as f64 / 30.0) as i64 * 48000;
    let mut sample_pts: i64 = 0;
    let audio_frame_size = aopened.frame_size().max(1) as i64;
    while sample_pts < total_samples {
        let n = audio_frame_size.min(total_samples - sample_pts);
        let mut audio = frame::Audio::new(
            format::Sample::I16(Type::Packed),
            n as usize,
            ffmpeg_next::channel_layout::ChannelLayout::MONO,
        );
        audio.set_rate(48000);
        let data = audio.data_mut(0);
        let slice =
            unsafe { std::slice::from_raw_parts_mut(data.as_mut_ptr() as *mut i16, n as usize) };
        for (i, s) in slice.iter_mut().enumerate() {
            let t = (sample_pts + i as i64) as f64 / 48000.0;
            *s = ((t * 440.0 * 2.0 * std::f64::consts::PI).sin() * 0.2 * 32767.0) as i16;
        }
        audio.set_pts(Some(audio_base + sample_pts * 90000 / 48000));
        sample_pts += n;
        aopened.send_frame(&audio)?;
        let mut pkt = Packet::empty();
        while aopened.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(audio_index);
            pkt.set_position(-1);
            pkt.write_interleaved(&mut octx)?;
        }
    }

    vopened.send_eof()?;
    let mut pkt = Packet::empty();
    while vopened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(video_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx)?;
    }
    aopened.send_eof()?;
    let mut pkt = Packet::empty();
    while aopened.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(audio_index);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx)?;
    }
    octx.write_trailer()?;
    Ok(())
}

/// Build an EDL for stream-copy export of a single source range.
#[allow(clippy::type_complexity)]
fn make_edl_streamcopy(src: &Path, start: f64, end: f64) -> Edl {
    let tb = frameforge_core_types::Timebase::new(1, 1_000_000);
    let ts = |s: f64| frameforge_core_types::Timestamp::from_seconds(s, tb);
    let segments = vec![Segment {
        range: TimeRange::new(ts(start), ts(end)),
        source_id: SourceId(1),
    }];

    let video_items = vec![TimelineItem {
        id: ItemId::default(),
        source_id: SourceId(1),
        name: "clip".into(),
        path: src.to_path_buf(),
        source_range: TimeRange::new(ts(start), ts(end)),
        timeline_start: ts(0.0),
        track_index: 0,
        transition_in: None,
        transition_out: None,
        volume: 1.0,
        opacity: 1.0,
        enabled: true,
        locked: false,
    }];

    Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: src.to_path_buf(),
            segments,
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
                items: video_items,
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
        export: frameforge_core_types::ExportSettings {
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
            destination: Path::new("/tmp").to_path_buf(),
        },
    }
}

/// Decode the output and count libav decode errors.
fn decode_errors(path: &Path) -> usize {
    let mut ictx = match format::input(path) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("decode_errors: cannot open output {}: {e}", path.display());
            return usize::MAX;
        }
    };
    let video_stream = match ictx
        .streams()
        .find(|s| s.parameters().medium() == media::Type::Video)
    {
        Some(s) => s,
        None => {
            eprintln!("decode_errors: no video stream in {}", path.display());
            return usize::MAX;
        }
    };
    let dec_ctx = match codec::Context::from_parameters(video_stream.parameters().clone()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("decode_errors: decoder context failed: {e}");
            return usize::MAX;
        }
    };
    let mut dec = match dec_ctx.decoder().video() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("decode_errors: decoder video failed: {e}");
            return usize::MAX;
        }
    };
    let _ = dec.set_parameters(video_stream.parameters());

    let mut errors = 0;
    let mut frame = ffmpeg_next::util::frame::Video::empty();
    for (stream, pkt) in ictx.packets() {
        if stream.parameters().medium() != media::Type::Video {
            continue;
        }
        if let Err(e) = dec.send_packet(&pkt) {
            if !matches!(e, ffmpeg_next::Error::Eof) {
                errors += 1;
                eprintln!("decode_errors: send_packet error on packet: {e}");
            }
        }
        while dec.receive_frame(&mut frame).is_ok() {}
    }
    let _ = dec.send_eof();
    while dec.receive_frame(&mut frame).is_ok() {}
    errors
}

/// Get first packet diagnostics for a stream.
fn first_packet_diag(
    path: &Path,
    medium: media::Type,
) -> (Option<Vec<u8>>, Option<u32>, Option<u8>) {
    let mut ictx = match format::input(path) {
        Ok(i) => i,
        Err(_) => return (None, None, None),
    };
    let stream = match ictx.streams().find(|s| s.parameters().medium() == medium) {
        Some(s) => s,
        None => return (None, None, None),
    };
    let codec_tag = unsafe { (*stream.parameters().as_ptr()).codec_tag };
    let extradata = unsafe {
        let ptr = stream.parameters().as_ptr();
        let extra = (*ptr).extradata;
        let extra_size = (*ptr).extradata_size;
        if extra.is_null() || extra_size == 0 {
            None
        } else {
            Some(std::slice::from_raw_parts(extra, extra_size as usize).to_vec())
        }
    };
    let mut first_data = None;
    for (stream, pkt) in ictx.packets() {
        if stream.parameters().medium() == medium {
            first_data = Some(pkt.data().unwrap_or(&[]).to_vec());
            break;
        }
    }
    (
        first_data,
        Some(codec_tag),
        extradata.map(|e| e.first().copied().unwrap_or(0)),
    )
}

/// Check DTS monotonicity and get start/end times for a stream.
fn dts_info(path: &Path, medium: media::Type) -> Vec<f64> {
    let mut ictx = match format::input(path) {
        Ok(i) => i,
        Err(_) => return Vec::new(),
    };
    let tb = match ictx.streams().find(|s| s.parameters().medium() == medium) {
        Some(s) => s.time_base(),
        None => return Vec::new(),
    };
    let tb_sec = tb.0 as f64 / tb.1 as f64;
    let mut dts_vals = Vec::new();
    for (stream, pkt) in ictx.packets() {
        if stream.parameters().medium() == medium {
            if let Some(dts) = pkt.dts() {
                dts_vals.push(dts as f64 * tb_sec);
            }
        }
    }
    dts_vals
}

/// Check first packet is a keyframe (NAL type 5 for H.264 Annex B or AVCC).
fn first_is_keyframe(path: &Path) -> bool {
    let mut ictx = match format::input(path) {
        Ok(i) => i,
        Err(_) => return false,
    };
    let stream = match ictx
        .streams()
        .find(|s| s.parameters().medium() == media::Type::Video)
    {
        Some(s) => s,
        None => return false,
    };
    let extradata = unsafe {
        let ptr = stream.parameters().as_ptr();
        let extra = (*ptr).extradata;
        let extra_size = (*ptr).extradata_size;
        if extra.is_null() || extra_size == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(extra, extra_size as usize).to_vec()
        }
    };
    let is_avcc = !extradata.is_empty() && extradata[0] == 0x01;

    for (stream, pkt) in ictx.packets() {
        if stream.parameters().medium() != media::Type::Video {
            continue;
        }
        let data = pkt.data().unwrap_or(&[]);
        if is_avcc {
            // AVCC: length-prefixed NAL units
            let mut i = 0;
            while i + 4 <= data.len() {
                let len =
                    u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
                if len == 0 || i + 4 + len > data.len() {
                    break;
                }
                let nal_type = data[i + 4] & 0x1f;
                if nal_type == 5 {
                    return true;
                }
                if nal_type == 1 || nal_type == 2 || nal_type == 3 || nal_type == 4 {
                    return false;
                }
                i += 4 + len;
            }
        } else {
            // Annex B: start codes
            let mut i = 0;
            while i < data.len() {
                let sc_len = if i + 4 <= data.len() && data[i..i + 4] == [0, 0, 0, 1] {
                    4
                } else if i + 3 <= data.len() && data[i..i + 3] == [0, 0, 1] {
                    3
                } else {
                    i += 1;
                    continue;
                };
                let nal_start = i + sc_len;
                let mut j = nal_start;
                while j < data.len() {
                    if j + 3 <= data.len()
                        && (data[j..j + 3] == [0, 0, 1] || data[j..j + 4] == [0, 0, 0, 1])
                    {
                        break;
                    }
                    j += 1;
                }
                if nal_start < data.len() {
                    let nal_type = data[nal_start] & 0x1f;
                    if nal_type == 5 {
                        return true;
                    }
                    if nal_type == 1 || nal_type == 2 || nal_type == 3 || nal_type == 4 {
                        return false;
                    }
                }
                i = j;
            }
        }
        break;
    }
    false
}

/// All sample sizes non-zero?
fn all_samples_nonzero(path: &Path) -> bool {
    let mut ictx = match format::input(path) {
        Ok(i) => i,
        Err(_) => return false,
    };
    for (_stream, pkt) in ictx.packets() {
        if pkt.size() == 0 {
            return false;
        }
    }
    true
}

/// Run one scenario: build source, export via SmartRenderExecutor to .mp4,
/// validate output. Returns (test_name, pass, diagnostic_message).
#[allow(clippy::type_complexity)]
fn run_scenario(
    name: &str,
    gen_src: Box<dyn Fn(&Path) -> Result<(), Box<dyn std::error::Error>>>,
    start: f64,
    end: f64,
) -> (String, bool, String) {
    let dir = std::env::temp_dir().join(format!("ff_direct_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);

    let src = dir.join("src.mp4");
    let out = dir.join("out.mp4");

    let gen_result = gen_src(&src);
    if gen_result.is_err() {
        let e = gen_result.err().unwrap();
        return (
            format!("{name}_gen_source"),
            false,
            format!("source generation failed: {e}"),
        );
    }

    let edl = make_edl_streamcopy(&src, start, end);
    let plan = match plan_export(&edl) {
        Ok(p) => p,
        Err(e) => {
            return (
                format!("{name}_plan"),
                false,
                format!("plan_export failed: {e}"),
            );
        }
    };

    let mut exec = SmartRenderExecutor::new(edl.clips, out.clone(), "auto".into(), "fast".into());
    let progress = |_p: f32| {};
    let cancel = CancelToken::new();
    let export_result = exec.run(&plan, &progress, &cancel);

    if let Err(e) = &export_result {
        // Print diagnostics on failure
        let (first_data, codec_tag, extradata_first) = first_packet_diag(&out, media::Type::Video);
        eprintln!("=== DIAGNOSTICS for {name} ===");
        eprintln!("export error: {e}");
        if let Some(d) = &first_data {
            eprintln!("first packet first 6 bytes: {:?}", &d[..d.len().min(6)]);
        } else {
            eprintln!("first packet: none (output may not exist or have no video)");
        }
        eprintln!("codec_tag: {:?}", codec_tag);
        eprintln!("extradata first byte: {:?}", extradata_first);
        let _ = std::fs::remove_dir_all(&dir);
        return (
            format!("{name}_export"),
            false,
            format!("export failed: {e}"),
        );
    }

    // Validate output
    let errs = decode_errors(&out);
    if errs > 0 {
        let _ = std::fs::remove_dir_all(&dir);
        return (
            format!("{name}_decode_errors"),
            false,
            format!("{errs} libav decode errors"),
        );
    }

    if !first_is_keyframe(&out) {
        let _ = std::fs::remove_dir_all(&dir);
        return (
            format!("{name}_keyframe"),
            false,
            "first packet is not a keyframe".to_string(),
        );
    }

    if !all_samples_nonzero(&out) {
        let _ = std::fs::remove_dir_all(&dir);
        return (
            format!("{name}_zero_samples"),
            false,
            "zero-size sample found".to_string(),
        );
    }

    let v_dts = dts_info(&out, media::Type::Video);
    let a_dts = dts_info(&out, media::Type::Audio);

    // Monotonic DTS per stream
    for w in v_dts.windows(2) {
        if w[1] < w[0] - 1e-6 {
            let _ = std::fs::remove_dir_all(&dir);
            return (
                format!("{name}_dts_monotonic"),
                false,
                format!("video DTS not monotonic: {} -> {}", w[0], w[1]),
            );
        }
    }
    for w in a_dts.windows(2) {
        if w[1] < w[0] - 1e-6 {
            let _ = std::fs::remove_dir_all(&dir);
            return (
                format!("{name}_dts_monotonic_audio"),
                false,
                format!("audio DTS not monotonic: {} -> {}", w[0], w[1]),
            );
        }
    }

    // A/V sync at start and end (within 1 audio frame = 1024/48000 = ~21ms)
    let audio_frame_sec = 1024.0 / 48000.0;
    if !v_dts.is_empty() && !a_dts.is_empty() {
        let start_diff = (v_dts[0] - a_dts[0]).abs();
        let end_diff =
            (v_dts.last().copied().unwrap_or(0.0) - a_dts.last().copied().unwrap_or(0.0)).abs();
        if start_diff > audio_frame_sec {
            let _ = std::fs::remove_dir_all(&dir);
            return (
                format!("{name}_av_sync_start"),
                false,
                format!("|video_start - audio_start| = {start_diff:.6}s > {audio_frame_sec:.6}s"),
            );
        }
        if end_diff > audio_frame_sec {
            let _ = std::fs::remove_dir_all(&dir);
            return (
                format!("{name}_av_sync_end"),
                false,
                format!("|video_end - audio_end| = {end_diff:.6}s > {audio_frame_sec:.6}s"),
            );
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    (
        format!("{name}_ok"),
        true,
        "all assertions passed".to_string(),
    )
}

#[test]
fn direct_mp4_bframe_source_no_ffi() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let gen = Box::new(|path: &Path| gen_bframe_mp4(path, 90, 30));
    let (name, pass, msg) = run_scenario("bframe_mp4", gen, 0.0, 3.0);
    eprintln!("TEST {name}: {msg}");
    assert!(pass, "{name} failed: {msg}");
}

#[test]
fn direct_mp4_ts_annexb_source_no_ffi() {
    let gen = Box::new(|path: &Path| gen_ts_annexb(path, 90));
    let (name, pass, msg) = run_scenario("ts_annexb", gen, 0.0, 3.0);
    eprintln!("TEST {name}: {msg}");
    assert!(pass, "{name} failed: {msg}");
}
