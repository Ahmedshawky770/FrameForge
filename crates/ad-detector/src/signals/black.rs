//! Black frame detection.
//!
//! Detects extended periods of near-black frames that separate content from
//! ad breaks. Uses mean luminance of downscaled grayscale frames.

use crate::{AdDetectorConfig, AdDetectorError, SignalEvent, SignalType};
use ffmpeg_next::{
    codec, format,
    software::scaling::{Context as SwsCtx, Flags},
    util::frame::Video as AvVideo,
};
use std::path::Path;

const DISPLAY_W: u32 = 160;
const DISPLAY_H: u32 = 90;

/// Detect black frames across the video stream.
pub fn detect_black_frames(
    path: &Path,
    video_stream_idx: usize,
    config: &AdDetectorConfig,
) -> Result<Vec<SignalEvent>, AdDetectorError> {
    let mut ictx = format::input(path).map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    let duration_sec = ictx.duration() as f64;
    let stream = ictx
        .stream(video_stream_idx)
        .ok_or(AdDetectorError::NoVideoStream)?;
    let time_base = stream.time_base();
    let tb_f64 = time_base.0 as f64 / time_base.1 as f64;
    let par = stream.parameters();

    let ctx = codec::Context::from_parameters(par.clone())
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    let mut dec = ctx
        .decoder()
        .video()
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    dec.set_parameters(par)
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;

    let mut sws: Option<SwsCtx> = None;
    let mut events: Vec<SignalEvent> = Vec::new();
    let mut run_start: Option<f64> = None;

    let mut iter = ictx.packets();
    let mut exhausted = false;
    let mut frame = AvVideo::empty();
    let mut pending = None;

    'outer: loop {
        if pending.is_none() && !exhausted {
            match iter.next() {
                Some((s, pkt)) if s.index() == video_stream_idx => {
                    if pkt.is_key() {
                        pending = Some(pkt);
                    }
                }
                Some(_) => {}
                None => {
                    exhausted = true;
                }
            }
        }

        if let Some(pkt) = pending.take() {
            match dec.send_packet(&pkt) {
                Ok(()) => {}
                Err(e) => {
                    let err_str = e.to_string();
                    if err_str.contains("EAGAIN")
                        || err_str.contains("Resource temporarily unavailable")
                    {
                        // Drop packet and continue; decoder will be drained by receive_frame
                    } else {
                        return Err(AdDetectorError::Decode(err_str));
                    }
                }
            }
        } else if exhausted {
            break 'outer;
        }

        loop {
            match dec.receive_frame(&mut frame) {
                Ok(()) => {
                    let pts = frame.pts().unwrap_or(0);
                    let pts_sec = pts as f64 * tb_f64;

                    let mean_y = mean_luminance(&frame, &mut sws);
                    let is_black = mean_y < config.black_threshold as f64;

                    if is_black && run_start.is_none() {
                        run_start = Some(pts_sec);
                    }
                    if !is_black && run_start.is_some() {
                        let start = run_start.take().unwrap();
                        if pts_sec - start >= config.min_black_run_sec {
                            events.push(SignalEvent {
                                signal_type: SignalType::Black,
                                start_sec: start.max(0.0).min(duration_sec),
                                end_sec: pts_sec.max(0.0).min(duration_sec),
                                strength: 1.0,
                            });
                        }
                    }
                }
                Err(e) => {
                    let err_str = e.to_string();
                    if err_str.contains("EAGAIN")
                        || err_str.contains("Resource temporarily unavailable")
                    {
                        break;
                    }
                    if err_str.contains("Eof") {
                        break 'outer;
                    }
                    return Err(AdDetectorError::Decode(err_str));
                }
            }
        }
    }

    // Close any open run at end of stream
    if let Some(start) = run_start.take() {
        let end = duration_sec;
        if end - start >= config.min_black_run_sec {
            events.push(SignalEvent {
                signal_type: SignalType::Black,
                start_sec: start.max(0.0).min(duration_sec),
                end_sec: end.max(0.0).min(duration_sec),
                strength: 1.0,
            });
        }
    }

    Ok(events)
}

/// Compute mean luminance of a frame downscaled to grayscale.
fn mean_luminance(frame: &AvVideo, sws: &mut Option<SwsCtx>) -> f64 {
    let src_w = frame.width();
    let src_h = frame.height();
    let src_fmt = frame.format();

    let scaler = match sws {
        Some(ref mut c) => c,
        None => {
            let c = ffmpeg_next::software::scaling::Context::get(
                src_fmt,
                src_w,
                src_h,
                ffmpeg_next::format::Pixel::GRAY8,
                DISPLAY_W,
                DISPLAY_H,
                Flags::FAST_BILINEAR,
            )
            .ok();
            match c {
                Some(c) => {
                    *sws = Some(c);
                    sws.as_mut().unwrap()
                }
                None => return 0.0,
            }
        }
    };

    let mut out = ffmpeg_next::util::frame::Video::empty();
    if scaler.run(frame, &mut out).is_err() {
        return 0.0;
    }

    let stride = out.stride(0) as usize;
    let data = out.data(0);
    let h = DISPLAY_H as usize;
    let w = DISPLAY_W as usize;

    let mut sum: u64 = 0;
    let mut cnt: usize = 0;
    for y in 0..h {
        let row_start = y * stride;
        for x in 0..w {
            let idx = row_start + x;
            if idx >= data.len() {
                break;
            }
            sum += data[idx] as u64;
            cnt += 1;
        }
    }
    if cnt > 0 {
        sum as f64 / cnt as f64
    } else {
        0.0
    }
}
