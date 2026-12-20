//! Channel logo detection.
//!
//! Detects logo disappearance/reappearance in screen corners using perceptual
//! hashing. TV channels typically remove their watermark during ad breaks.

use crate::{AdDetectorConfig, AdDetectorError, SignalEvent, SignalType};
use ffmpeg_next::{
    codec, format,
    software::scaling::{Context as SwsCtx, Flags},
    util::frame::Video as AvVideo,
};
use std::path::Path;

const DISPLAY_W: u32 = 320;
const DISPLAY_H: u32 = 180;

/// Detect logo changes (appearance/disappearance) across the video stream.
pub fn detect_logo_changes(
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
    let mut prev_corner_hash: Option<u64> = None;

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

                    let corners = extract_corner_regions(&frame, &mut sws);
                    let hash = compute_dhash(&corners);

                    if let Some(prev) = prev_corner_hash.take() {
                        let dist = hamming_distance(prev, hash);
                        if dist > config.logo_change_threshold {
                            let strength = (dist as f32 / 64.0).clamp(0.0, 1.0);
                            events.push(SignalEvent {
                                signal_type: SignalType::LogoChange,
                                start_sec: pts_sec.max(0.0).min(duration_sec),
                                end_sec: pts_sec.max(0.0).min(duration_sec),
                                strength,
                            });
                        }
                    }
                    prev_corner_hash = Some(hash);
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

/// Extract the four corner regions of a frame (logo locations) as grayscale.
fn extract_corner_regions(frame: &AvVideo, sws: &mut Option<SwsCtx>) -> Vec<u8> {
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

    // Extract corners: top-left, top-right, bottom-left, bottom-right
    let corner_w = w / 2;
    let corner_h = h / 2;
    let mut corners = Vec::with_capacity(corner_w * corner_h * 4);

    // Top-left
    for y in 0..corner_h {
        for x in 0..corner_w {
            let idx = y * stride + x;
            if idx < data.len() {
                corners.push(data[idx]);
            } else {
                corners.push(0);
            }
        }
    }
    // Top-right
    for y in 0..corner_h {
        for x in corner_w..w {
            let idx = y * stride + x;
            if idx < data.len() {
                corners.push(data[idx]);
            } else {
                corners.push(0);
            }
        }
    }
    // Bottom-left
    for y in corner_h..h {
        for x in 0..corner_w {
            let idx = y * stride + x;
            if idx < data.len() {
                corners.push(data[idx]);
            } else {
                corners.push(0);
            }
        }
    }
    // Bottom-right
    for y in corner_h..h {
        for x in corner_w..w {
            let idx = y * stride + x;
            if idx < data.len() {
                corners.push(data[idx]);
            } else {
                corners.push(0);
            }
        }
    }

    corners
}

/// Compute difference hash (dHash) for corner regions.
fn compute_dhash(data: &[u8]) -> u64 {
    const HASH_W: usize = 9;
    const HASH_H: usize = 8;

    let w = (data.len() / HASH_H).max(1);
    let scale_x = w as f64 / HASH_W as f64;

    let mut hash: u64 = 0;
    for y in 0..HASH_H {
        for x in 0..HASH_W {
            let src_x = ((x as f64 + 0.5) * scale_x) as usize;
            let src_y = y;

            let idx1 = (src_y * w + src_x).min(data.len().saturating_sub(1));
            let idx2 = (src_y * w + (src_x + 1).min(w - 1)).min(data.len().saturating_sub(1));

            hash <<= 1;
            if data[idx1] > data[idx2] {
                hash |= 1;
            }
        }
    }
    hash
}

/// Hamming distance between two dHashes.
fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}
