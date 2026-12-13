use crate::state::{LatencyInfo, ScrubFrameResult, ScrubState};
use base64::engine::general_purpose;
use base64::Engine as _;
use frameforge_core_types::{Timebase, Timestamp};
use frameforge_scrub_engine::{DecodedFrame, ScrubSession};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{command, State};

/// Which scrub operation to run on the shared session (on a blocking thread).
enum ScrubOp {
    Seek { path: PathBuf, ts: Timestamp },
    Next { path: PathBuf, ts: Timestamp },
    Prev { path: PathBuf, ts: Timestamp },
}

fn encode_frame(frame: &DecodedFrame, elapsed_ms: u64) -> Result<ScrubFrameResult, String> {
    let mut png_buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_buf, frame.width, frame.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&frame.data).map_err(|e| e.to_string())?;
    }
    let encoded = general_purpose::STANDARD.encode(&png_buf);
    Ok(ScrubFrameResult {
        data_url: format!("data:image/png;base64,{encoded}"),
        width: frame.width,
        height: frame.height,
        pts_seconds: frame.pts.to_seconds(),
        latency_ms: elapsed_ms,
    })
}

fn empty_result(elapsed_ms: u64) -> ScrubFrameResult {
    ScrubFrameResult {
        data_url: String::new(),
        width: 0,
        height: 0,
        pts_seconds: 0.0,
        latency_ms: elapsed_ms,
    }
}

/// Run one scrub operation on a blocking thread.
///
/// The decode + PNG encode work is heavy; holding the state mutex inside an
/// async command (the previous shape) blocked a Tokio worker for the whole
/// operation and stalled every other command queued behind the runtime.
/// `spawn_blocking` keeps scrubs serialized on the shared session (required
/// for correctness) without occupying async workers.
async fn run_scrub(scrub: Arc<Mutex<ScrubState>>, op: ScrubOp) -> Result<ScrubFrameResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        let mut s = scrub.lock().map_err(|e| e.to_string())?;
        let session = s.session.get_or_insert_with(ScrubSession::new);

        let frame: Option<DecodedFrame> = match &op {
            ScrubOp::Seek { path, ts } => {
                session
                    .seek_to_file(path, *ts)
                    .map_err(|e| e.to_string())?
                    .frame
            }
            ScrubOp::Next { path, ts } | ScrubOp::Prev { path, ts } => {
                // Ensure the session is open on the requested file and positioned.
                if session.current_path() != Some(path.as_path()) {
                    session.open_file(path).map_err(|e| e.to_string())?;
                    let _ = session.seek(*ts);
                } else if session.current_pts().is_none() {
                    let _ = session.seek(*ts);
                }
                match &op {
                    ScrubOp::Next { .. } => session.next_frame().map_err(|e| e.to_string())?,
                    _ => session.prev_frame().map_err(|e| e.to_string())?,
                }
            }
        };

        let elapsed = start.elapsed().as_millis() as u64;
        s.latency.record(elapsed);
        match &frame {
            Some(f) => encode_frame(f, elapsed),
            None => Ok(empty_result(elapsed)),
        }
    })
    .await
    .map_err(|e| format!("scrub task failed: {e}"))?
}

fn scrub_timestamp(seconds: f64) -> Result<Timestamp, String> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(format!(
            "scrub position must be finite and >= 0, got {seconds}"
        ));
    }
    let tb = Timebase::new(1, 1_000_000);
    Ok(Timestamp::new((seconds * 1_000_000.0) as i64, tb))
}

#[command]
pub async fn player_scrub_seek(
    scrub: State<'_, Arc<Mutex<ScrubState>>>,
    path: String,
    seconds: f64,
) -> Result<ScrubFrameResult, String> {
    let ts = scrub_timestamp(seconds)?;
    run_scrub(
        scrub.inner().clone(),
        ScrubOp::Seek {
            path: PathBuf::from(path),
            ts,
        },
    )
    .await
}

#[command]
pub async fn player_scrub_next_frame(
    scrub: State<'_, Arc<Mutex<ScrubState>>>,
    path: String,
    seconds: f64,
) -> Result<ScrubFrameResult, String> {
    let ts = scrub_timestamp(seconds)?;
    run_scrub(
        scrub.inner().clone(),
        ScrubOp::Next {
            path: PathBuf::from(path),
            ts,
        },
    )
    .await
}

#[command]
pub async fn player_scrub_prev_frame(
    scrub: State<'_, Arc<Mutex<ScrubState>>>,
    path: String,
    seconds: f64,
) -> Result<ScrubFrameResult, String> {
    let ts = scrub_timestamp(seconds)?;
    run_scrub(
        scrub.inner().clone(),
        ScrubOp::Prev {
            path: PathBuf::from(path),
            ts,
        },
    )
    .await
}

#[command]
pub async fn scrub_latency(
    handle: State<'_, Arc<Mutex<ScrubState>>>,
) -> Result<LatencyInfo, String> {
    let s = handle.lock().map_err(|e| e.to_string())?;
    Ok(LatencyInfo {
        p50_ms: s.latency.p50().unwrap_or(0),
        p95_ms: s.latency.p95().unwrap_or(0),
        count: s.latency.samples.len() as u32,
    })
}
