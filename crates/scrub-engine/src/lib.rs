//! scrub-engine: latest-wins seeking and frame-accurate preview.
//!
//! Algorithm (see specs/08-key-algorithms.md):
//!   1. av_seek_frame to the keyframe at-or-before target PTS.
//!   2. Decode forward, discarding frames before target.
//!   3. Latest-wins cancellation: a newer seek aborts the in-flight decode.
//!   4. Low-res preview while dragging; exact full-res frame on release.
//!
//! Decode is performed with ffmpeg-next directly (not mpv), because mpv is a
//! player abstraction and does not expose decoded frames in memory. mpv-adapter
//! remains the playback path; scrub-engine provides the seek targets that
//! mpv-adapter executes for playback scrubbing.

#![allow(clippy::never_loop, unreachable_code)]

use ffmpeg_next::{codec, decoder, media, threading, util::error::Error as FfmpegError};
use frameforge_core_types::{FrameForgeError, Result, Timebase, Timestamp};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Opaque handle to a decoded frame (pixel data owned by the caller/decoder).
#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub pts: Timestamp,
    pub width: u32,
    pub height: u32,
    /// Raw RGBA pixel bytes (low-copy path keeps this on GPU until upload).
    pub data: Vec<u8>,
}

/// Cancellation token shared between the UI and the decode task.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
    /// Clear a previous cancellation (H5: a cancelled token must not poison
    /// every later seek of the reused session).
    pub fn reset(&self) {
        self.cancelled.store(false, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Result of a latest-wins scrub: only the most recent target is delivered.
#[derive(Debug, Clone)]
pub struct ScrubResult {
    pub target: Timestamp,
    pub frame: Option<DecodedFrame>,
    pub cancelled: bool,
}

/// Latest-wins scrub session.
pub struct ScrubSession {
    // H5: token is private; external code cancels via `cancel()` and
    // `open_file` resets it, so a stale cancellation can never leak in
    // through a retained clone.
    token: CancelToken,
    ictx: Option<ffmpeg_next::format::context::Input>,
    decoder: Option<decoder::Video>,
    video_stream_idx: Option<usize>,
    time_base: Option<ffmpeg_next::Rational>,
    current_path: Option<std::path::PathBuf>,
    /// Current frame PTS (in stream time base) for next/prev frame navigation.
    current_pts: Option<i64>,
    /// Declared frame rate (r_frame_rate preferred, then avg_frame_rate,
    /// then the decoder's), used to derive the prev-frame step (M6).
    frame_rate: Option<ffmpeg_next::Rational>,
    /// Last observed inter-frame PTS delta (stream time base), used as the
    /// prev-frame step fallback when no declared rate exists (M6).
    last_frame_step_tb: Option<i64>,
    sws_cache: SwsCache,
}

impl std::fmt::Debug for ScrubSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrubSession")
            .field("token", &self.token)
            .field("video_stream_idx", &self.video_stream_idx)
            .field("time_base", &self.time_base)
            .field("current_path", &self.current_path)
            .field("has_ictx", &self.ictx.is_some())
            .field("has_decoder", &self.decoder.is_some())
            .finish()
    }
}

impl ScrubSession {
    pub fn new() -> Self {
        Self {
            token: CancelToken::new(),
            ictx: None,
            decoder: None,
            video_stream_idx: None,
            time_base: None,
            current_path: None,
            current_pts: None,
            frame_rate: None,
            last_frame_step_tb: None,
            sws_cache: SwsCache::new(),
        }
    }

    /// Cancel any in-flight decode (latest-wins: a newer seek supersedes it).
    pub fn cancel(&self) {
        self.token.cancel();
    }

    /// Path of the currently open file, if any.
    pub fn current_path(&self) -> Option<&Path> {
        self.current_path.as_deref()
    }

    /// PTS (stream time base) of the last delivered frame, if any.
    pub fn current_pts(&self) -> Option<i64> {
        self.current_pts
    }

    /// One frame's duration in stream time-base units (M6).
    ///
    /// Prefer the stream's declared rate; fall back to the last observed
    /// inter-frame PTS delta (packet/frame differencing). If neither is
    /// known, return 1 unit: the prev-frame seek then lands at-or-before
    /// the preceding keyframe anyway and the forward scan still selects
    /// the true predecessor, so the fallback only costs scan length.
    fn frame_step_tb(&self, time_base: ffmpeg_next::Rational) -> i64 {
        if time_base.0 > 0 && time_base.1 > 0 {
            if let Some(rate) = self.frame_rate.filter(|r| r.0 > 0 && r.1 > 0) {
                let interval_seconds = rate.1 as f64 / rate.0 as f64;
                let tb_seconds = time_base.0 as f64 / time_base.1 as f64;
                if tb_seconds > 0.0 {
                    let step = (interval_seconds / tb_seconds).round() as i64;
                    if step >= 1 {
                        return step;
                    }
                }
            }
        }
        self.last_frame_step_tb.filter(|d| *d > 0).unwrap_or(1)
    }

    /// Open a file and initialize the decoder. If the same file is already open,
    /// this does nothing. If a different file is open, it closes the old one first.
    pub fn open_file(&mut self, path: &Path) -> Result<()> {
        // H5: every (re)open starts uncanceled — otherwise the first cancel
        // would poison all later seeks of this reused session. Done before
        // the same-path early return so seek_to_file on the open file also
        // clears a stale cancellation.
        self.token.reset();

        // If already open with the same path, do nothing.
        if let Some(ref current) = self.current_path {
            if current == path {
                return Ok(());
            }
        }

        // Close any existing session.
        self.close();

        ffmpeg_next::init()
            .map_err(|e| FrameForgeError::Probe(format!("ffmpeg init failed: {e}")))?;
        ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Fatal);

        let ictx = ffmpeg_next::format::input(path)
            .map_err(|e| FrameForgeError::Probe(format!("format::input failed: {e}")))?;

        // Collect stream info we need before seeking (Stream borrows ictx).
        let (video_stream_idx, time_base, codecpar, declared_rate) = {
            let mut idx: Option<u32> = None;
            let mut tb: Option<ffmpeg_next::Rational> = None;
            let mut par: Option<ffmpeg_next::codec::Parameters> = None;
            let mut rate: Option<ffmpeg_next::Rational> = None;

            for stream in ictx.streams() {
                if stream.parameters().medium() == media::Type::Video {
                    idx = Some(stream.index() as u32);
                    tb = Some(stream.time_base());
                    par = Some(stream.parameters().clone());
                    // M6: r_frame_rate (`rate()`) is the canonical declared
                    // rate; avg_frame_rate can lie on TS/VFR streams.
                    let valid = |r: ffmpeg_next::Rational| r.0 > 0 && r.1 > 0;
                    let declared = stream.rate();
                    rate = if valid(declared) {
                        Some(declared)
                    } else {
                        let avg = stream.avg_frame_rate();
                        if valid(avg) {
                            Some(avg)
                        } else {
                            None
                        }
                    };
                    break;
                }
            }

            let idx = idx.ok_or_else(|| FrameForgeError::Probe("no video stream found".into()))?;
            let tb = tb.ok_or_else(|| FrameForgeError::Probe("no video time base".into()))?;
            let par =
                par.ok_or_else(|| FrameForgeError::Probe("no video codec parameters".into()))?;
            (idx, tb, par, rate)
        };

        // Find the decoder for the video stream.
        let codec_id = codecpar.id();
        let mut ctx = codec::Context::from_parameters(codecpar.clone()).map_err(|e| {
            FrameForgeError::Probe(format!(
                "decoder context creation failed (codec={:?}): {e}",
                codec_id
            ))
        })?;
        // NOTE: threading::Config.safe exists only without the ffmpeg_6_0
        // feature (FFmpeg >= 6, e.g. Ubuntu 24.04, drops the field), so the
        // literal cannot name it unconditionally. ..Default keeps this
        // compiling on both library generations.
        ctx.set_threading(threading::Config {
            kind: threading::Type::Frame,
            count: 0,
            ..Default::default()
        });
        // .video() finds the right decoder and opens it in one call (avcodec_open2 with codec).
        let decoder = ctx.decoder().video().map_err(|e| {
            FrameForgeError::Probe(format!("decoder open failed (codec={:?}): {e}", codec_id))
        })?;

        // Decoder-reported rate is the last resort for the M6 step estimate.
        let frame_rate =
            declared_rate.or_else(|| decoder.frame_rate().filter(|r| r.0 > 0 && r.1 > 0));

        self.ictx = Some(ictx);
        self.decoder = Some(decoder);
        self.video_stream_idx = Some(video_stream_idx as usize);
        self.time_base = Some(time_base);
        self.current_path = Some(path.to_path_buf());
        self.current_pts = None;
        self.frame_rate = frame_rate;
        self.last_frame_step_tb = None;

        Ok(())
    }

    /// Seek to a timestamp using the already-open decoder/context.
    /// Call `open_file` first, or this will return an error.
    pub fn seek(&mut self, target: Timestamp) -> Result<ScrubResult> {
        // H5: reset the cancel token at the start of every seek so a
        // previous cancellation doesn't poison this new seek (the token
        // is shared across the session lifetime).
        self.token.reset();

        let Self {
            token,
            ictx,
            decoder,
            video_stream_idx,
            time_base,
            sws_cache,
            current_pts,
            last_frame_step_tb,
            ..
        } = self;

        let video_stream_idx = video_stream_idx.ok_or_else(|| {
            FrameForgeError::Seek("no video stream index; call open_file first".into())
        })?;

        let time_base = time_base
            .ok_or_else(|| FrameForgeError::Seek("no time base; call open_file first".into()))?;

        let ictx = ictx
            .as_mut()
            .ok_or_else(|| FrameForgeError::Seek("no file open; call open_file first".into()))?;
        let decoder = decoder
            .as_mut()
            .ok_or_else(|| FrameForgeError::Seek("no decoder open; call open_file first".into()))?;

        // Seek uses AV_TIME_BASE (microseconds), so convert target seconds.
        let target_seconds = target.to_seconds();
        let target_us = (target_seconds * 1_000_000.0) as i64;

        // av_seek_frame to the keyframe at-or-before target.
        // Seek range: from beginning of file up to target PTS.
        ictx.seek(target_us, i64::MIN..target_us)
            .map_err(|e| FrameForgeError::Seek(format!("seek failed: {e}")))?;

        // Flush decoder buffers after seek (proper API, not EOF-inducing empty packet).
        decoder.flush();

        // Decode forward, discarding frames before target (H6/M6).
        // State machine: hold at most one pending packet; on send EAGAIN
        // drain available frames first, then retry the same packet. After
        // the packet iterator is exhausted, send_eof() flushes the decoder
        // and draining continues until receive reports Eof, so buffered
        // tail frames are not lost.
        let tb_seconds = time_base.0 as f64 / time_base.1 as f64;
        let mut frame = ffmpeg_next::util::frame::Video::empty();
        let mut found: Option<DecodedFrame> = None;
        let mut fallback_pts: Option<i64> = None;
        let mut last_pts: Option<i64> = None;
        let mut pending: Option<ffmpeg_next::Packet> = None;
        let mut exhausted = false;
        let mut eof_sent = false;
        let mut iter = ictx.packets();

        'outer: loop {
            if found.is_some() {
                break;
            }
            if token.is_cancelled() {
                return Ok(ScrubResult {
                    target,
                    frame: None,
                    cancelled: true,
                });
            }

            if pending.is_none() && !exhausted {
                match iter.next() {
                    Some((_stream, pkt)) => {
                        if pkt.stream() != video_stream_idx {
                            continue 'outer;
                        }
                        fallback_pts = pkt.pts();
                        pending = Some(pkt);
                    }
                    None => exhausted = true,
                }
            }

            if let Some(pkt) = pending.as_ref() {
                match decoder.send_packet(pkt) {
                    Ok(()) => pending = None,
                    Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => {
                        // Decoder output full: drain below, then retry.
                    }
                    Err(e) => {
                        return Err(FrameForgeError::Probe(format!("send_packet failed: {e}")))
                    }
                }
            } else if exhausted && !eof_sent {
                match decoder.send_eof() {
                    Ok(()) => eof_sent = true,
                    Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => {}
                    Err(e) => return Err(FrameForgeError::Probe(format!("send_eof failed: {e}"))),
                }
            }

            #[allow(clippy::never_loop)]
            loop {
                if token.is_cancelled() {
                    return Ok(ScrubResult {
                        target,
                        frame: None,
                        cancelled: true,
                    });
                }
                match receive_one(decoder, &mut frame, fallback_pts)? {
                    RecvOutcome::Frame(frame_pts) => {
                        note_frame_delta(last_frame_step_tb, &mut last_pts, frame_pts);
                        let frame_seconds = frame_pts as f64 * tb_seconds;
                        if frame_seconds >= target_seconds - 1e-6 {
                            // Found the target frame (or first at/after target).
                            let out_w = frame.width();
                            let out_h = frame.height();
                            let data = video_frame_to_rgba(&frame, sws_cache, out_w, out_h)?;
                            *current_pts = Some(frame_pts);
                            found = Some(DecodedFrame {
                                pts: Timestamp::new(
                                    frame_pts,
                                    Timebase::new(time_base.0 as i64, time_base.1 as i64),
                                ),
                                width: frame.width(),
                                height: frame.height(),
                                data,
                            });
                            break 'outer;
                        }
                        // Discard frame before target; keep draining.
                    }
                    RecvOutcome::Again => break,
                    RecvOutcome::Eof => break 'outer,
                }
                if eof_sent {
                    break 'outer;
                }
            }
        }

        match found {
            Some(f) => Ok(ScrubResult {
                target,
                frame: Some(f),
                cancelled: false,
            }),
            None => Err(FrameForgeError::Seek(
                "no frame found at or after target PTS".into(),
            )),
        }
    }

    /// Convenience method: open file (if needed) and seek in one call.
    /// Reuses the open decoder if the file hasn't changed.
    pub fn seek_to_file(&mut self, path: &Path, target: Timestamp) -> Result<ScrubResult> {
        self.open_file(path)?;
        self.seek(target)
    }

    /// Close the current file and clean up resources.
    pub fn close(&mut self) {
        self.decoder = None;
        self.ictx = None;
        self.video_stream_idx = None;
        self.time_base = None;
        self.current_path = None;
        self.current_pts = None;
        self.frame_rate = None;
        self.last_frame_step_tb = None;
    }

    /// Get the next frame from the current decode position.
    /// Continues decoding from where the last seek/next_frame left off.
    pub fn next_frame(&mut self) -> Result<Option<DecodedFrame>> {
        if self.token.is_cancelled() {
            return Ok(None);
        }

        let ictx = self
            .ictx
            .as_mut()
            .ok_or_else(|| FrameForgeError::Seek("no file open; call open_file first".into()))?;
        let decoder = self
            .decoder
            .as_mut()
            .ok_or_else(|| FrameForgeError::Seek("no decoder open; call open_file first".into()))?;
        let video_stream_idx = self.video_stream_idx.ok_or_else(|| {
            FrameForgeError::Seek("no video stream index; call open_file first".into())
        })?;
        let time_base = self
            .time_base
            .ok_or_else(|| FrameForgeError::Seek("no time base; call open_file first".into()))?;

        let mut frame = ffmpeg_next::util::frame::Video::empty();
        let mut last_pts: Option<i64> = self.current_pts;
        let fallback_pts: Option<i64> = None;

        // A previous call may have left frames buffered in the decoder
        // (it returns after the first frame). Drain those first so none
        // are lost when the packet iterator is already at EOF (M6).
        #[allow(clippy::never_loop)]
        loop {
            if self.token.is_cancelled() {
                return Ok(None);
            }
            match receive_one(decoder, &mut frame, fallback_pts)? {
                RecvOutcome::Frame(frame_pts) => {
                    note_frame_delta(&mut self.last_frame_step_tb, &mut last_pts, frame_pts);
                    let out_w = frame.width();
                    let out_h = frame.height();
                    let data = video_frame_to_rgba(&frame, &mut self.sws_cache, out_w, out_h)?;
                    let frame_tb = Timebase::new(time_base.0 as i64, time_base.1 as i64);
                    self.current_pts = Some(frame_pts);
                    return Ok(Some(DecodedFrame {
                        pts: Timestamp::new(frame_pts, frame_tb),
                        width: frame.width(),
                        height: frame.height(),
                        data,
                    }));
                }
                RecvOutcome::Again => break,
                RecvOutcome::Eof => return Ok(None),
            }
        }

        // Continue decoding from current position, draining every frame
        // the decoder yields per packet (not one receive per packet) and
        // flushing with send_eof at the end (H6/M6).
        let mut fallback_pts: Option<i64> = None;
        let mut pending: Option<ffmpeg_next::Packet> = None;
        let mut exhausted = false;
        let mut eof_sent = false;
        let mut iter = ictx.packets();

        'outer: loop {
            if self.token.is_cancelled() {
                return Ok(None);
            }
            if pending.is_none() && !exhausted {
                match iter.next() {
                    Some((_stream, pkt)) => {
                        if pkt.stream() != video_stream_idx {
                            continue 'outer;
                        }
                        fallback_pts = pkt.pts();
                        pending = Some(pkt);
                    }
                    None => exhausted = true,
                }
            }

            if let Some(pkt) = pending.as_ref() {
                match decoder.send_packet(pkt) {
                    Ok(()) => pending = None,
                    Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => {}
                    Err(e) => {
                        return Err(FrameForgeError::Probe(format!("send_packet failed: {e}")))
                    }
                }
            } else if exhausted && !eof_sent {
                match decoder.send_eof() {
                    Ok(()) => eof_sent = true,
                    Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => {}
                    Err(e) => return Err(FrameForgeError::Probe(format!("send_eof failed: {e}"))),
                }
            }

            loop {
                if self.token.is_cancelled() {
                    return Ok(None);
                }
                match receive_one(decoder, &mut frame, fallback_pts)? {
                    RecvOutcome::Frame(frame_pts) => {
                        note_frame_delta(&mut self.last_frame_step_tb, &mut last_pts, frame_pts);
                        let out_w = frame.width();
                        let out_h = frame.height();
                        let data = video_frame_to_rgba(&frame, &mut self.sws_cache, out_w, out_h)?;
                        let frame_tb = Timebase::new(time_base.0 as i64, time_base.1 as i64);
                        self.current_pts = Some(frame_pts);
                        return Ok(Some(DecodedFrame {
                            pts: Timestamp::new(frame_pts, frame_tb),
                            width: frame.width(),
                            height: frame.height(),
                            data,
                        }));
                    }
                    RecvOutcome::Again => break,
                    RecvOutcome::Eof => break 'outer,
                }
                if eof_sent {
                    break 'outer;
                }
            }
        }

        // End of stream reached.
        Ok(None)
    }

    /// Get the previous frame by seeking back to the keyframe at or before
    /// (current_pts - 1 frame duration) and decoding forward.
    pub fn prev_frame(&mut self) -> Result<Option<DecodedFrame>> {
        if self.token.is_cancelled() {
            return Ok(None);
        }

        let current_pts = self.current_pts.ok_or_else(|| {
            FrameForgeError::Seek("no current frame position; call seek first".into())
        })?;

        // M6: derive the step BEFORE taking &mut field borrows (the helper
        // takes &self). Declared rate first, then last observed inter-frame
        // delta; see `frame_step_tb`.
        let time_base_for_step = self
            .time_base
            .ok_or_else(|| FrameForgeError::Seek("no time base; call open_file first".into()))?;
        let frame_duration_tb = self.frame_step_tb(time_base_for_step);

        let ictx = self
            .ictx
            .as_mut()
            .ok_or_else(|| FrameForgeError::Seek("no file open; call open_file first".into()))?;
        let decoder = self
            .decoder
            .as_mut()
            .ok_or_else(|| FrameForgeError::Seek("no decoder open; call open_file first".into()))?;
        let video_stream_idx = self.video_stream_idx.ok_or_else(|| {
            FrameForgeError::Seek("no video stream index; call open_file first".into())
        })?;
        let time_base = self
            .time_base
            .ok_or_else(|| FrameForgeError::Seek("no time base; call open_file first".into()))?;

        let tb_seconds = time_base.0 as f64 / time_base.1 as f64;

        // Seek to slightly before current_pts to land on the previous keyframe.
        let target_pts = current_pts.saturating_sub(frame_duration_tb);

        // Convert stream time-base units to microseconds for seek (AV_TIME_BASE).
        let target_us = (target_pts as f64 * tb_seconds * 1_000_000.0) as i64;

        // Seek to keyframe at or before target.
        ictx.seek(target_us, i64::MIN..target_us)
            .map_err(|e| FrameForgeError::Seek(format!("seek failed: {e}")))?;

        // Flush decoder buffers after seek.
        decoder.flush();

        // Decode forward to find the frame just before current_pts (H6/M6).
        // Keep only the unconverted candidate frame (a cheap AVFrame ref);
        // convert to RGBA exactly once, when the predecessor is known,
        // instead of converting (and discarding) every frame in the GOP.
        let current_seconds = current_pts as f64 * tb_seconds;
        let mut frame = ffmpeg_next::util::frame::Video::empty();
        let mut candidate: Option<(ffmpeg_next::util::frame::Video, i64)> = None;
        let mut last_pts: Option<i64> = None;
        let mut fallback_pts: Option<i64> = None;
        let mut pending: Option<ffmpeg_next::Packet> = None;
        let mut exhausted = false;
        let mut eof_sent = false;
        let mut iter = ictx.packets();

        'outer: loop {
            if self.token.is_cancelled() {
                return Ok(None);
            }
            if pending.is_none() && !exhausted {
                match iter.next() {
                    Some((_stream, pkt)) => {
                        if pkt.stream() != video_stream_idx {
                            continue 'outer;
                        }
                        fallback_pts = pkt.pts();
                        pending = Some(pkt);
                    }
                    None => exhausted = true,
                }
            }

            if let Some(pkt) = pending.as_ref() {
                match decoder.send_packet(pkt) {
                    Ok(()) => pending = None,
                    Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => {}
                    Err(e) => {
                        return Err(FrameForgeError::Probe(format!("send_packet failed: {e}")))
                    }
                }
            } else if exhausted && !eof_sent {
                match decoder.send_eof() {
                    Ok(()) => eof_sent = true,
                    Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => {}
                    Err(e) => return Err(FrameForgeError::Probe(format!("send_eof failed: {e}"))),
                }
            }

            #[allow(clippy::never_loop)]
            loop {
                if self.token.is_cancelled() {
                    return Ok(None);
                }
                match receive_one(decoder, &mut frame, fallback_pts)? {
                    RecvOutcome::Frame(frame_pts) => {
                        note_frame_delta(&mut self.last_frame_step_tb, &mut last_pts, frame_pts);
                        let frame_seconds = frame_pts as f64 * tb_seconds;
                        if frame_seconds >= current_seconds - 1e-6 {
                            // Reached/passed current frame: candidate (if
                            // any) is the predecessor. Convert it once below.
                            break 'outer;
                        }
                        candidate = Some((frame.clone(), frame_pts));
                    }
                    RecvOutcome::Again => break,
                    RecvOutcome::Eof => break 'outer,
                }
                if eof_sent {
                    break 'outer;
                }
            }
        }

        // Convert the single candidate frame (or report start-of-stream).
        match candidate {
            Some((candidate_frame, candidate_pts)) => {
                let out_w = candidate_frame.width();
                let out_h = candidate_frame.height();
                let data =
                    video_frame_to_rgba(&candidate_frame, &mut self.sws_cache, out_w, out_h)?;
                let frame_tb = Timebase::new(time_base.0 as i64, time_base.1 as i64);
                self.current_pts = Some(candidate_pts);
                Ok(Some(DecodedFrame {
                    pts: Timestamp::new(candidate_pts, frame_tb),
                    width: candidate_frame.width(),
                    height: candidate_frame.height(),
                    data,
                }))
            }
            None => Ok(None),
        }
    }
}

/// Outcome of one `receive_frame` attempt, with ffmpeg's EAGAIN/EOF
/// distinguished from real decode errors (H6).
enum RecvOutcome {
    Frame(i64),
    Again,
    Eof,
}

/// Effective frame PTS (M6): frame pts, else best-effort timestamp, else
/// the producing packet's pts — never a bare NOPTS-as-0 guess when a
/// packet pts is available.
fn effective_frame_pts(frame: &ffmpeg_next::util::frame::Video, fallback: Option<i64>) -> i64 {
    frame
        .pts()
        .or_else(|| frame.timestamp())
        .or(fallback)
        .unwrap_or(0)
}

/// Receive one frame, mapping EAGAIN -> Again and EOF -> Eof; any other
/// ffmpeg error is propagated instead of collapsing to a silent break.
fn receive_one(
    decoder: &mut decoder::Video,
    frame: &mut ffmpeg_next::util::frame::Video,
    fallback_pts: Option<i64>,
) -> Result<RecvOutcome> {
    match decoder.receive_frame(frame) {
        Ok(()) => Ok(RecvOutcome::Frame(effective_frame_pts(frame, fallback_pts))),
        Err(FfmpegError::Eof) => Ok(RecvOutcome::Eof),
        Err(FfmpegError::Other { errno }) if errno == libc::EAGAIN => Ok(RecvOutcome::Again),
        Err(e) => Err(FrameForgeError::Probe(format!(
            "decode receive failed: {e}"
        ))),
    }
}

/// Record an inter-frame PTS delta for the M6 prev-frame step fallback.
fn note_frame_delta(slot: &mut Option<i64>, last: &mut Option<i64>, pts: i64) {
    if let Some(prev) = *last {
        if pts > prev {
            *slot = Some(pts - prev);
        }
    }
    *last = Some(pts);
}

/// A thread-safe handle to an FFmpeg `SwsContext` software scaler.
///
/// `ffmpeg_next::software::scaling::Context` wraps `*mut SwsContext`, a raw
/// pointer, so it is neither `Send` nor `Sync` by default. This newtype
/// manually implements both markers. That is sound because:
///
///   * Ownership is never shared between threads: `Send` is safe since the
///     pointer is just an address and FFmpeg does not bind a scaler to the
///     thread that created it.
///   * All mutation goes through `&mut self` (e.g. `run`), which Rust enforces,
///     and the tauri layer serializes every access behind `Mutex<ScrubState>`,
///     so `&Self` can never observe unsynchronized mutation (`Sync`).
struct SwsContextHandle(ffmpeg_next::software::scaling::Context);

// SAFETY: See the safety comment on `SwsContextHandle`.
unsafe impl Send for SwsContextHandle {}
unsafe impl Sync for SwsContextHandle {}

impl SwsContextHandle {
    pub fn get(
        src_format: ffmpeg_next::format::Pixel,
        src_w: u32,
        src_h: u32,
        dst_format: ffmpeg_next::format::Pixel,
        dst_w: u32,
        dst_h: u32,
        flags: ffmpeg_next::software::scaling::Flags,
    ) -> std::result::Result<Self, ffmpeg_next::Error> {
        ffmpeg_next::software::scaling::Context::get(
            src_format, src_w, src_h, dst_format, dst_w, dst_h, flags,
        )
        .map(Self)
    }

    pub fn run(
        &mut self,
        input: &ffmpeg_next::frame::Video,
        output: &mut ffmpeg_next::frame::Video,
    ) -> std::result::Result<(), ffmpeg_next::Error> {
        self.0.run(input, output)
    }
}

/// Cache for a single SWS (software scaler) context to avoid recreating it per frame.
/// The context is keyed on (src_w, src_h, src_fmt_i32, out_w, out_h) and reused across frames.
struct SwsCache {
    ctx: Option<SwsContextHandle>,
    key: Option<(u32, u32, i32, u32, u32)>, // src w,h,fmt + dst w,h
}

impl SwsCache {
    pub fn new() -> Self {
        Self {
            ctx: None,
            key: None,
        }
    }
}

/// Convert a ffmpeg-next Video frame to raw RGBA bytes using swscale.
/// Uses a cached SWS context to avoid recreating it per frame — essential for
/// real-time scrubbing performance.
fn video_frame_to_rgba(
    frame: &ffmpeg_next::util::frame::Video,
    cache: &mut SwsCache,
    out_w: u32,
    out_h: u32,
) -> std::result::Result<Vec<u8>, FrameForgeError> {
    let src_width = frame.width();
    let src_height = frame.height();
    let src_pixel = frame.format();
    let src_format = src_pixel as i32;
    let key = (src_width, src_height, src_format, out_w, out_h);

    if cache.ctx.is_none() || cache.key != Some(key) {
        cache.ctx = Some(
            SwsContextHandle::get(
                src_pixel,
                src_width,
                src_height,
                ffmpeg_next::format::Pixel::RGBA,
                out_w,
                out_h,
                ffmpeg_next::software::scaling::Flags::FAST_BILINEAR,
            )
            .map_err(|e| FrameForgeError::Probe(format!("sws create failed: {e}")))?,
        );
        cache.key = Some(key);
    }
    let scaler = cache.ctx.as_mut().unwrap();
    let mut rgba = ffmpeg_next::frame::Video::empty();
    scaler
        .run(frame, &mut rgba)
        .map_err(|e| FrameForgeError::Probe(format!("sws run failed: {e}")))?;
    // نسخ صف صف (الـ stride فيه padding)
    let stride = rgba.stride(0);
    let row = out_w as usize * 4;
    let data = rgba.data(0);
    // M6: never slice past the frame buffer on a short stride.
    if stride < row {
        return Err(FrameForgeError::Probe(format!(
            "sws stride {stride} smaller than RGBA row {row}"
        )));
    }
    let mut out = Vec::with_capacity(row * out_h as usize);
    for y in 0..out_h as usize {
        let start = y * stride;
        let end = start + row;
        if end > data.len() {
            return Err(FrameForgeError::Probe(format!(
                "sws frame too small: row {y} needs bytes {start}..{end}, buffer has {}",
                data.len()
            )));
        }
        out.extend_from_slice(&data[start..end]);
    }
    Ok(out)
}
impl Default for ScrubSession {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_token_toggle() {
        let t = CancelToken::new();
        assert!(!t.is_cancelled());
        t.cancel();
        assert!(t.is_cancelled());
        t.reset();
        assert!(!t.is_cancelled());
    }

    #[test]
    fn scrub_result_default_fields() {
        let ts = Timestamp::new(0, Timebase::new(1, 1000));
        let r: ScrubResult = ScrubResult {
            target: ts,
            frame: None,
            cancelled: true,
        };
        assert!(r.cancelled);
        assert!(r.frame.is_none());
    }
}
