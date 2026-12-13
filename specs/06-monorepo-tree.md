# Monorepo Tree

Cargo workspace (GUI-free core, headless-usable) + Tauri app + npm workspace for the web component.
UI depends on core; core never depends on UI.

```
FrameForge/
├── .github/workflows/              # CI: build, clippy, fmt, test, smoke test, .deb build
├── .kilo/                          # Kilo config (commands, agents, skills)
├── AGENTS.md                       # Agent instructions for this repo
├── kilo.json                       # Kilo project config
├── Cargo.toml                      # Workspace root manifest
├── Cargo.lock                      # Locked dependencies
├── README.md                       # Deliverable 11
├── LICENSE                         # GPL-3.0-or-later with LGPL exceptions
├── CONTRIBUTING.md                 # Contribution guidelines
├── specs/                          # The 13 specs (this folder)
│   ├── 01-executive-summary.md
│   ├── 02-feasibility-table.md
│   ├── 03-phase0-spike-adr.md
│   ├── 04-architecture-diagrams.md
│   ├── 05-adrs.md
│   ├── 06-monorepo-tree.md
│   ├── 07-public-api.md
│   ├── 08-key-algorithms.md
│   ├── 09-testing-strategy.md
│   ├── 10-roadmap.md
│   ├── 11-readme.md
│   └── 12-risk-register.md
│
├── crates/                         # Cargo workspace members (GUI-free core)
│   ├── core-types/                 # time/rational timebase, errors, EDL types, TimelineItem, Track, Transition
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # Time, Timebase, Timestamp, TimeRange, SourceId, ItemId, CutMode, Segment, Clip, TrackKind, Track, TimelineItem, Transition, ExportMode, Container, ExportSettings, Edl, FrameForgeError, Result, ffmpeg_init
│   ├── media-probe/                # probe + keyframe index
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # probe_stream, keyframe_index, index_file, ProbeResult, StreamInfo, FormatInfo, KeyframeIndex
│   ├── scrub-engine/               # seek-and-decode, latest-wins scrubbing
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # ScrubSession, seek_to, next_frame, prev_frame, DecodedFrame, CancelToken, ScrubResult
│   ├── edit-engine/                # cut/merge planning, compatibility analyzer, EDL validation, ripple edit
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # plan_export, compatibility_analyzer, validate_edl, ripple_edit, insert_item_ripple, remove_item_ripple, trim_item, ExportPlan, PlannedSegment, MergePlan, TrackPlan, CompatibilityReport, SnapMode
│   ├── export-engine/              # stream-copy remux + re-encode pipelines
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # StreamCopyExecutor, ReencodeExecutor, CancelToken, ExportExecutor, disk_space_free, atomic_write, output_format_from_extension
│   ├── mpv-adapter/                # libmpv bindings wrapper
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # MpvPlayer, hwdec, subtitles, tracks, Wayland mode, X11 wid
│   ├── hw-diagnostics/             # VAAPI/NVENC detect + diagnostics report
│   │   ├── Cargo.toml
│   │   └── src/lib.rs              # probe_hw, Diagnostics (decoder, encoder, interop, copy_back, hw_rejected_reason)
│   └── tauri-plugin-player/        # Tauri plugin exposing player to WebView (inner functions, no #[command])
│       ├── (no Cargo.toml here — the app crate manifest is apps/tauri-app/Cargo.toml above)
│       └── src/lib.rs              # PlayerState, TrackInfo, player_load_inner, player_*_inner functions
│
├── apps/
│   └── tauri-app/                  # Tauri 2 desktop application (UI depends on core)
│       ├── Cargo.toml              # Tauri app manifest (depends on crates/*)
│       ├── src-tauri/
│       │   ├── Cargo.toml
│       │   ├── lib.rs              # module exports: state, commands, setup
│       │   ├── main.rs             # Tauri app entry, state management, command registration
│       │   ├── commands/
│       │   │   ├── mod.rs
│       │   │   ├── locale_theme.rs # locale_get/set, theme_get/set
│       │   ├── player.rs       # player_load, player_play_pause, player_seek, player_play_window, player_clear_window, player_set_speed, player_set_volume, player_set_muted, player_step_frame, player_toggle_fullscreen, player_state, player_get_last_error, player_set_hwdec, player_get_hwdec, player_set_vo, player_get_vo, player_get_volume, player_get_speed, player_is_wayland, player_resize_child_window, player_set_child_window_visible, player_set_fullscreen
│       │   │   ├── scrub.rs        # player_scrub_seek, player_scrub_next_frame, player_scrub_prev_frame, scrub_latency
│       │   │   ├── subtitle.rs     # player_get_tracks, player_select_subtitle_track, player_disable_subtitles, player_set_subtitle_visibility, player_set_subtitle_delay, player_load_subtitle, open_subtitle_dialog
│       │   │   └── project.rs      # project_compatibility, project_save, project_load, project_export, project_export_cancel, project_export_progress, project_export_encoder, save_file_dialog, save_project_dialog, load_project_dialog, open_file_dialog, open_video_files_dialog, project_delete_ranges, project_export_delete_ranges, split_video, media_probe_duration
│       │   ├── setup.rs            # Wayland detection, X11 XID extraction, X11 child window creation (XCreateSimpleWindow)
│       │   ├── state.rs            # WindowXidState, WaylandState, LocaleState, ThemeState, ScrubState, LatencySamples, ExportState, TrackInfoResponse, CompatibilityInfo
│       │   ├── mpris.rs            # PLANNED (not implemented in v1): MPRIS D-Bus via zbus — no such file exists yet
│       │   └── capabilities/       # Tauri capabilities (default.json: main window, core:event listen/unlisten only)
│       ├── index.html              # UI: video surface, transport controls, timeline, track panel, export dialog (CSS/JS in src/main.js + src/styles.css under this directory)
│       ├── assets/                 # logo-sm.png etc.
│       ├── dist/                   # Vite build output (frontendDist)
│       └── vite.config.js          # Vite config
│
├── packages/                       # npm workspace (PLANNED — directory is empty in v1; no package exists)
│   └── media-player/               # playback-only web component `<media-player>` (planned — not present in v1)
│       ├── package.json
│       ├── rollup.config.js
│       ├── tsconfig.json
│       ├── src/
│       │   ├── index.ts            # MediaPlayerElement custom element registration
│       │   ├── index.d.ts          # TypeScript declarations
│       │   ├── tiers.ts            # Tier 1-4 implementations (MediaPlayerBase)
│       │   └── capability-detect.ts # detectCapabilities(), getSupportedExtensions()
│       ├── test/
│       └── README.md
│
├── cli/                            # headless tool (depends on crates/*)
│   ├── Cargo.toml
│   └── src/main.rs                 # probe, build-index, diagnose-hw, validate-edl, save-edl, load-edl, disk-space, export
│
├── bench/                          # benchmark harness
│   ├── Cargo.toml
│   └── src/main.rs                 # keyframe binary-search + timestamp benchmarks
│
├── test-media/                     # external/LFS (not committed in repo; corpus/checksums not present)
│
└── packaging/
    ├── debian/                     # (unused placeholder — .deb packaging lives in repo-root debian/)
    ├── appimage/                   # AppImage recipe
    # (no flatpak/ directory in repo; evaluation only in packaging/README.md)
```

Folder conventions:
- `crates/*` = library crates (no GUI, headless-safe).
- `apps/tauri-app` = the Tauri GUI; only place with WebKitGTK/GTK dependence.
- `packages/media-player` = planned npm-published web component (not present in v1).
- `cli/` = headless Rust binary for tests and benchmarks.
- `bench/` = regression-harness benchmarks.
- `packaging/` = dist artifacts.