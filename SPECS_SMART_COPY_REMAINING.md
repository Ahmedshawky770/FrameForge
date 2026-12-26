# Smart Copy Expansion — Remaining Work Plan

## Goal
Extend Smart Copy so that for every input, each cut/join is either provably legal (copy) or only the smallest affected part is re-encoded (never the whole file unless unavoidable), with the UI informed before export starts. "Works on every file" is not the goal; provably legal joins and minimal re-encode are.

## Current Status (completed)
- H.264 join legality no longer requires encoder SPS/PPS reproduction; in-band (avc3) handles differing sets at IDRs.
- Fixed 25% ratio gate removed; smart cut parts are used instead of forcing whole-file re-encode.
- Open-GOP/non-IDR copy parts are converted to re-encode for that part only.
- Telemetry corrected (`sample_entry`, `container_warning`, `dropped_streams`, `bytes_in`, `reencoded_seconds`).
- UI probe plan aligned with engine behavior.
- `copy` mode returns keyframe-snapped cut points on failure.
- Workspace check and export-engine tests pass; no `Command::new` in shipped code.

## Remaining Phases

### Phase 0 — Coverage Measurement (no fix)
Build a corpus table (real files + generated fixtures):
- H.264 progressive/interlaced (PAFF/MBAFF), High/Main/Baseline, 8/10-bit, CABAC/CAVLC, poc_type 0/1/2, scaling matrices, B-frames, open-GOP, non-IDR I-frames.
- HEVC (IDR/CRA/BLA, RASL/RADL), MPEG-2, AV1.
- Multi-clip merges with differing resolution/fps/timebase/pix_fmt/profile/level.
- MPEG-TS (multi-program, discontinuities) and MP4/MKV.

For each `file x container`, record:
- Current engine path (smart copy / partial / full re-encode).
- Exact deciding rule (`file:line`).
- Rank rules by how many corpus files they push to full re-encode.

Deliverable: `docs/smart-copy-coverage-before.md` table.

### Phase 1 — Fixes (failing test first, per item)

1. Output codec vs encoder preference
   - Preference must not disable smart copy for same-codec outputs.
   - Boundary encoder uses the same codec as the source.
   - Different output codec => explicit transcode, reported plainly.

2. Join legality (H.264) — done for SPS/PPS; verify with tests
   - Copied parts keep original SPS/PPS; re-encoded parts carry encoder's own.
   - Every part starts at a real IDR (NAL type 5), preceded by in-band sets.
   - MP4: avc1 when sets identical, avc3 when differing (only if allowed + muxer test passes); otherwise MKV/TS or per-part re-encode.

3. Hardware boundary encoders
   - Allow VAAPI/NVENC only if test proves each IDR carries in-band SPS/PPS and is a closed-GOP IDR.
   - Otherwise use libx264 for boundaries and report it.

4. Open GOP / missing IDR — mostly done
   - Copy only from a real IDR; re-encode only boundary GOP.
   - No-IDR (intra-refresh) streams => mark stretch not copyable; re-encode only that stretch.

5. Multi-clip merges
   - Decide per clip against a chosen target (resolution/fps/pix_fmt/profile/level).
   - Copy matching clips; re-encode only mismatching clips.
   - Provide "choose target" rule (most common clip or user-selected).
   - Expose per-clip plan to UI before export.

6. Interlaced / chroma / bit depth
   - Configure boundary encoder to match source (tff, chroma, bit depth).
   - If no matching encoder, re-encode that part with closest legal setting + quality caveat, or per-part fallback.

7. Codec expansion (ordered, each with tests)
   - (a) HEVC: copy from IDR/CRA (RASL handling)/BLA, hvc1/hev1, VPS/SPS/PPS in-band, boundary encoder x265/hardware HEVC.
   - (b) MPEG-2: only in .ts/.mkv/.mpg; sequence/GOP header handling; boundary re-encode to MPEG-2; never MP4.
   - (c) AV1: sequence header OBU handling; boundary encode with libsvtav1/libaom.
   - A codec without passing tests stays on old fallback and is listed unsupported.

8. `encoder == "copy"` semantics
   - No re-encoding. When cut not keyframe-aligned, return structured result with actual keyframe-snapped cut points and offer "Smart" alternative in UI; never silently re-encode.

9. Decision by cost, not fixed ratio
   - Replace fixed ratio with estimate: copy_time = copied_bytes / measured_disk_throughput; boundary_time = reencoded_seconds / measured_encoder_speed; full_time = duration / encoder_speed.
   - Choose minimum; expose all three estimates and choice to UI before start.
   - Cap per-boundary re-encode at one GOP; report GOP length and when long GOP makes smart cut unattractive.

### Phase 2 — Speed
- Single streaming pass; no repeated demux; no per-packet `to_vec()` outside keyframes.
- Bounded worker queues for audio encode; large IO buffers; sequential read-ahead.
- Progress by source bytes/time in backend.
- Report MB/s and x realtime per fixture; time share per stage.
- Compare against full re-encode and plain sequential-read bound.
- Tests: copied bytes bit-identical to source frames for same PTS; re-encoded seconds never exceed planned boundaries.

### Phase 3 — Tests
For every `corpus file x container x cut position` (GOP start, mid-GOP, near GOP end, near file start/end, many cuts, adjacent cuts), assert:
- Zero libav decode errors (strict).
- Copied ranges hash-identical to source frames for same PTS.
- Re-encoded boundary frames within PSNR/SSIM threshold.
- First packet keyframe/IDR; monotonic DTS; non-zero sample sizes.
- A/V start/end offsets <= 1 audio frame.
- Exact frame count; no frozen/duplicated frames at joins.
- Correct SPS/PPS precede each IDR (source for copied, encoder for re-encoded).
- Fallback engages only for failing part.
- No temp files after success/failure/cancel.
- Play real outputs in mpv, VLC, Chrome, Firefox at every join; mark Safari/hardware decoders unverified when not testable.

Deliverables:
- Coverage table before/after (`corpus x container`: old path, new path, re-encoded seconds, time).
- List of cases still requiring whole-file re-encode with exact reason.

### Phase 4 — Stop
- Show `cargo check --workspace`, `cargo test -p frameforge-export-engine`, tables, unverified items, and empty `Command::new` grep in shipped code.
- Wait for "next".

## Execution Rules
- Evidence first; tests define behavior, not memory notes.
- Failing test first for each fix.
- Targeted edits only; never edit `dist/`.
- No ffmpeg CLI or process spawning in shipped code.
- Do not weaken existing tests.
- No commit/push.
- Large ignored tests use `#[ignore]` with documented command.

## Suggested First Next Session Steps
1. Add corpus measurement harness and generate before-table.
2. Implement HEVC smart copy first (single codec, full test coverage) before MPEG-2/AV1.
3. Add per-part fallback tests and cost-estimate reporting.
4. Run full export-engine suite and update coverage table.
