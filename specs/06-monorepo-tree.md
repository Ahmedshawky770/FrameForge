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
│   └── 13-av-sync.md
│
├── crates/                         # Cargo workspace members (GUI-free core)
│   ├── core-types/                 # time/rational timebase, errors, EDL types, TimelineItem, Track, Transition
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   ├── media-probe/                # probe + keyframe index + A/V offset hint
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   ├── scrub-engine/               # seek-and-decode, latest-wins scrubbing
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   ├── edit-engine/                # cut/merge planning, compatibility analyzer, EDL validation, ripple edit
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   ├── export-engine/              # stream-copy remux + re-encode + smart render + A/V sync export
│   │   ├── Cargo.toml
│   │   ├── src/lib.rs
│   │   ├── src/smart.rs
│   │   ├── src/ui.rs
│   │   └── src/vaapi.rs
│   ├── mpv-adapter/                # libmpv bindings wrapper
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   ├── hw-diagnostics/             # VAAPI/NVENC detect + diagnostics report
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   ├── tauri-plugin-player/        # Tauri plugin inner functions (player_*_inner, PlayerState, extract_thumbnail, play_window_inner)
│   │   ├── Cargo.toml
│   │   └── src/lib.rs
│   └── ad-detector/                # TV ad-break detection ensemble (signals, scoring, fingerprint DB, EDL export, evaluation)
│       ├── Cargo.toml
│       ├── src/lib.rs
│       ├── src/bin/detect_ads.rs
│       ├── src/decision.rs
│       ├── src/edl.rs
│       ├── src/evaluation.rs
│       ├── src/fingerprint/mod.rs
│       ├── src/fingerprint/audio_hash.rs
│       ├── src/fingerprint/db.rs
│       ├── src/fingerprint/video_hash.rs
│       └── src/signals/{mod,aspect,audio,black,cc,logo,scene,video_multi}.rs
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
│       │   │   ├── ad_detect.rs    # detect_ads, fingerprint_*, ad_detect_export/evaluate/load_truth
│       │   │   ├── audio_sync.rs   # audio_sync_get/set, player_set_audio_delay, media_detect_av_offset
│       │   │   ├── cli_args.rs     # cli_take_pending
│       │   │   ├── locale_theme.rs # locale_get/set, theme_get/set
│       │   │   ├── player.rs       # player_load, play_pause, seek, set_speed/volume/muted, etc.
│       │   │   ├── project.rs      # project_compatibility/save/load/export/cancel/progress/encoder/delete_ranges/split_video/media_probe_duration
│       │   │   ├── scrub.rs        # player_scrub_seek/next_frame/prev_frame, scrub_latency
│       │   │   └── subtitle.rs     # player_get_tracks, select_subtitle_track, load_subtitle, etc.
│       │   ├── setup.rs            # Wayland detection, X11 XID extraction, X11 child window creation (XCreateSimpleWindow)
│       │   ├── state.rs            # WindowXidState, WaylandState, LocaleState, ThemeState, ScrubState, LatencySamples, ExportState, TrackInfoResponse, CompatibilityInfo
│       │   ├── capabilities/       # Tauri capabilities (default.json: main window, core:event listen/unlisten only)
│       │   └── icons/              # app icons (png, icns, ico, android mipmap, ios)
│       ├── index.html              # UI: video surface, transport controls, timeline, tracks panel, export/sync tabs, ads page
│       ├── src/
│       │   ├── main.js             # UI logic: playback, scrubbing, EDL, export, A/V sync, ad detection UI
│       │   ├── lib/
│       │   │   ├── i18n.js         # en/ar string table + translate()
│       │   │   ├── edl.js          # EDL import DTO builders (toImportClips, buildEdl)
│       │   │   ├── time.js         # time parsing/formatting (parseTimeInput, parseTimeToSeconds, parseSeconds, formatTime, formatDuration, convertDigits)
│       │   │   ├── time.test.js
│       │   │   ├── edl.test.js
│       │   │   └── i18n.test.js
│       │   └── styles.css          # UI styles (RTL-aware, dark/light theme)
│       ├── package.json
│       ├── package-lock.json
│       ├── vite.config.js
│       ├── eslint.config.js
│       ├── public/
│       │   └── fonts/              # NotoSansArabic (Regular, Bold, woff2 + ttf)
│       ├── tauri.conf.json
│       └── dist/                   # Vite build output (frontendDist)
│
├── packages/                       # npm workspace (PLANNED — directory is empty in v1; no package exists)
│   └── media-player/               # playback-only web component `<media-player>` (planned — not present in v1)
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
├── scripts/
│   └── gen_large_fixtures.sh       # generates large synthetic test fixtures
│
├── packaging/
│   ├── README.md                   # Packaging notes (.deb, AppImage, Flatpak, releases)
│   ├── debian/                     # .deb packaging (control, changelog, rules, frameforge.desktop) at repo root
│   ├── appimage/
│   │   ├── build-appimage.sh       # AppImage build script (fixpoint library bundling, host GL/display exclusions)
│   │   ├── AppRun                  # AppImage entrypoint (LD_LIBRARY_PATH, missing-lib check)
│   │   └── icons/                  # (AppImage icons referenced by build script)
│   ├── flatpak/
│   │   ├── org.frameforge.FrameForge.yaml   # Flatpak manifest (pinned sources, manual CI build)
│   │   ├── org.frameforge.FrameForge.metainfo.xml
│   │   └── FLATPAK.md              # Flatpak status (manifest complete, full build via manual CI)
│   └── release-signing-pubkey.asc  # release GPG public key (Ed25519, sign-only)
│
├── deny.toml                       # cargo deny policy
├── rust-toolchain.toml             # pinned Rust toolchain
└── .gitignore
```

Folder conventions:
- `crates/*` = library crates (no GUI, headless-safe).
- `apps/tauri-app` = the Tauri GUI; only place with WebKitGTK/GTK dependence.
- `packages/media-player` = planned npm-published web component (not present in v1).
- `cli/` = headless Rust binary for tests and benchmarks.
- `bench/` = regression-harness benchmarks.
- `packaging/` = dist artifacts.
