//! Audio signal detection for ad breaks.
//!
//! Detects:
//!   - Silence windows (RMS below threshold for sustained periods)
//!   - Loudness jumps between adjacent blocks (ads often louder than content)

use crate::{AdDetectorConfig, AdDetectorError, SignalEvent, SignalType};
use ffmpeg_next::{codec, format, util::frame::Audio as AvAudio};
use std::path::Path;

const AUDIO_WINDOW_SEC: f64 = 0.5;
const TARGET_SAMPLE_RATE: u32 = 16000;

/// Audio RMS window result.
#[derive(Debug, Clone)]
struct AudioWindow {
    start_sec: f64,
    rms: f64,
}

/// Detect audio-based ad signals (silence and loudness jumps).
pub fn detect_audio_signals(
    path: &Path,
    audio_stream_idx: usize,
    config: &AdDetectorConfig,
) -> Result<Vec<SignalEvent>, AdDetectorError> {
    let mut ictx = format::input(path).map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    let duration_sec = ictx.duration() as f64 / 1_000_000.0;
    let stream = ictx
        .stream(audio_stream_idx)
        .ok_or_else(|| AdDetectorError::InvalidParam("no audio stream".into()))?;
    let time_base = stream.time_base();
    let tb_f64 = time_base.0 as f64 / time_base.1 as f64;
    let par = stream.parameters();

    let ctx = codec::Context::from_parameters(par.clone())
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    let mut dec = ctx
        .decoder()
        .audio()
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    dec.set_parameters(par)
        .map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;

    let mut iter = ictx.packets();
    let mut exhausted = false;
    let mut frame = AvAudio::empty();
    let mut pending = None;

    let mut sample_buffer: Vec<f64> = Vec::new();
    let samples_per_window = (AUDIO_WINDOW_SEC * TARGET_SAMPLE_RATE as f64) as usize;
    let mut windows: Vec<AudioWindow> = Vec::new();
    let mut window_start = 0.0;

    'outer: loop {
        if pending.is_none() && !exhausted {
            match iter.next() {
                Some((s, pkt)) if s.index() == audio_stream_idx => {
                    pending = Some(pkt);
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
                    let _secs = pts as f64 * tb_f64;

                    let samples = extract_samples(&frame);
                    sample_buffer.extend(samples);

                    while sample_buffer.len() >= samples_per_window {
                        let rms = compute_rms(&sample_buffer[..samples_per_window]);
                        windows.push(AudioWindow {
                            start_sec: window_start,
                            rms,
                        });
                        sample_buffer.drain(..samples_per_window);
                        window_start += AUDIO_WINDOW_SEC;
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

    // Flush remaining samples
    while sample_buffer.len() >= samples_per_window {
        let rms = compute_rms(&sample_buffer[..samples_per_window]);
        windows.push(AudioWindow {
            start_sec: window_start,
            rms,
        });
        sample_buffer.drain(..samples_per_window);
        window_start += AUDIO_WINDOW_SEC;
    }

    let mut events: Vec<SignalEvent> = Vec::new();

    // Silence windows
    let mut silence_start: Option<f64> = None;
    for w in &windows {
        if w.rms < config.silence_rms_threshold && silence_start.is_none() {
            silence_start = Some(w.start_sec);
        }
        if w.rms >= config.silence_rms_threshold && silence_start.is_some() {
            let start = silence_start.take().unwrap();
            if w.start_sec - start >= 0.5 {
                events.push(SignalEvent {
                    signal_type: SignalType::AudioSilence,
                    start_sec: start.max(0.0).min(duration_sec),
                    end_sec: w.start_sec.max(0.0).min(duration_sec),
                    strength: 1.0,
                });
            }
        }
    }
    if let Some(start) = silence_start.take() {
        if duration_sec - start >= 0.5 {
            events.push(SignalEvent {
                signal_type: SignalType::AudioSilence,
                start_sec: start.max(0.0).min(duration_sec),
                end_sec: duration_sec.max(0.0).min(duration_sec),
                strength: 1.0,
            });
        }
    }

    // Loudness jumps: detect sharp increases in RMS between adjacent windows
    for i in 1..windows.len() {
        let prev = windows[i - 1].rms;
        let curr = windows[i].rms;
        if (curr - prev).abs() > config.loudness_jump_threshold && curr > prev {
            let t = windows[i].start_sec;
            events.push(SignalEvent {
                signal_type: SignalType::LoudnessJump,
                start_sec: (t - AUDIO_WINDOW_SEC).max(0.0).min(duration_sec),
                end_sec: (t + AUDIO_WINDOW_SEC).max(0.0).min(duration_sec),
                strength: (((curr - prev) * 5.0).clamp(0.0, 1.0) as f32),
            });
        }
    }

    Ok(events)
}

/// Extract mono f64 samples [-1, 1] from audio frame.
fn extract_samples(frame: &AvAudio) -> Vec<f64> {
    let ch = frame.channels() as usize;
    let nb = frame.samples();
    let fmt = frame.format();
    let planes = if fmt.is_planar() { ch.max(1) } else { 1 };

    let bytes_per = fmt.bytes();
    let mut out = Vec::with_capacity(nb);

    for s in 0..nb {
        let mut acc = 0.0;
        let mut cn = 0usize;
        for pl in 0..planes {
            let data = frame.data(pl);
            if data.is_empty() {
                continue;
            }
            let idx = s * bytes_per;
            if idx + bytes_per > data.len() {
                continue;
            }
            let sample = match bytes_per {
                1 => {
                    let b = data[idx];
                    (b as i32 - 128) as f64 / 128.0
                }
                2 => {
                    let b = [data[idx], data[idx + 1]];
                    let x = i16::from_le_bytes(b) as f64;
                    x / 32768.0
                }
                4 => match fmt {
                    ffmpeg_next::format::Sample::F32(_) => {
                        let b = [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]];
                        f32::from_le_bytes(b) as f64
                    }
                    ffmpeg_next::format::Sample::F64(_) => {
                        let b = [
                            data[idx],
                            data[idx + 1],
                            data[idx + 2],
                            data[idx + 3],
                            data[idx + 4],
                            data[idx + 5],
                            data[idx + 6],
                            data[idx + 7],
                        ];
                        f64::from_le_bytes(b)
                    }
                    _ => {
                        let b = [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]];
                        i32::from_le_bytes(b) as f64 / 2147483648.0
                    }
                },
                _ => 0.0,
            };
            acc += sample;
            cn += 1;
        }
        if cn > 0 {
            out.push(acc / cn as f64);
        }
    }
    out
}

/// Compute RMS of samples.
fn compute_rms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|v| v * v).sum();
    (sum_sq / samples.len() as f64).sqrt()
}
