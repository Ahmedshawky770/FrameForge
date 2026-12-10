# A/V Sync (Audio-Lead Correction)

Status: Implemented (playback + export). Scope: desktop app, EDL export, Rust core.
Feature area: `mpv-adapter`, `media-probe`, `tauri-plugin-player`, `export-engine`, `commands/audio_sync.rs`, `commands/project.rs`, `index.html` (Sync tab).

> العربية: ميزة «مزامنة الصوت» تُصلح الصوت الذي يسبق الصورة، أثناء التشغيل فقط (لا تُعدّل الملف)، مع إمكانية تصدير نسخة مُصحّحة. التحكم اليدوي هو الأساس، والكشف التلقائي اقتراحي فقط.

## 13.1 Problem

Some files have audio that leads the picture (audio is heard earlier than the
matching video frame). The defect is file-specific and often affects only part of
the timeline (e.g., one minute of an otherwise in-sync movie). The player must let
the user correct the offset without touching the source file, and optionally bake
the correction into an exported copy.

## 13.2 Design principles

1. **Non-destructive.** Playback correction never modifies the source file. The
   export path produces a new file; the input is untouched.
2. **Manual control is primary.** The user adjusts the offset by ear/eye. This is
   the reliable mechanism.
3. **Auto-detection only suggests.** `media_detect_av_offset` returns a *hint*
   derived from container per-stream `start_time`. It is never applied silently
   (mpv already applies container start offsets, so auto-applying would
   double-correct an in-sync file).
4. **Global + per-range additional offsets.** A file has one global offset plus a
   list of non-overlapping range offsets. The effective delay at time `t` is
   `global + active_range.offset` (0 when no range is active). Ranges add on top
   of the global value; they never replace it.
5. **Effect-labelled UI.** Controls are labelled by what the user hears
   ("audio earlier" / "audio later"), not by the sign of the underlying value.

## 13.3 Sign convention (verified)

The underlying lever is mpv's `audio-delay` property (seconds). Per the mpv
manual:

> Positive values delay the audio, and negative values delay the video.

Therefore, to fix **audio that leads the picture**, use a **positive**
`audio-delay` (the audio is pushed later to match the video).

Empirical verification (real file, 440 Hz beep at t=2.0 s, captured via
`ao=pcm`):

| `audio-delay` | beep onset |
|---------------|------------|
| `0`           | 2.00 s     |
| `+0.5`        | 2.00 s (scheduling-only shift; content unchanged in null/audio-master capture) |
| `-0.5`        | 1.50 s (audio advanced) |

The negative case confirms the axis (negative = audio earlier / video delayed);
the positive case is the documented complement (audio later). The UI never exposes
the sign; it exposes "earlier"/"later".

## 13.4 Data model

Per-file sync state (persisted) and the export plan share the same shape:

```rust
// commands/audio_sync.rs (persisted per file)
pub struct FileSync { pub global: f64, pub ranges: Vec<SyncRegion> }
pub struct SyncRegion { pub start: f64, pub end: f64, pub offset: f64 } // seconds

// export-engine (baked into an export)
pub struct SyncPlan { pub global: f64, pub ranges: Vec<SyncRange> }
pub struct SyncRange { pub start: f64, pub end: f64, pub offset: f64 }
```

- `start`/`end` are seconds, half-open `[start, end)`.
- `offset` is an **additional** audio-delay in seconds (positive = audio later).
- Ranges must not overlap; the UI validates on input and rejects overlaps.

## 13.5 Playback mechanism

- The live player applies `player_set_audio_delay(seconds)` → mpv `audio-delay`.
- The effective value is computed in the frontend:

  ```
  effective(t) = clamp(global + active_range.offset, ±5 s)
  ```

- It is evaluated:
  - on the raw `mpvTime` polling loop (~500 ms), and
  - on seek (at the seek destination), and
  - immediately after add/remove/load/global-change.
- A `lastAppliedDelay` guard avoids redundant `player_set_audio_delay` calls.
- **Boundary latency:** because switching is evaluated on the poll and on seek, a
  range boundary can take up to ~0.5 s to apply. This is stated in the UI.
- Playback is unaffected by the export path; the two are independent.

## 13.6 Export mechanism (baking the correction)

Export with sync forces a full re-encode (audio must be re-encoded to apply a
delay) through `SmartRenderExecutor` with `force_reencode(true)` and
`with_audio_sync(Some(plan))`.

Sync ranges are authored on the **source** timeline (the playhead seconds
shown while watching the file), but the export timeline is the planned
segments concatenated and rebased to zero. The engine therefore maps each
range through the segments before building events
(`map_sync_ranges_to_output`): a range applies only where it intersects an
exported segment, at that intersection's output position. Example: range
`[60, 90]` with a trimmed export of segment `[60, 90]` maps to output
`[0, 30]`; with segments `[0, 60], [60, 90]` it maps to `[60, 90]`.
Intersections that are output-adjacent *and* source-contiguous merge into
one interval (the offset is not restored/re-applied at the join); a range
intersecting no exported segment applies nowhere. There is deliberately
no validation of range times against the output duration.

The audio transcoder converts the (mapped) plan into **events** keyed on
the output sample position:

```
event = (at_output_sample, delta_samples)
global : (0,               global * rate)
range  : (start * rate,   +offset * rate)
         (end   * rate,   -offset * rate)
```

Events are sorted by position. In `enqueue_audio_frame`, before writing each
decoded frame, all events with `at_output_sample <= next_pts` are applied
exactly once:

- `delta > 0` → insert that many **silence** samples (audio later),
- `delta < 0` → register that many samples as a pending **drop** (audio earlier);
  pending samples are removed from the FIFO as audio arrives.

Key invariants that make this segment-safe:

1. **Monotonic event cursor.** Sync events live on the `AudioTranscoder`, which
   outlives individual export segments. The cursor advances only forward, so an
   event is never re-applied at a new segment — a negative offset cannot be
   re-accumulated at segment boundaries (previously this produced the
   "audio from minute 50 playing at minute 20" corruption).
2. **Drops expire at their range end.** A negative range offset carries its
   range end as the drop deadline. At the start of every segment, drops whose
   range already ended are expired (`remaining = 0`), so a stale drop can never
   remove audio from a later segment. If a range spans a segment boundary, the
   pending drop legitimately continues into the next segment.
3. **Exact restoration.** When a range ends, the silence inserted equals the
   samples *actually* dropped inside the range (not the nominal offset), so the
   timeline returns to its nominal delay precisely even if the drop could not
   be fully satisfied inside the range.

4. **No silent bypass.** MP2 audio is normally stream-copied into `.ts`
   outputs, but a packet copy cannot carry a sample shift. When a sync plan
   is active, MP2 goes through the transcoder like every other codec
   (`mp2_stream_copied`); without a plan the copy fast path is preserved.
5. **Common clock origin.** Audio and video timestamps share one container
   clock, so audio is measured from the *video* stream's start time — the
   origin segment times use — never from the audio stream's own start
   time. Subtracting the audio stream's own start would force its first
   packet to t=0 and erase the genuine inter-stream start offset. For a
   segment starting at the source head, the first kept audio frame's
   presentation gap is inserted as silence so a late audio start stays
   late; packet timestamps (transcoder path) and frame timestamps (copy
   path) both use this origin. Decoded frame timestamps are in stream
   timebase units (verified against MPEG-TS: MP2 frames step by 2160
   ticks at 1/90000, not by 1152 at the decoder's 1/48000 context tb).

This yields a piecewise-constant delay that is exact to within one audio frame
(~1024 samples). Only the SmartRender path (MP4/MOV/MKV/TS) is used for sync
export; the stream-copy path is not used because it cannot re-encode audio.

Verified with a click at t=2.0 s (export, then measure onset):

| Range (offset +1 s) | Click onset | Correct |
|---------------------|-------------|---------|
| `[0, 10]` (covers)  | 3.02 s      | yes |
| `[5, 6]` (outside)  | 2.02 s      | yes (unchanged) |
| `[1, 3]` (covers, non-zero start) | 3.02 s | yes |
| `[2.5, 4]` (outside) | 2.02 s     | yes (unchanged) |

## 13.7 Persistence

- Stored in `audio_sync.json` under the app data directory.
- Key: `path | size | mtime_nanos`. A changed file (new size or mtime) gets a
  fresh key, so a stale offset is never applied to a different file that shares
  the same path.
- The frontend loads the state on file open (`audio_sync_get`) and saves on every
  change (`audio_sync_set`).

## 13.8 UI (Sync tab)

A dedicated **Sync** tab (alongside Clips / Ranges / Export / Split) contains:

- **Global offset** — a stepper: `[◀ earlier] [ numeric ms ] [▶ later] [↺ reset]`.
- **Ranges** — a `From | To | Offset(ms)` grid with an **Add Range** button, the
  list of ranges (each with a remove button), and the boundary-latency note.
- **Export with sync sound and video** — chooses a destination and exports a
  corrected copy (progress + cancel).
- A "playback only — does not affect exports" note under the global control.

Controls live outside the video rectangle, are EN/AR, and RTL-aware.

## 13.9 API reference

### mpv-adapter
```rust
impl MpvPlayer {
    pub fn set_audio_delay(&mut self, seconds: f64) -> Result<()>;
    pub fn get_audio_delay(&self) -> Option<f64>;
}
```

### media-probe
```rust
pub struct StreamInfo { /* ... */ pub start_time: Option<f64> /* seconds, None if AV_NOPTS_VALUE */ }

/// Hint only. Returns audio_start - video_start (seconds), or None.
pub fn detect_av_offset(path: &Path) -> Option<f64>;
```

### tauri-plugin-player (inner functions)
```rust
pub fn player_set_audio_delay_inner(p: &mut MpvPlayer, seconds: f64);
pub fn player_get_audio_delay_inner(p: &MpvPlayer) -> Option<f64>;
```

### export-engine
```rust
pub struct SyncRange { pub start: f64, pub end: f64, pub offset: f64 }
pub struct SyncPlan { pub global: f64, pub ranges: Vec<SyncRange> }
impl SyncPlan { pub fn is_active(&self) -> bool; }

impl SmartRenderExecutor {
    pub fn with_audio_sync(self, sync: Option<SyncPlan>) -> Self;
}
```

### Tauri commands (`commands/audio_sync.rs`, `commands/project.rs`)
```rust
media_file_signature(path: String) -> Option<FileSignature>          // { size, mtime_nanos }
audio_sync_get(path: String) -> FileSync                             // { global, ranges[] }
audio_sync_set(path: String, global: f64, ranges: Vec<SyncRegion>) -> Result<(), String>
player_set_audio_delay(seconds: f64) -> Result<(), String>
player_get_audio_delay() -> Option<f64>
media_detect_av_offset(path: String) -> Option<f64>                  // suggestion only
project_export_with_sync(edl_json, output_path, encoder_pref, quality_preset,
                         sync_global: f64, sync_ranges: Vec<SyncRangeDto>) -> Result<(), String>
```

## 13.10 Verification performed

- **Sign**: mpv manual + real-file capture (Section 13.3).
- **Mid-playback change glitch**: captured real output via a PulseAudio null
  sink while changing `audio-delay` at t=5 s (confirmed the script fired). Max
  sample-to-sample delta in the change window = `0.0256`, identical to a control
  window and to baseline — no click or discontinuity.
- **Export range application**: click-onset measurements (Section 13.6).
- Builds: `cargo build --workspace` and `npm run build` succeed.

## 13.11 Limitations & edge cases

- Playback switching is bounded by the ~500 ms poll (boundary latency).
- Export sync is supported on the SmartRender path (MP4/MOV/MKV/TS) with a forced
  re-encode; the lossless stream-copy path is not used for sync export.
- If a range's `end` exceeds the media duration, the `+offset` remains in effect
  to the end of the file (the `-offset` event is never reached).
- Sync ranges belong to one source file. The Tauri sync-export command
  rejects an EDL whose clips come from several different files when ranges
  are present (a global-only plan is fine); the engine maps ranges through
  segments regardless of source, so engine callers must honour the same
  single-source contract.
- Mid-source segment joins keep the pre-existing sub-frame packetization
  approximation (first frame placed at the segment start); only
  source-head segments get the presentation-gap silence.
- The `ReencodeExecutor` path (`lib.rs`, non-smart re-encode) shares the
  `AudioFifo`/resampler plumbing with the smart path, so MP2 sources
  (1152-sample frames into 1024-sample AAC) re-encode correctly there
  (`reencode_executor_handles_mp2_ts_source`). It does not apply sync
  plans, however: sync events live only on the smart path's transcoder.
- A non-zero **global** value applies to the whole file by design; ranges are
  additional on top of it. Set the global to 0 to apply only a range.
- Auto-detection is a hint and may be wrong (edit lists / encoder priming); it is
  never applied automatically.

## 13.12 i18n keys

`label.avsync`, `label.ranges`, `label.avsyncMs`, `label.ms`, `label.from`,
`label.to`, `label.rangeOffset`, `btn.audioEarlier`, `btn.audioLater`,
`btn.avsyncReset`, `btn.addRange`, `btn.removeRange`, `btn.exportWithSync`,
`title.avsync`, `note.avsyncPlaybackOnly`, `note.boundaryLatency`,
`msg.avsyncSuggestion`, `msg.rangeInvalid`, `msg.rangeOverlap`.