use crate::state::{LatencyInfo, ScrubFrameResult, ScrubGeneration, ScrubState};
use base64::engine::general_purpose;
use base64::Engine as _;
use frameforge_core_types::{Timebase, Timestamp};
use frameforge_scrub_engine::{DecodedFrame, ScrubSession};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{command, State};

/// Which scrub operation to run on the shared session (on a blocking thread).
enum ScrubOp {
    Seek {
        path: PathBuf,
        ts: Timestamp,
        generation: u64,
    },
    Next {
        path: PathBuf,
        ts: Timestamp,
        generation: u64,
    },
    Prev {
        path: PathBuf,
        ts: Timestamp,
        generation: u64,
    },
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
///
/// Latest-wins: each scrub command allocates a generation from
/// [`ScrubGeneration`], which lives OUTSIDE the scrub-session mutex.
/// The blocking task checks its generation (a) before touching the session
/// mutex, so work superseded while queued behind a long decode is dropped
/// without queueing behind the lock at all, (b) after acquiring the lock,
/// and (c) after decoding, so a seek that arrived mid-decode discards the
/// stale frame instead of returning it. Because allocation needs no lock,
/// command handlers never block a runtime worker on the session mutex.
async fn run_scrub(
    scrub: Arc<Mutex<ScrubState>>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    op: ScrubOp,
) -> Result<ScrubFrameResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();

        // Extract the generation from the op first (no lock needed).
        let my_generation = match &op {
            ScrubOp::Seek { generation, .. }
            | ScrubOp::Next { generation, .. }
            | ScrubOp::Prev { generation, .. } => *generation,
        };

        // (a) Superseded while queued: drop before taking the session lock.
        // No latency sample — no decode work was performed for this op.
        if my_generation != generation.load(Ordering::Relaxed) {
            return Ok(empty_result(start.elapsed().as_millis() as u64));
        }

        let mut s = scrub.lock().map_err(|e| e.to_string())?;

        // (b) Superseded while waiting for the lock: drop before decoding.
        if my_generation != generation.load(Ordering::Relaxed) {
            let elapsed = start.elapsed().as_millis() as u64;
            return Ok(empty_result(elapsed));
        }

        // Get or create session and do the frame operations in a nested scope
        // so the mutable borrow of s.session ends before we check generation again.
        let frame: Option<DecodedFrame> = {
            let session = s.session.get_or_insert_with(ScrubSession::new);
            match &op {
                ScrubOp::Seek { path, ts, .. } => {
                    session
                        .seek_to_file(path, *ts)
                        .map_err(|e| e.to_string())?
                        .frame
                }
                ScrubOp::Next { path, ts, .. } | ScrubOp::Prev { path, ts, .. } => {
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
            }
        }; // session dropped here, mutable borrow of s.session ends

        // (c) Superseded while decoding (possible now that the counter is
        // lock-free): discard the stale frame. The session position may
        // already have moved, but the superseding operation re-seeks the
        // shared session before decoding its own frame, so no state is
        // corrupted — only the stale result is dropped.
        if my_generation != generation.load(Ordering::Relaxed) {
            let elapsed = start.elapsed().as_millis() as u64;
            s.latency.record(elapsed);
            return Ok(empty_result(elapsed));
        }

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

/// Allocate the next generation number for a scrub operation. Lock-free:
/// this runs on the async runtime and must never block on the scrub
/// session mutex (which a running decode holds for its whole duration).
fn next_generation(generation: &ScrubGeneration) -> u64 {
    generation.next()
}

#[command]
pub async fn player_scrub_seek(
    scrub: State<'_, Arc<Mutex<ScrubState>>>,
    generation: State<'_, ScrubGeneration>,
    path: String,
    seconds: f64,
) -> Result<ScrubFrameResult, String> {
    let ts = scrub_timestamp(seconds)?;
    let gen = next_generation(generation.inner());
    run_scrub(
        scrub.inner().clone(),
        generation.inner().counter_handle(),
        ScrubOp::Seek {
            path: PathBuf::from(path),
            ts,
            generation: gen,
        },
    )
    .await
}

#[command]
pub async fn player_scrub_next_frame(
    scrub: State<'_, Arc<Mutex<ScrubState>>>,
    generation: State<'_, ScrubGeneration>,
    path: String,
    seconds: f64,
) -> Result<ScrubFrameResult, String> {
    let ts = scrub_timestamp(seconds)?;
    let gen = next_generation(generation.inner());
    run_scrub(
        scrub.inner().clone(),
        generation.inner().counter_handle(),
        ScrubOp::Next {
            path: PathBuf::from(path),
            ts,
            generation: gen,
        },
    )
    .await
}

#[command]
pub async fn player_scrub_prev_frame(
    scrub: State<'_, Arc<Mutex<ScrubState>>>,
    generation: State<'_, ScrubGeneration>,
    path: String,
    seconds: f64,
) -> Result<ScrubFrameResult, String> {
    let ts = scrub_timestamp(seconds)?;
    let gen = next_generation(generation.inner());
    run_scrub(
        scrub.inner().clone(),
        generation.inner().counter_handle(),
        ScrubOp::Prev {
            path: PathBuf::from(path),
            ts,
            generation: gen,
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
