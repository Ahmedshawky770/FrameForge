//! Unified single-pass video signal extraction.
//!
//! Decodes the video stream once and computes all four video signals
//! (black, scene change, logo change, aspect change) per frame, avoiding
//! 3-4x redundant decode passes that the previous per-signal modules caused.

use crate::{AdDetectorConfig, AdDetectorError, SignalEvent, SignalType};
use ffmpeg_next::{
    codec, format,
    software::scaling::{Context as SwsCtx, Flags},
    util::frame::Video as AvVideo,
};
use std::path::Path;

const BLACK_W: u32 = 160;
const BLACK_H: u32 = 90;
const LOGO_W: u32 = 320;
const LOGO_H: u32 = 180;

/// Detect all video signals in a single decode pass.
///
/// Reports progress (0..=100) via the optional callback roughly every 50 frames.
pub fn detect_video_signals(
    path: &Path,
    video_stream_idx: usize,
    config: &AdDetectorConfig,
    progress: Option<&dyn Fn(f64)>,
) -> Result<Vec<SignalEvent>, AdDetectorError> {
    let mut ictx = format::input(path).map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;

    let (tb_f64, stream_start_sec, stream_duration_sec) = {
        let stream = ictx
            .stream(video_stream_idx)
            .ok_or(AdDetectorError::NoVideoStream)?;
        let time_base = stream.time_base();
        let tb_f64 = time_base.0 as f64 / time_base.1 as f64;
        let stream_start_sec = if stream.start_time() != i64::MIN {
            stream.start_time() as f64 * tb_f64
        } else {
            0.0
        };
        let stream_duration = stream.duration();
        let stream_duration_sec = if stream_duration > 0 {
            Some(stream_duration as f64 * tb_f64)
        } else {
            None
        };
        (tb_f64, stream_start_sec, stream_duration_sec)
    };

    let par = ictx
        .stream(video_stream_idx)
        .ok_or(AdDetectorError::NoVideoStream)?
        .parameters();

    let container_duration_sec = ictx.duration() as f64 / 1_000_000.0;
    let duration_sec = if container_duration_sec.is_finite() && container_duration_sec > 0.0 {
        container_duration_sec
    } else {
        stream_duration_sec.unwrap_or(0.0)
    };

    let ctx = codec::Context::from_parameters(par.clone())
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    let mut dec = ctx
        .decoder()
        .video()
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    dec.set_parameters(par)
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;

    let mut sws_160: Option<SwsCtx> = None;
    let mut sws_logo: Option<SwsCtx> = None;
    let mut events: Vec<SignalEvent> = Vec::new();

    let mut black_run_start: Option<f64> = None;
    let mut prev_gray_160: Option<Vec<u8>> = None;
    let mut prev_corner_hash: Option<u64> = None;
    let mut prev_width: Option<u32> = None;
    let mut prev_height: Option<u32> = None;

    let mut frame = AvVideo::empty();
    let mut packet = None;
    let mut iter = ictx.packets();
    let mut exhausted = false;
    let mut flush_sent = false;
    let mut frame_count: u64 = 0;

    'outer: loop {
        if packet.is_none() && !exhausted {
            match iter.next() {
                Some((s, pkt)) if s.index() == video_stream_idx => {
                    packet = Some(pkt);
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
        } else if exhausted && !flush_sent {
            dec.send_eof()
                .map_err(|e| AdDetectorError::Decode(e.to_string()))?;
            flush_sent = true;
        } else if exhausted {
            break 'outer;
        }

        loop {
            match dec.receive_frame(&mut frame) {
                Ok(()) => {
                    let Some(pts_sec_raw) =
                        frame_timestamp_seconds(frame.pts(), tb_f64, stream_start_sec)
                    else {
                        continue;
                    };
                    let pts_sec = pts_sec_raw.max(0.0);

                    let gray_160 = downscale_gray_160(&frame, &mut sws_160);

                    if !gray_160.is_empty() {
                        let mean_y = mean_luminance(&gray_160);
                        let is_black = mean_y < config.black_threshold as f64;
                        if is_black && black_run_start.is_none() {
                            black_run_start = Some(pts_sec);
                        }
                        if !is_black && black_run_start.is_some() {
                            let start = black_run_start.take().unwrap();
                            if pts_sec - start >= config.min_black_run_sec {
                                events.push(SignalEvent {
                                    signal_type: SignalType::Black,
                                    start_sec: start.max(0.0).min(duration_sec),
                                    end_sec: pts_sec.max(0.0).min(duration_sec),
                                    strength: 1.0,
                                });
                            }
                        }

                        if let Some(ref prev) = prev_gray_160 {
                            let n = gray_160.len().min(prev.len());
                            if n > 0 {
                                let mut d: f64 = 0.0;
                                for i in 0..n {
                                    let a = gray_160[i] as i32;
                                    let b = prev[i] as i32;
                                    d += (a - b).abs() as f64;
                                }
                                let diff = d / n as f64;
                                if diff > config.scene_change_threshold {
                                    let strength = (diff / 255.0).clamp(0.0, 1.0) as f32;
                                    events.push(SignalEvent {
                                        signal_type: SignalType::SceneChange,
                                        start_sec: pts_sec.max(0.0).min(duration_sec),
                                        end_sec: pts_sec.max(0.0).min(duration_sec),
                                        strength,
                                    });
                                }
                            }
                        }
                        prev_gray_160 = Some(gray_160);
                    }

                    let corners = extract_corners_320(&frame, &mut sws_logo);
                    if !corners.is_empty() {
                        let hash = compute_dhash_corners(&corners);
                        if let Some(prev_hash) = prev_corner_hash {
                            let dist = hamming_distance_u64(prev_hash, hash);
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

                    let width = frame.width();
                    let height = frame.height();
                    if prev_width.is_some_and(|pw| pw != width)
                        || prev_height.is_some_and(|ph| ph != height)
                    {
                        events.push(SignalEvent {
                            signal_type: SignalType::AspectChange,
                            start_sec: pts_sec.max(0.0).min(duration_sec),
                            end_sec: pts_sec.max(0.0).min(duration_sec),
                            strength: 0.8,
                        });
                    }
                    prev_width = Some(width);
                    prev_height = Some(height);

                    frame_count += 1;
                    if let Some(p) = progress {
                        if frame_count.is_multiple_of(50) {
                            let pct = if duration_sec > 0.0 {
                                pts_sec / duration_sec * 100.0
                            } else {
                                0.0
                            };
                            p(pct.clamp(0.0, 100.0));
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

    if let Some(start) = black_run_start.take() {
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

fn frame_timestamp_seconds(pts: Option<i64>, time_base: f64, stream_start_sec: f64) -> Option<f64> {
    let pts = pts.filter(|pts| *pts != i64::MIN)?;
    let seconds = pts as f64 * time_base - stream_start_sec;
    seconds.is_finite().then_some(seconds)
}

/// Mean luminance of a 160x90 grayscale buffer.
fn mean_luminance(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let sum: u64 = data.iter().map(|&v| v as u64).sum();
    sum as f64 / data.len() as f64
}

/// Downscale a video frame to 160x90 grayscale (reused for black + scene signals).
fn downscale_gray_160(frame: &AvVideo, sws: &mut Option<SwsCtx>) -> Vec<u8> {
    let src_w = frame.width();
    let src_h = frame.height();
    let src_fmt = frame.format();

    let scaler = match sws {
        Some(ref mut c) => c,
        None => {
            let c = SwsCtx::get(
                src_fmt,
                src_w,
                src_h,
                ffmpeg_next::format::Pixel::GRAY8,
                BLACK_W,
                BLACK_H,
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

    let stride = out.stride(0);
    let data = out.data(0);
    let h = BLACK_H as usize;
    let w = BLACK_W as usize;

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

/// Extract the four corner regions of a frame (logo locations) as 320x180 grayscale.
fn extract_corners_320(frame: &AvVideo, sws: &mut Option<SwsCtx>) -> Vec<u8> {
    let src_w = frame.width();
    let src_h = frame.height();
    let src_fmt = frame.format();

    let scaler = match sws {
        Some(ref mut c) => c,
        None => {
            let c = SwsCtx::get(
                src_fmt,
                src_w,
                src_h,
                ffmpeg_next::format::Pixel::GRAY8,
                LOGO_W,
                LOGO_H,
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

    let stride = out.stride(0);
    let data = out.data(0);
    let h = LOGO_H as usize;
    let w = LOGO_W as usize;

    let corner_w = w / 2;
    let corner_h = h / 2;
    let mut corners = Vec::with_capacity(corner_w * corner_h * 4);

    for y in 0..corner_h {
        for x in 0..corner_w {
            let idx = y * stride + x;
            corners.push(if idx < data.len() { data[idx] } else { 0 });
        }
    }
    for y in 0..corner_h {
        for x in corner_w..w {
            let idx = y * stride + x;
            corners.push(if idx < data.len() { data[idx] } else { 0 });
        }
    }
    for y in corner_h..h {
        for x in 0..corner_w {
            let idx = y * stride + x;
            corners.push(if idx < data.len() { data[idx] } else { 0 });
        }
    }
    for y in corner_h..h {
        for x in corner_w..w {
            let idx = y * stride + x;
            corners.push(if idx < data.len() { data[idx] } else { 0 });
        }
    }

    corners
}

/// Compute a dHash (difference hash) from corner regions.
fn compute_dhash_corners(data: &[u8]) -> u64 {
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

/// Hamming distance between two u64 hashes.
fn hamming_distance_u64(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

#[cfg(test)]
mod tests {
    use super::frame_timestamp_seconds;

    #[test]
    fn frame_timestamps_are_relative_to_stream_start() {
        assert_eq!(
            frame_timestamp_seconds(Some(90_000), 1.0 / 90_000.0, 1.0),
            Some(0.0)
        );
        assert_eq!(
            frame_timestamp_seconds(Some(180_000), 1.0 / 90_000.0, 1.0),
            Some(1.0)
        );
    }

    #[test]
    fn invalid_frame_timestamps_are_ignored() {
        assert_eq!(frame_timestamp_seconds(None, 1.0 / 90_000.0, 0.0), None);
        assert_eq!(
            frame_timestamp_seconds(Some(i64::MIN), 1.0 / 90_000.0, 0.0),
            None
        );
    }
}
