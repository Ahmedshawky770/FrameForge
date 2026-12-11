# FrameForge Packaging Notes

## .deb Package

The Debian source layout lives at the repository root in `debian/`
(`control`, `changelog`, `rules`, `frameforge.desktop`). There is no
separate `packaging/debian/` tree and no `compat` file — `control` uses
`debhelper-compat (= 13)`.

### Building the .deb
```bash
dpkg-buildpackage -b -us -uc   # from the repository root
```

`debian/rules` builds the frontend (`npm ci` + `npm run build` in
`apps/tauri-app`), then `cargo build --release --locked --bin frameforge-tauri-app`,
and installs:

```
/usr/bin/frameforge-tauri-app
/usr/share/applications/frameforge.desktop
/usr/share/pixmaps/frameforge.png        # apps/tauri-app/src-tauri/icons/128x128.png
```

Runtime dependencies (see `debian/control`): libmpv, FFmpeg libav*,
`libwebkit2gtk-4.1-0`, GTK3, libssl3, libgl1, libglib2.0-0. The versioned
libav* sonames in `Depends` still reflect the Ubuntu 22.04-era libraries;
refresh them for the target release before publishing.

### License considerations
- libmpv: LGPL; FFmpeg libav*: LGPL (depending on build configuration)
- x264/x265: GPL (if linked); codec patents are the user's responsibility

## AppImage

Built by `packaging/appimage/build-appimage.sh` (the script CI calls):
it builds the release binary, stages an AppDir (binary as
`usr/bin/frameforge`, `AppRun`, `.desktop` + icon at the AppDir root and
under `usr/share/`) and runs `appimagetool`. Output defaults to
`FrameForge-0.1.0-x86_64.AppImage` at the repository root (`$OUTPUT`,
`$ARCH`, `$APPIMAGETOOL` override):

```bash
bash packaging/appimage/build-appimage.sh
```

The AppImage relies on host GTK/WebKitGTK/libmpv/FFmpeg libraries and host
GPU drivers (VAAPI/NVENC); `AppRun` leaves `LIBVA_DRIVER_NAME` to the host
environment.

## Platform support
- Pop!_OS 22.04 LTS (primary), Ubuntu 22.04/24.04 LTS
- Windows/macOS: explicitly out of scope for v1
