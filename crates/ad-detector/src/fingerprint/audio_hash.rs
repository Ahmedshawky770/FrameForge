//! Audio fingerprinting for ad fingerprinting.
//!
//! Extracts a chroma-based fingerprint from audio sampled across a media
//! segment. The fingerprint captures the tonal profile (pitch class
//! distribution) which is robust to volume changes and compression, making
//! it suitable for matching repeated TV advertisements.

use crate::{AdDetectorConfig, AdDetectorError};
use ffmpeg_next::{codec, format, util::frame::Audio as AvAudio};
use std::path::Path;

/// Number of audio windows to sample per segment.
const AUDIO_WINDOW_COUNT: usize = 8;

/// Chroma bins (12 pitch classes).
const CHROMA_BINS: usize = 12;

/// Extract an audio chroma fingerprint for a media segment.
///
/// Samples AUDIO_WINDOW_COUNT windows evenly across [start_sec, end_sec],
/// computes a 12-bin chroma vector for each, and XOR-combines them into a
/// single segment-level hash (64 bits = 16 hex chars).
pub fn extract_audio_hash(
    path: &Path,
    audio_stream_idx: usize,
    start_sec: f64,
    end_sec: f64,
    _config: &AdDetectorConfig,
) -> Result<String, AdDetectorError> {
    let duration_sec = end_sec - start_sec;
    if duration_sec <= 0.0 {
        return Ok("0".repeat(16));
    }

    let mut ictx = format::input(path).map_err(|e| AdDetectorError::Ffmpeg(e.to_string()))?;
    let stream = ictx
        .stream(audio_stream_idx)
        .ok_or_else(|| AdDetectorError::InvalidParam("no audio stream".into()))?;
    let par = stream.parameters();

    // sample_rate is a field on Parameters in this ffmpeg-next version.
    let sample_rate: u32 = unsafe { (*par.as_ptr()).sample_rate.try_into().unwrap_or(44100) };
    let sample_rate_f64 = sample_rate as f64;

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
    let mut packet = None;

    let mut sample_buffer: Vec<f64> = Vec::new();
    let samples_per_window = (0.5 * sample_rate_f64) as usize; // 0.5s windows

    let mut timestamps: Vec<f64> = Vec::new();
    for i in 0..AUDIO_WINDOW_COUNT {
        let t = start_sec + (duration_sec * i as f64) / (AUDIO_WINDOW_COUNT as f64 - 1.0);
        timestamps.push(t);
    }

    let mut combined_hash: u64 = 0;
    let mut windows_processed = 0usize;
    let mut next_ts_idx = 0;
    let mut current_time = 0.0f64;

    'outer: loop {
        if packet.is_none() && !exhausted {
            match iter.next() {
                Some((s, pkt)) if s.index() == audio_stream_idx => {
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
        } else if exhausted {
            break 'outer;
        }

        loop {
            match dec.receive_frame(&mut frame) {
                Ok(()) => {
                    let samples = extract_samples(&frame);
                    sample_buffer.extend(samples);

                    // Process complete windows while we have enough samples.
                    while sample_buffer.len() >= samples_per_window {
                        // Copy the window samples to avoid borrow conflict with drain.
                        let window_samples: Vec<f64> = sample_buffer[..samples_per_window].to_vec();
                        sample_buffer.drain(..samples_per_window);

                        // Check if this window falls near our next target timestamp.
                        if next_ts_idx < timestamps.len()
                            && current_time >= timestamps[next_ts_idx] - 0.25
                        {
                            let chroma = compute_chroma(&window_samples, sample_rate_f64);
                            let window_hash = chroma_to_hash(&chroma);
                            combined_hash ^= window_hash;
                            windows_processed += 1;
                            next_ts_idx += 1;
                        }

                        current_time += 0.5;

                        if next_ts_idx >= timestamps.len() {
                            break 'outer;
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

    if windows_processed == 0 {
        return Ok("0".repeat(16));
    }

    Ok(format!("{:016x}", combined_hash))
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

/// Compute a 12-bin chroma vector from audio samples using a Goertzel-like
/// approach: compute energy in each pitch class bin.
fn compute_chroma(samples: &[f64], sample_rate: f64) -> [f64; CHROMA_BINS] {
    let mut chroma = [0.0; CHROMA_BINS];

    // A4 = 440 Hz reference. 12 semitones per octave.
    let base_freq: f64 = 440.0;
    let semitone_ratio: f64 = 2.0f64.powf(1.0 / 12.0);

    // Frequency ranges for each pitch class (C, C#, D, ..., B).
    // We use the fundamental octave range 65.41 Hz (C2) to 1046.5 Hz (C6).
    let freq_lo: f64 = 65.41;
    let freq_hi: f64 = 1046.50;

    let n = samples.len();
    if n == 0 {
        return chroma;
    }

    // Compute FFT-like magnitude for each pitch class using Goertzel algorithm.
    for (bin, chroma_bin) in chroma.iter_mut().enumerate().take(CHROMA_BINS) {
        // Center frequency for this pitch class across all octaves.
        // We sum energy from all octaves of this pitch class.
        let mut total_energy = 0.0;

        // Check octaves from C2 (65.41) up to C6 (1046.50).
        let mut f: f64 = freq_lo;
        while f <= freq_hi {
            // Check if this frequency maps to our pitch class.
            let semitones_from_a4 = f.log2() - base_freq.log2();
            let semitone_index = (12.0 * semitones_from_a4).round() as i32;
            let pitch_class = ((semitone_index % 12) + 12) % 12;

            if pitch_class == bin as i32 {
                // Goertzel for this single frequency.
                let k = 0.5 + (n as f64 * f / sample_rate).round() as i32 as f64;
                let omega = (2.0 * std::f64::consts::PI * k) / n as f64;
                let coeff = 2.0 * omega.cos();
                let mut s_prev = 0.0;
                let mut s_prev2 = 0.0;

                for sample in samples {
                    let s = sample + coeff * s_prev - s_prev2;
                    s_prev2 = s_prev;
                    s_prev = s;
                }

                let power = s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2;
                total_energy += power.max(0.0);
            }

            f *= semitone_ratio;
        }

        *chroma_bin = total_energy.sqrt();
    }

    // Normalize chroma vector.
    let norm: f64 = chroma.iter().map(|v| v * v).sum::<f64>().sqrt();
    if norm > 0.0 {
        for v in chroma.iter_mut() {
            *v /= norm;
        }
    }

    chroma
}

/// Convert a chroma vector to a 64-bit hash.
///
/// Each chroma bin is quantized to 4 levels (2 bits). 12 bins * 2 bits = 24 bits,
/// repeated across multiple windows to fill 64 bits.
fn chroma_to_hash(chroma: &[f64; CHROMA_BINS]) -> u64 {
    let mut hash: u64 = 0;
    let mut bit_index: u32 = 0;

    for &v in chroma.iter() {
        // Quantize to 4 levels: 0, 1, 2, 3.
        let level = (v * 3.999).floor() as u32;
        // 2 bits per bin.
        hash |= (level as u64) << (bit_index % 64);
        bit_index += 2;
        if bit_index >= 64 {
            break;
        }
    }

    hash
}
