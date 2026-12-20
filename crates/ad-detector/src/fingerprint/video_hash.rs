//! Video perceptual hashing for ad fingerprinting.
//!
//! Extracts a dHash (difference hash) from keyframes sampled across a
//! media segment. The hash captures spatial structure and is robust to
//! minor compression artifacts, making it suitable for matching repeated
//! TV advertisements.

use crate::{AdDetectorConfig, AdDetectorError};
use ffmpeg_next::{
    codec, format,
    software::scaling::{Context as SwsCtx, Flags},
    util::frame::Video as AvVideo,
};
use std::path::Path;

/// Size of the downscaled grayscale grid used for dHash.
const DISPLAY_W: u32 = 16;
const DISPLAY_H: u32 = 16;

/// Number of keyframes to sample per segment for the video hash.
const KEYFRAME_COUNT: u32 = 8;

/// Extract a video perceptual hash (dHash) for a media segment.
///
/// Samples KEYFRAME_COUNT keyframes evenly across [start_sec, end_sec],
/// downscales each to 16x16 grayscale, computes a 256-bit dHash per frame,
/// and XOR-combines them into a single segment-level hash.
pub fn extract_video_hash(
    path: &Path,
    video_stream_idx: usize,
    start_sec: f64,
    end_sec: f64,
    _config: &AdDetectorConfig,
) -> Result<String, AdDetectorError> {
    let duration_sec = end_sec - start_sec;
    if duration_sec <= 0.0 {
        return Ok("0".repeat(64));
    }

    // Compute keyframe timestamps evenly spaced across the segment.
    let mut timestamps: Vec<f64> = Vec::new();
    for i in 0..KEYFRAME_COUNT {
        let t = start_sec + (duration_sec * i as f64) / (KEYFRAME_COUNT as f64 - 1.0);
        timestamps.push(t);
    }

    let mut ictx = format::input(path).map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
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
    let mut frame = AvVideo::empty();
    let mut packet = None;

    let mut iter = ictx.packets();
    let mut exhausted = false;

    let mut combined_hash: u64 = 0;
    let mut frames_processed = 0u32;
    let mut next_ts_idx = 0;

    'outer: loop {
        if packet.is_none() && !exhausted {
            match iter.next() {
                Some((s, pkt)) if s.index() == video_stream_idx => {
                    if pkt.is_key() || pkt.flags().contains(ffmpeg_next::packet::Flags::KEY) {
                        packet = Some(pkt);
                    }
                }
                Some(_) => {}
                None => {
                    exhausted = true;
                }
            }
        }

        if let Some(pkt) = packet.take() {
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

                    // Process only keyframes near our target timestamps.
                    if next_ts_idx < timestamps.len() && pts_sec >= timestamps[next_ts_idx] {
                        let gray = downscale_to_gray(&frame, &mut sws);
                        let frame_hash =
                            compute_dhash(&gray, DISPLAY_W as usize, DISPLAY_H as usize);
                        combined_hash ^= frame_hash;
                        frames_processed += 1;
                        next_ts_idx += 1;
                    }

                    if next_ts_idx >= timestamps.len() {
                        // We have enough frames; stop decoding.
                        break 'outer;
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

    if frames_processed == 0 {
        return Ok("0".repeat(64));
    }

    // Format as 16 hex characters (64 bits).
    Ok(format!("{:016x}", combined_hash))
}

/// Downscale a video frame to a small grayscale buffer.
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
                None => return vec![0; (DISPLAY_W * DISPLAY_H) as usize],
            }
        }
    };

    let mut out = ffmpeg_next::util::frame::Video::empty();
    if scaler.run(frame, &mut out).is_err() {
        return vec![0; (DISPLAY_W * DISPLAY_H) as usize];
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

/// Compute a dHash (difference hash) from a grayscale grid.
///
/// Compares each pixel with its right neighbor; if the right neighbor is
/// brighter, the bit is 1, otherwise 0. Produces a hash of width*(height-1)
/// bits. For a 16x16 grid, that is 240 bits, but we truncate/fold to 64 bits.
fn compute_dhash(gray: &[u8], width: usize, height: usize) -> u64 {
    let mut bits: u64 = 0;
    let mut bit_index: u32 = 0;

    // Iterate over all but the last column (compare pixel with right neighbor).
    for y in 0..height {
        for x in 0..width.saturating_sub(1) {
            let idx_left = y * width + x;
            let idx_right = y * width + (x + 1);
            if gray[idx_right] > gray[idx_left] {
                bits |= 1u64 << (bit_index % 64);
            }
            bit_index += 1;
            if bit_index >= 64 {
                break;
            }
        }
        if bit_index >= 64 {
            break;
        }
    }

    bits
}
