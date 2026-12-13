# Flatpak status: manifest complete, sources pinned — full build via manual CI

`org.frameforge.FrameForge.yaml` is a complete manifest:

- **webkitgtk 2.46.5** (GTK3 / 4.1 API) built from source — no Flatpak
  runtime ships WebKitGTK 4.1 (GNOME 47 ships only webkitgtk-6.0/GTK4).
  Pinned tarball + SHA-256 verified by download
  (`bad4020b…7805`, https://webkitgtk.org/releases/webkitgtk-2.46.5.tar.xz).
- **mpv 0.41.0** built from source against the SDK's libraries
  (`libmpv=true`). Pinned + verified
  (`ee21092a…6209`, GitHub archive of tag v0.41.0).
- **frameforge** app module builds offline from vendored crates
  (`cargo vendor packaging/flatpak/vendor`, generated before building;
  the directory is git-ignored and never committed).
- Desktop file, AppStream metainfo, and hicolor icons installed with the
  `org.frameforge.FrameForge` app-id.

## Building

```bash
cargo vendor packaging/flatpak/vendor
flatpak-builder --force-clean --disable-rofiles build-dir \
  packaging/flatpak/org.frameforge.FrameForge.yaml
```

Or dispatch **Actions → Flatpak (manual)** (`workflow_dispatch`, 360 min
timeout). The AppImage remains the primary portable channel; this Flatpak
job is deliberately manual because the WebKitGTK compile dominates the
build (hours, large memory) and is not run per-push or per-tag.

## What is proven vs not

- Proven: manifest loads in flatpak-builder; both pinned tarballs were
  downloaded and their SHA-256 match the manifest; Rust dependencies
  vendor cleanly (`cargo vendor` exit 0).
- Not yet executed: a full end-to-end Flatpak build. Expected friction
  points, in order: (1) WebKitGTK cmake option drift across SDK versions,
  (2) mpv meson options against GNOME 47 SDK libraries, (3) sandbox
  display/GPU behaviour of the embedded mpv child window (Wayland/X11
  under Flatpak needs device/socket tuning beyond the current
  finish-args). Fix in the manual job's build log, then promote: add the
  built `.flatpak` to the tag release workflow.
