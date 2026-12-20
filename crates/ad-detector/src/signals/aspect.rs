//! Aspect ratio / stream property change detection.
//!
//! Detects changes in video dimensions that often occur between content and ads.

use crate::{AdDetectorConfig, AdDetectorError, SignalEvent, SignalType};
use ffmpeg_next::{codec, format};
use std::path::Path;

/// Detect aspect ratio / stream property changes across the video stream.
pub fn detect_aspect_changes(
    path: &Path,
    video_stream_idx: usize,
    _config: &AdDetectorConfig,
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

    let mut iter = ictx.packets();
    let mut exhausted = false;
    let mut frame = ffmpeg_next::util::frame::Video::empty();
    let mut pending = None;

    let mut events: Vec<SignalEvent> = Vec::new();
    let mut prev_width: Option<u32> = None;
    let mut prev_height: Option<u32> = None;

    'outer: loop {
        if pending.is_none() && !exhausted {
            match iter.next() {
                Some((s, pkt)) if s.index() == video_stream_idx => {
                    if pkt.is_key() || pkt.flags().contains(ffmpeg_next::packet::Flags::KEY) {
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

                    let width = frame.width();
                    let height = frame.height();

                    let changed = prev_width.map_or(false, |pw| pw != width)
                        || prev_height.map_or(false, |ph| ph != height);

                    if changed {
                        events.push(SignalEvent {
                            signal_type: SignalType::AspectChange,
                            start_sec: pts_sec.max(0.0).min(duration_sec),
                            end_sec: pts_sec.max(0.0).min(duration_sec),
                            strength: 0.8,
                        });
                    }

                    prev_width = Some(width);
                    prev_height = Some(height);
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
