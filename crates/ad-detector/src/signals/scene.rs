//! Scene change detection.
//!
//! Detects sharp changes between consecutive keyframes that mark transitions
//! between content and ad breaks.

use crate::{AdDetectorConfig, AdDetectorError, SignalEvent, SignalType};
use ffmpeg_next::{
    codec, format,
    software::scaling::{Context as SwsCtx, Flags},
    util::frame::Video as AvVideo,
};
use std::path::Path;

const DISPLAY_W: u32 = 160;
const DISPLAY_H: u32 = 90;

/// Detect scene change spikes across the video stream.
pub fn detect_scene_changes(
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
    let mut prev_y: Option<Vec<u8>> = None;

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

                    let gray = downscale_to_gray(&frame, &mut sws);
                    let gray_vec: Vec<u8> = gray.iter().copied().collect();

                    let diff = match prev_y {
                        Some(p) => {
                            let n = gray_vec.len().min(p.len());
                            let mut d: f64 = 0.0;
                            for i in 0..n {
                                let a = gray_vec[i] as i32;
                                let b = p[i] as i32;
                                d += (a - b).abs() as f64;
                            }
                            d / n as f64
                        }
                        None => 0.0,
                    };

                    if diff > config.scene_change_threshold {
                        let strength = (diff / 255.0).clamp(0.0, 1.0) as f32;
                        events.push(SignalEvent {
                            signal_type: SignalType::SceneChange,
                            start_sec: pts_sec.max(0.0).min(duration_sec),
                            end_sec: pts_sec.max(0.0).min(duration_sec),
                            strength,
                        });
                    }

                    prev_y = Some(gray_vec);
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

    Ok(events)
}

/// Downscale frame to small grayscale for diff computation.
fn downscale_to_gray(frame: &AvVideo, sws: &mut Option<SwsCtx>) -> Vec<u8> {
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
                None => return Vec::new(),
            }
        }
    };

    let mut out = ffmpeg_next::util::frame::Video::empty();
    if scaler.run(frame, &mut out).is_err() {
        return Vec::new();
    }

    let stride = out.stride(0) as usize;
    let data = out.data(0);
    let h = DISPLAY_H as usize;
    let w = DISPLAY_W as usize;

    let mut result = Vec::with_capacity(h * w);
    for y in 0..h {
        let row_start = y * stride;
        for x in 0..w {
            let idx = row_start + x;
            if idx < data.len() {
                result.push(data[idx]);
            } else {
                result.push(0);
            }
        }
    }
    result
}
