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
`libwebkit2gtk-4.1-0`, GTK3, libssl3, libgl1, libglib2.0-0. The libav*
`Depends` entries use alternation so the same .deb metadata installs on
both Ubuntu 22.04 (libavcodec58-era FFmpeg 4.4) and 24.04 (libavcodec60-era
FFmpeg 6); CI builds one .deb per release on matching runners (see the
`deb-package` matrix job) because the binary links the build host's sonames.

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

The AppImage bundles the libmpv/FFmpeg (libav*) libraries it needs
(fixpoint bundling in the script) but relies on host GTK/WebKitGTK and host
GPU drivers (VAAPI/NVENC); `AppRun` leaves `LIBVA_DRIVER_NAME` to the host
environment.

## Releases (tag-driven)

Push a tag `vX.Y.Z` matching the workspace version in `Cargo.toml`
(`[workspace.package]`) and the `debian/changelog` version, and
`.github/workflows/release.yml` builds and publishes a GitHub Release:

- **AppImage** (`FrameForge-X.Y.Z-x86_64.AppImage`) — primary channel
- **.deb per Ubuntu release** (`frameforge_X.Y.Z-1_amd64-ubuntu22.04.deb`
  and `-ubuntu24.04.deb` — pick the one matching your release)
- **`frameforge-cli-x86_64`** binary
- **`SHA256SUMS`** for all assets, plus a signed GitHub build-provenance
  attestation for the asset set

Verify a download before running it:

```bash
sha256sum -c SHA256SUMS
gh attestation verify <file> --repo <owner>/FrameForge
```

Each .deb also carries a detached GPG signature (`<file>.deb.asc`) from the
release signing key (the .deb itself is still built with `-us -uc`; the
signature is applied to the finished asset by the release workflow):

```bash
gpg --import packaging/release-signing-pubkey.asc   # fingerprint below
gpg --verify frameforge_0.1.0-1_amd64-ubuntu22.04.deb.asc frameforge_0.1.0-1_amd64-ubuntu22.04.deb
```

Release signing key (Ed25519, sign-only):
`8BB5F3AC65AFF42CE875CC965A88A9777508470E` ("FrameForge Release Signing
<team@frameforge.org>"). The private half exists only in the maintainer
keyring and the repository's `DEB_GPG_PRIVATE_KEY` CI secret; custody/rotation
procedure: generate a replacement keypair, update the secret and
`packaging/release-signing-pubkey.asc`, and note the fingerprint change here.
Never commit private key material.

## Platform support
- Pop!_OS 22.04 LTS (primary), Ubuntu 22.04/24.04 LTS
- Windows/macOS: explicitly out of scope for v1
