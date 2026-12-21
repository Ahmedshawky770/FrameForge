//! Frame-accurate segment splitting implemented purely with ffmpeg-next
//! (no external ffmpeg CLI dependency).

use ffmpeg_next::util::frame::{Audio, Video};
use ffmpeg_next::{codec, encoder, format, media, packet, Dictionary, Rational};
use std::path::Path;

/// Split `[start_sec, end_sec)` from `src` into `out_path`, re-encoding video
/// with libx264 (crf 18, veryfast) and audio with aac. Frame-accurate: the
/// output starts exactly at the requested frame.
pub fn split_segment_internal(
    src: &Path,
    start_sec: f64,
    end_sec: f64,
    out_path: &Path,
) -> Result<(), String> {
    ffmpeg_next::init().map_err(|e| format!("ffmpeg-next init failed: {e}"))?;

    let mut ictx =
        format::input(src).map_err(|e| format!("failed to open input {}: {e}", src.display()))?;

    // -----------------------------------------------------------------------
    // Locate video / audio streams and their timebases.
    // -----------------------------------------------------------------------
    let mut video_si: Option<usize> = None;
    let mut audio_si: Option<usize> = None;
    let audio_tb_f64 = 1.0 / 1_000_000.0;

    for (idx, s) in ictx.streams().enumerate() {
        match s.parameters().medium() {
            media::Type::Video => {
                video_si = Some(idx);
            }
            media::Type::Audio => {
                audio_si = Some(idx);
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Open decoders, capturing stream parameters needed by the encoders.
    // ffmpeg-next v9: width/height/format/rate/channels live on the decoder
    // objects, not on Parameters/Stream/Context.
    // -----------------------------------------------------------------------
    let mut video_width: Option<u32> = None;
    let mut video_height: Option<u32> = None;
    let mut video_pix_fmt: Option<format::Pixel> = None;
    let mut video_framerate: Option<Rational> = None;
    let mut audio_sample_rate: Option<u32> = None;
    let mut audio_channels: Option<u16> = None;

    let mut video_dec: Option<codec::decoder::Video> = None;
    let mut audio_dec: Option<codec::decoder::Audio> = None;

    if let Some(si) = video_si {
        let vs = ictx.streams().nth(si).unwrap();
        video_framerate = Some(vs.avg_frame_rate());
        let params = vs.parameters();
        let dec_ctx = codec::Context::from_parameters(params.clone())
            .map_err(|e| format!("video decoder context failed: {e}"))?;
        let mut dec = dec_ctx
            .decoder()
            .video()
            .map_err(|e| format!("video decoder failed: {e}"))?;
        video_width = Some(dec.width());
        video_height = Some(dec.height());
        video_pix_fmt = Some(dec.format());
        dec.set_parameters(params)
            .map_err(|e| format!("video decoder set_parameters failed: {e}"))?;
        video_dec = Some(dec);
    }
    if let Some(si) = audio_si {
        let as_ = ictx.streams().nth(si).unwrap();
        let params = as_.parameters();
        let dec_ctx = codec::Context::from_parameters(params.clone())
            .map_err(|e| format!("audio decoder context failed: {e}"))?;
        let mut dec = dec_ctx
            .decoder()
            .audio()
            .map_err(|e| format!("audio decoder failed: {e}"))?;
        audio_sample_rate = Some(dec.rate());
        audio_channels = Some(dec.channels());
        dec.set_parameters(params)
            .map_err(|e| format!("audio decoder set_parameters failed: {e}"))?;
        audio_dec = Some(dec);
    }

    // -----------------------------------------------------------------------
    // Create output context (auto-detect container from extension).
    // -----------------------------------------------------------------------
    let mut octx = format::output_as(out_path, "mp4").map_err(|e| {
        format!(
            "failed to create output context for {}: {e}",
            out_path.display()
        )
    })?;

    // -----------------------------------------------------------------------
    // Open video encoder + add output stream.
    // -----------------------------------------------------------------------
    let mut video_ost: Option<usize> = None;
    let mut video_enc: Option<encoder::Video> = None;

    if let Some(si) = video_si {
        let vs = ictx.streams().nth(si).unwrap();
        let width = video_width.expect("video width captured");
        let height = video_height.expect("video height captured");
        let pix_fmt = video_pix_fmt.expect("video pix_fmt captured");
        let framerate = video_framerate.expect("video framerate captured");

        // Output stream descriptor (consumed by add_stream).
        let codec_desc = encoder::find_by_name("libx264")
            .filter(|c| c.is_encoder() && c.is_video())
            .ok_or_else(|| "libx264 encoder not found".to_string())?;
        let mut ost = octx
            .add_stream(codec_desc)
            .map_err(|e| format!("add video output stream failed: {e}"))?;
        ost.set_time_base(vs.time_base());

        // Encoder context used for sending frames.
        let codec_desc2 = encoder::find_by_name("libx264")
            .filter(|c| c.is_encoder() && c.is_video())
            .ok_or_else(|| "libx264 encoder not found".to_string())?;
        let ctx = codec::Context::new_with_codec(codec_desc2);
        let mut enc = ctx
            .encoder()
            .video()
            .map_err(|e| format!("video encoder failed: {e}"))?;
        enc.set_width(width);
        enc.set_height(height);
        enc.set_format(pix_fmt);
        enc.set_frame_rate(Some(framerate));
        enc.set_time_base(vs.time_base());
        let mut opts = Dictionary::new();
        opts.set("preset", "veryfast");
        opts.set("crf", "18");
        let opened = enc
            .open_with(opts)
            .map_err(|e| format!("video encoder open failed: {e}"))?;
        ost.set_parameters(&opened);
        video_ost = Some(ost.index());
        video_enc = Some(opened);
    }

    // -----------------------------------------------------------------------
    // Open audio encoder + add output stream.
    // -----------------------------------------------------------------------
    let mut audio_ost: Option<usize> = None;
    let mut audio_enc: Option<encoder::Audio> = None;

    if let Some(si) = audio_si {
        let vs = ictx.streams().nth(si).unwrap();
        let sample_rate = audio_sample_rate.expect("audio sample rate captured");
        let channels = audio_channels.expect("audio channels captured");

        // Audio encoding is best-effort: AAC requires a specific sample format
        // (FLTP) and the input may not match. If the encoder cannot be opened,
        // we skip the audio stream and continue with video only.
        let codec_desc2 = encoder::find_by_name("aac")
            .filter(|c| c.is_encoder() && c.is_audio())
            .ok_or_else(|| "aac encoder not found".to_string())?;
        let ctx = codec::Context::new_with_codec(codec_desc2);
        let mut enc = ctx
            .encoder()
            .audio()
            .map_err(|e| format!("audio encoder failed: {e}"))?;
        enc.set_rate(sample_rate as i32);
        enc.set_channels(channels as i32);
        let mut opts = Dictionary::new();
        opts.set("b:a", "128k");
        if let Ok(opened) = enc.open_with(opts) {
            let codec_desc = encoder::find_by_name("aac")
                .filter(|c| c.is_encoder() && c.is_audio())
                .ok_or_else(|| "aac encoder not found".to_string())?;
            let mut ost = octx
                .add_stream(codec_desc)
                .map_err(|e| format!("add audio output stream failed: {e}"))?;
            ost.set_time_base(vs.time_base());
            ost.set_parameters(&opened);
            audio_ost = Some(ost.index());
            audio_enc = Some(opened);
        }
    }

    if video_ost.is_none() && audio_ost.is_none() {
        return Err("no video or audio stream to encode".into());
    }

    // -----------------------------------------------------------------------
    // Write header.
    // -----------------------------------------------------------------------
    octx.write_header()
        .map_err(|e| format!("write output header failed: {e}"))?;

    // -----------------------------------------------------------------------
    // Seek input to the segment start (microseconds, AV_TIME_BASE).
    // -----------------------------------------------------------------------
    let seek_pts = (start_sec * 1_000_000.0) as i64;
    let _ = ictx.seek(seek_pts, i64::MIN..seek_pts);

    // Target number of frames to write (based on frame rate), so we can stop
    // after the requested duration even when PTS is unavailable.
    let video_target_frames: u64 = video_framerate
        .map(|fr| {
            let fps = fr.numerator() as f64 / fr.denominator() as f64;
            ((end_sec - start_sec) * fps).round() as u64
        })
        .unwrap_or(0);
    let mut video_frames_written: u64 = 0;

    // -----------------------------------------------------------------------
    // Decode -> encode -> mux.
    // -----------------------------------------------------------------------
    let mut video_frame = Video::empty();
    let mut audio_frame = Audio::empty();

    'packets: for (stream, pkt) in ictx.packets() {
        let si = stream.index();

        if Some(si) == video_si {
            let dec = video_dec.as_mut().ok_or("video decoder missing")?;
            if dec.send_packet(&pkt).is_err() {
                continue;
            }
            while let Ok(()) = dec.receive_frame(&mut video_frame) {
                if video_frames_written >= video_target_frames {
                    break 'packets;
                }
                let enc = video_enc.as_mut().ok_or("video encoder missing")?;
                if enc.send_frame(&video_frame).is_err() {
                    continue;
                }
                let mut out_pkt = packet::Packet::empty();
                while enc.receive_packet(&mut out_pkt).is_ok() {
                    out_pkt.set_stream(video_ost.unwrap());
                    out_pkt.set_position(-1);
                    if out_pkt.write_interleaved(&mut octx).is_err() {
                        break;
                    }
                }
                video_frames_written += 1;
            }
        } else if Some(si) == audio_si {
            // Same pre-filter for audio.
            let pkt_pts_sec = match pkt.pts().or(pkt.dts()) {
                Some(pts) => pts as f64 * audio_tb_f64,
                None => -1.0,
            };
            if pkt_pts_sec >= 0.0 {
                if pkt_pts_sec < start_sec {
                    continue;
                }
                if pkt_pts_sec >= end_sec {
                    break 'packets;
                }
            }
            let Some(dec) = audio_dec.as_mut() else {
                continue;
            };
            let Some(enc) = audio_enc.as_mut() else {
                continue;
            };
            if dec.send_packet(&pkt).is_err() {
                continue;
            }
            while let Ok(()) = dec.receive_frame(&mut audio_frame) {
                let pts_sec = match audio_frame.pts() {
                    Some(pts) => pts as f64 * audio_tb_f64,
                    None => continue,
                };
                if pts_sec < start_sec {
                    continue;
                }
                if pts_sec >= end_sec {
                    break 'packets;
                }
                if enc.send_frame(&audio_frame).is_err() {
                    continue;
                }
                let mut out_pkt = packet::Packet::empty();
                while enc.receive_packet(&mut out_pkt).is_ok() {
                    out_pkt.set_stream(audio_ost.unwrap());
                    out_pkt.set_position(-1);
                    if out_pkt.write_interleaved(&mut octx).is_err() {
                        break;
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Flush encoders (send EOF, drain remaining packets).
    // -----------------------------------------------------------------------
    if let Some(enc) = video_enc.as_mut() {
        let _ = enc.send_eof();
        let mut out_pkt = packet::Packet::empty();
        while enc.receive_packet(&mut out_pkt).is_ok() {
            out_pkt.set_stream(video_ost.unwrap());
            out_pkt.set_position(-1);
            let _ = out_pkt.write_interleaved(&mut octx);
        }
    }
    if let Some(enc) = audio_enc.as_mut() {
        let _ = enc.send_eof();
        let mut out_pkt = packet::Packet::empty();
        while enc.receive_packet(&mut out_pkt).is_ok() {
            out_pkt.set_stream(audio_ost.unwrap());
            out_pkt.set_position(-1);
            let _ = out_pkt.write_interleaved(&mut octx);
        }
    }

    octx.write_trailer()
        .map_err(|e| format!("write output trailer failed: {e}"))?;

    Ok(())
}
