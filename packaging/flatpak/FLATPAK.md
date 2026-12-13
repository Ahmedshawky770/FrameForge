# Flatpak status: evaluation (does not build yet)

`org.frameforge.FrameForge.yaml` is a starting-point manifest, **not** a
working build. It exists so the remaining work is tracked in-tree instead
of rediscovered each release cycle.

## Blockers

1. **WebKitGTK 4.1 unavailable in runtimes.** FrameForge uses Tauri 2 with
   WebKitGTK 4.1 (GTK3). `org.gnome.Platform` ships `webkitgtk-6.0` (GTK4)
   only. Building WebKitGTK 4.1 from source as a Flatpak module is
   possible but takes hours of build time and very large memory — it
   needs a dedicated CI job (or a prebuilt baseapp) before this is viable.
2. **libmpv module missing.** The manifest needs a pinned
   `mpv` module (version + sha256) built against the runtime's FFmpeg
   (`org.freedesktop.Platform.ffmpeg-full` extension is declared).
3. **Source pinning.** The `dir` source must become a git source at the
   release tag before any published build.

## Recommendation

Keep the **AppImage as the primary portable channel** (it already bundles
libmpv/FFmpeg and is produced by the tag-driven release workflow). Revisit
Flatpak only when a WebKitGTK 4.1 baseapp/module becomes practical; at that
point, delete this note, pin the sources, and add a Flatpak build job to
`.github/workflows/release.yml`.
