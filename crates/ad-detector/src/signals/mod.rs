//! Signal extractors for ad-break detection.
//!
//! Each module extracts a specific class of signal from the media file and
//! returns `Vec<SignalEvent>`. The main detector merges and scores them.

pub mod aspect;
pub mod audio;
pub mod black;
pub mod cc;
pub mod logo;
pub mod scene;
pub mod video_multi;

use crate::{SignalEvent, SignalType};

/// Common helper: clamp a time value to [0.0, duration_sec].
pub fn clamp_time(t: f64, duration_sec: f64) -> f64 {
    t.max(0.0).min(duration_sec)
}

/// Build a SignalEvent with clamped times.
pub fn make_event(
    signal_type: SignalType,
    start_sec: f64,
    end_sec: f64,
    strength: f32,
    duration_sec: f64,
) -> SignalEvent {
    SignalEvent {
        signal_type,
        start_sec: clamp_time(start_sec, duration_sec),
        end_sec: clamp_time(end_sec, duration_sec),
        strength: strength.clamp(0.0, 1.0),
    }
}
