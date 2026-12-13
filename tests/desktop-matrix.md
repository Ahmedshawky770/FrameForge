# Desktop Environment Matrix Testing

This document defines the test matrix for FrameForge across desktop environments,
display servers, and GPU vendors. Tests are run on available hardware; untested
combinations are marked as "Experimental".

## Test Matrix

| # | Session | Display | GPU Vendor | GPU Driver | HW Decode | HW Encode | Video Presents | Input/Overlay | Status |
|---|---------|---------|------------|------------|-----------|-----------|----------------|---------------|--------|
| 1 | GNOME | X11 | Intel | i965/VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 2 | GNOME | Wayland | Intel | i965/VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 3 | GNOME | X11 | AMD | Radeon/VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 4 | GNOME | Wayland | AMD | Radeon/VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 5 | GNOME | X11 | NVIDIA | NVDEC | NVDEC | NVENC | ? | ? | Experimental |
| 6 | GNOME | Wayland | NVIDIA | NVDEC | NVDEC | NVENC | ? | ? | Experimental |
| 7 | COSMIC | X11 | Intel | VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 8 | COSMIC | Wayland | Intel | VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 9 | COSMIC | X11 | AMD | VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 10 | COSMIC | Wayland | AMD | VAAPI | VAAPI | VAAPI | ? | ? | Experimental |
| 11 | COSMIC | X11 | NVIDIA | NVDEC | NVDEC | NVENC | ? | ? | Experimental |
| 12 | COSMIC | Wayland | NVIDIA | NVDEC | NVDEC | NVENC | ? | ? | Experimental |
| 13 | Pop!_OS 22.04 (GNOME 42) | X11 | AMD Radeon R5 340 / HD 8670 (Oland/SI, radeonsi, Mesa 25.1.5) | VAAPI 1.14: H.264 VLD only (no EncodeSlice) | **VAAPI ✓** (vainfo VLD profiles; `diagnose-hw` decoder=`vaapi:h264,h264,h264`; ffmpeg `-hwaccel vaapi` decodes to wrapped_avframe/nv12) | N/A on this GPU (no encode profile) → SW fallback verified with explicit reason (`hardware_encoders` test passes via libx264) | ✓ Launches, X11 child window embeds (repeated incl. `--open-file`/positional launches) | ✓ Real display session interaction | **Verified (this entry only)** |

## Test Procedure

For each matrix entry:

### Prerequisites
1. Install the target desktop session (GNOME or COSMIC)
2. Configure the display server (X11 or Wayland)
3. Install the appropriate GPU driver
4. Verify hardware acceleration:
   ```bash
   vainfo                          # VAAPI decode/encode
   nvidia-smi                      # NVIDIA GPU status
   intel_gpu_top                   # Intel GPU usage
   radeontop                       # AMD GPU usage
   ```

### Video Playback Test
1. Launch FrameForge: `frameforge`
2. Load a test file: `test-media/test-video.mp4 (external)` (1080p H.264)
3. Verify:
   - Video displays without black frames
   - Audio plays with correct A/V sync
   - Hardware decode is active (check via `intel_gpu_top` / `radeontop` / `nvidia-smi`)

### Precision Scrubbing Test
1. Drag the timeline scrubber
2. Verify frame-accurate preview while dragging
3. Verify exact full-res frame on release
4. Measure input-to-frame latency (target: p95 < 100 ms)

### Cut/Merge Test
1. Select segments using the timeline
2. Export using stream-copy (keyframe-aligned)
3. Export using re-encode (non-keyframe cuts)
4. Verify output plays correctly with A/V sync

### Web Component Test (NOT IMPLEMENTED in v1 — no `<media-player>` package exists; skip until the component ships)
1. Open `<media-player>` in a browser
2. Verify native `<video>` playback for MP4
3. Verify tier fallback for unsupported formats

## Known Issues

| # | Issue | Affected Matrix Entries | Workaround |
|---|-------|------------------------|------------|
| 1 | WebKitGTK transparency on Wayland | 2, 4, 6, 8, 10, 12 | Use X11 or Strategy B (separate window) |
| 2 | NVIDIA + Wayland + GBM/EGL | 6, 12 | Use X11 for NVIDIA in v1 |
| 3 | VAAPI not installed by default | 1-4, 7-10 | Install `libva-drm2` / `mesa-va-drivers` |
| 4 | NVENC not available on consumer NVIDIA | 5, 6, 11, 12 | Use software x264 fallback |
| 5 | X11 child window resize race | All X11 entries | Frontend calls `player_resize_child_window` on resize |

## Test Files (external/LFS; not committed in this repo)

| File | Codec | Resolution | Frame Rate | Purpose |
|------|-------|------------|------------|---------|
| test-media/test-video.mp4 (external) | H.264 | 1920x1080 | 60 fps | General playback |
| test-media/all-intra.mp4 | H.264 (all-intra) | 1920x1080 | 30 fps | Keyframe snapping |
| test-media/long-gop.ts | MPEG-2 | 1920x1080 | 25 fps | Partial-index fallback |
| test-media/4k-hevc.mkv | HEVC | 3840x2160 | 30 fps | 4K HW decode |
| test-media/vfr.mkv | H.264 (VFR) | 1280x720 | VFR | PTS-based seeking |

## Success Criteria

- Video displays on all tested combinations
- Playback maintains ≥95% frames at 1080p30
- Scrub p95 latency < 100 ms on 1080p
- Stream-copy export produces bit-identical segments
- Re-encode export maintains A/V sync within 1 frame
- MPRIS controls work from system media indicator (NOT IMPLEMENTED in v1 — no MPRIS interface exists yet)
- Arabic RTL renders correctly on all tested DEs

## Automated evidence (2026-12-13)

- **CI run 49062367572** (`github.com/Ahmedshawky770/FrameForge`, all green):
  unit+integration tests, clippy/fmt, cargo deny/audit, frontend lint+tests,
  Tauri/mpv/plugin tests, headless-Xvfb smoke incl. a 25 s real app launch,
  coverage gate (73.11% measured locally, `--fail-under 65`), .deb builds on
  Ubuntu 22.04 **and** 24.04, AppImage build. This covers headless/Xvfb
  behaviour, not physical Wayland/GPU sessions.
- **Local hardware run** (row 13 machine): `hardware_encoders` integration
  test passes — VAAPI/NVENC preferences with no usable device degrade to
  software (libx264) with an explicit reported reason and a playable file.
  VAAPI encode itself remains unverified on capable hardware (Intel/AMD
  modern iGPU/dGPU); rows 1–12 stay Experimental until run on such machines.
  To verify a row, run: `cargo test -p frameforge-export-engine --test
  hardware_encoders -- --nocapture` and record the `EncoderReport` outcome
  (hardware encoder name vs software fallback) in the row.