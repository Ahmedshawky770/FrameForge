# FrameForge

Linux-first video player/editing core and desktop app. Built in Rust (Tauri 2 + libmpv + FFmpeg libav* bindings) for Pop!_OS/Ubuntu.

## For whom
- You want a video cutter/merger on Linux (Pop!_OS primary) and couldn't find one you like.
- You want a reusable Rust core (headless-usable crates) to embed in your own desktop app.
- You want the same core usable headlessly from your own app or scripts.

## Scope (v1)
**In:** playback, precision scrubbing, multi-segment cut (keep/remove), split at playhead, delete-ranges, ordered merge, preview edited/original + around-cut, undo/redo, lossless stream-copy or re-encode export, encoder selection (Copy/x264/x265/SVT-AV1/VAAPI/NVENC) + quality presets, EDL JSON projects, keyboard shortcuts, theme toggle, diagnostics, Arabic/RTL UI, hardware decode/encode (VAAPI/NVDEC/NVENC), subtitle support via libass, A/V sync (audio-lead correction: global + per-range offsets, playback and export), TV ad-break detection (multi-signal ensemble with fingerprint DB and EDL/ranges.json export).
**Out:** effects/transitions/color grading, DRM, streaming service, library management, Windows/macOS in v1, zero-copy across WebView boundary. **Planned, not implemented:** `<media-player>` web component (playback-only, for websites) and MPRIS D-Bus integration — neither exists in v1; do not depend on them.

## Honest limitations
- Lossless cuts are keyframe-only; frame-accurate cuts require re-encode. Actual cut points are shown to the user.
- The `<media-player>` web component and MPRIS integration are planned, not implemented in v1 (a normal web page cannot call native Rust/libmpv regardless).
- Lossless merge requires all inputs to share codec/profile/res/fps/timebase/pixfmt/audio.
- Behavior is not guaranteed identical across desktop environments; see platform matrix.
- VAAPI/NVENC availability depends on host drivers; software fallback provided.
- A/V sync correction is non-destructive: playback never modifies the source; "Export with sync" writes a corrected copy via the smart-render path (video stream-copied/remuxed, audio transcoded with the offsets applied) — it does not force a full re-encode. Auto-detection is a hint only and is never applied silently. Playback range switching is driven by mpv property events (~10/s) with a ~500 ms safety-poll fallback, so boundary switching is normally near the event rate but can lag up to ~0.5 s if a property event is missed. See `specs/13-av-sync.md`.
- TV ad detection is heuristic (black frames, scene change, audio silence/loudness, logo, aspect ratio, CC absence); confidence thresholds apply and results should be reviewed before deleting ranges. Fingerprint matching is opt-in and disabled by default.

## Platform matrix (v1)
| Session | Display | GPU | Decode | Encode | Status |
|---------|---------|-----|--------|--------|--------|
| GNOME | X11 | Intel/AMD | VAAPI | VAAPI | Experimental |
| GNOME | Wayland | Intel/AMD | VAAPI | VAAPI | Experimental |
| GNOME | X11 | NVIDIA | NVDEC | NVENC | Experimental |
| GNOME | Wayland | NVIDIA | NVDEC | NVENC | Experimental |
| COSMIC | X11/Wayland | any | VAAPI/NVDEC | VAAPI/NVENC | Experimental |

Status key: Tested = verified on CI; Experimental = not yet validated; Not Supported = out of scope.

## Architecture
```
[ Rust core crates ] (headless, GUI-free)
  core-types | media-probe | scrub-engine | edit-engine | export-engine |
  mpv-adapter | hw-diagnostics | tauri-plugin-player | ad-detector | cli
        |
[ Tauri 2 app ] WebKitGTK UI (vanilla JS + Vite), en + ar RTL
```

Memory-copy rule: every copy crossing the WebView process boundary is labeled "low-copy"; zero-copy is not claimed there.

## Quick start

### Prerequisites (Pop!_OS / Ubuntu 22.04+)
```bash
sudo apt update
sudo apt install -y libmpv-dev libavcodec-dev libavformat-dev libswscale-dev \
  libswresample-dev libavfilter-dev libavutil-dev libwebkit2gtk-4.1-dev \
  libgtk-3-dev libssl-dev pkg-config build-essential
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo install cargo-tauri
```

### Build & run the desktop app
```bash
git clone <repo> FrameForge && cd FrameForge/apps/tauri-app
cargo tauri build   # or cargo tauri dev for dev mode (tauri.conf.json lives here)
# Equivalent release build: cargo build --release --bin frameforge-tauri-app
```

### Headless CLI
```bash
cargo run --bin frameforge-cli probe input.mp4
cargo run --bin frameforge-cli export --input input.mp4 --output out.mp4 --segments "0,5 10,15"
cargo run --bin frameforge-cli diagnose-hw
cargo run --bin detect-ads input.mp4 --output ranges.json
```

### Website — `<media-player>`
Not implemented. There is no `@frameforge/media-player` package and no web component in v1; the desktop app and the Rust crates/CLI above are the supported surfaces. A playback-only web component is planned for a later release.

### Third-party desktop app (Rust)
```rust
use frameforge_core_types::{Edl, ExportSettings, ExportMode};
use frameforge_edit_engine::{plan_export, analyze_compatibility};
use frameforge_export_engine::{StreamCopyExecutor, ExportExecutor};
use frameforge_mpv_adapter::MpvPlayer;

let mut mpv = MpvPlayer::new()?;
mpv.load(std::path::Path::new("video.mp4"))?;
// Playback control is via mpv-adapter methods such as play_pause() (toggle),
// seek(), set_volume(), etc. — there is no separate play() call.

// plan an export
let edl: Edl = serde_json::from_str(&project_json)?;
let plan = plan_export(&edl)?;
if !plan.merge_plan.lossless {
    println!("re-encode needed: {:?}", plan.merge_plan.reasons);
}

let dest = std::path::PathBuf::from("out.mp4");
let mut exec: Box<dyn ExportExecutor> = if plan.merge_plan.lossless {
    Box::new(StreamCopyExecutor::new(edl.clips.clone(), dest.clone()))
} else {
    Box::new(ReencodeExecutor::new(
        edl.clips.clone(),
        dest.clone(),
        "x264".to_string(),
        "fast".to_string(),
    ))
};
exec.run(&plan, |p| println!("{:.1}%", p), cancel_token)?;
```

## Keyboard shortcuts (desktop app)
| Key | Action |
|-----|--------|
| Space | Play/Pause |
| ← / → | Step 1s (RTL-aware) |
| ↑ / ↓ | Volume ±5% |
| J / K / L | Seek -10s / Play-Pause / Seek +10s |
| P | Toggle edited/original preview |
| O | Open file |
| F | Fullscreen toggle |
| Esc | Exit fullscreen |
| Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) | Undo / Redo |
| Home / End | Seek to start / end |
| Double-click time display | Edit time |

Transport shortcuts are inactive while focus is in a button, input, select, or slider (so Space/Enter/buttons keep native behavior); click the video surface or timeline first.

## Supported formats (container/codec, via libav)
MKV, MP4, MPEG-TS, WebM, MOV, AVI. Codecs: H.264, H.265/HEVC, VP8, VP9, AV1, MPEG-2, MPEG-4 Part 2; audio AAC, MP3, Opus, Vorbis, FLAC, PCM. Subtitles via libass. Actual support depends on FFmpeg build (system FFmpeg 4.4.2 on Ubuntu 22.04).

## License
Dual considerations: libmpv (LGPL), FFmpeg libav* (LGPL/GPL depending on config), x264/x265 (GPL). Dynamic linking preferred. Codec patents (H.264/H.265) are your responsibility in your jurisdiction. See `LICENSE` and ADR-1/ADR-4/ADR-5.

## Roadmap
P0 spike → P1 core → P2 app shell → P3 scrubbing → P4 cut/EDL/export (copy) → P5 merge/re-encode → P6 polish/web component/packaging.

## Benchmarks
Placeholder — no numbers invented. Benchmark harness in `bench/` measures cold start, idle RAM, playback RAM, scrub p50/p95, CPU with/without hwdec, export throughput. Results to be published after Phase 0 measurement. See `specs/09-testing-strategy.md`.

## Contributing
See `CONTRIBUTING.md`. File issues for bugs; check the risk register (`specs/12-risk-register.md`) before proposing major changes.

**العربية:** واجهة المستخدم تدعم العربية والإنجليزية مع التبديل في وقت التشغيل وتخطيط RTL. راجع قسم i18n في المواصفات (`specs/07-public-api.md`, `specs/08-key-algorithms.md`).
