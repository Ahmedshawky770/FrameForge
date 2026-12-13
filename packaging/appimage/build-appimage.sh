#!/bin/bash
# FrameForge AppImage build script.
#
# Prerequisites: cargo/rustc, node+npm (frontend build), appimagetool
# (set APPIMAGETOOL to its path, put it on PATH, or place it at the repo root).
# Use a pinned, checksum-verified appimagetool — e.g. 1.9.1 from
# https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
# (SHA-256 ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0);
# never run an unverified "continuous" download.
# Optional but recommended: patchelf (bakes an $ORIGIN-relative RUNPATH into
# the binary so bundled libraries resolve even without LD_LIBRARY_PATH)
# and ldd (used to discover the FFmpeg/mpv libraries to bundle).
#
# Usage:
#   bash packaging/appimage/build-appimage.sh
# Environment:
#   ARCH=x86_64                     architecture for appimagetool (default x86_64)
#   OUTPUT=<path>                   output AppImage (default <repo>/FrameForge-0.1.0-x86_64.AppImage)
#   APPDIR=<path>                   staging AppDir (default <repo>/build/AppDir).
#                                   After canonicalization it must be a subdirectory
#                                   of the project dir or of ${TMPDIR:-/tmp}; the
#                                   script refuses to delete a pre-existing non-empty
#                                   directory it did not create.
#   APPIMAGETOOL=<path>             path to appimagetool binary
#   APPIMAGETOOL_ARGS="..."         extra args (e.g. --appimage-extract-and-run in CI without FUSE)
#
# Bundling: the libmpv/FFmpeg (libav*) shared libraries — and their
# non-system transitive dependencies — are copied into usr/lib below.
# GTK 3 and WebKitGTK 4.1 remain host-provided (Tauri runtime); AppRun
# checks library resolution at startup and reports what is missing.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
APPDIR="${APPDIR:-${PROJECT_DIR}/build/AppDir}"
OUTPUT="${OUTPUT:-${PROJECT_DIR}/FrameForge-0.1.0-x86_64.AppImage}"
export ARCH="${ARCH:-x86_64}"

# --- APPDIR safety -------------------------------------------------------
# APPDIR is deleted wholesale below (rm -rf). Because it is environment
# controllable, validate it before doing anything else: it must be a
# subdirectory of the project dir or of ${TMPDIR:-/tmp}, never the project
# dir itself, $HOME, a symlink, or the filesystem root.
fail() {
    echo "ERROR: $1" >&2
    exit 1
}

# Canonicalize before any prefix check. Textual prefix matching alone is
# bypassable: /tmp/../../etc matches /tmp/* lexically while resolving
# outside /tmp. realpath -m resolves `.`/`..`, duplicate slashes, and
# symlinks of existing ancestors without requiring the full path to exist.
canonicalize_path() {
    if command -v realpath >/dev/null 2>&1; then
        realpath -m -- "$1"
    elif command -v python3 >/dev/null 2>&1; then
        python3 -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$1"
    else
        fail "cannot canonicalize paths: install coreutils (realpath) or python3"
    fi
}

case "$APPDIR" in
    /*) ;;
    *) APPDIR="$PWD/$APPDIR" ;;
esac
if [ -L "$APPDIR" ]; then
    fail "refusing APPDIR='$APPDIR': it is a symlink"
fi
APPDIR="$(canonicalize_path "$APPDIR")"
PROJECT_CANON="$(canonicalize_path "$PROJECT_DIR")"
TMP_ROOT="$(canonicalize_path "${TMPDIR:-/tmp}")"
HOME_CANON="$(canonicalize_path "${HOME:-/nonexistent-home}")"

case "$APPDIR" in
    "" | "/" | "$PROJECT_CANON" | "$TMP_ROOT" | "$HOME_CANON")
        fail "refusing unsafe APPDIR='$APPDIR'"
        ;;
esac
case "$APPDIR" in
    "$PROJECT_CANON"/*) ;;
    "$TMP_ROOT"/*) ;;
    *)
        fail "APPDIR must be under $PROJECT_CANON or $TMP_ROOT after canonicalization (got '$APPDIR')"
        ;;
esac

# Only delete a previous staging dir that this script created (marker file)
# or that is completely empty. Anything else is left untouched.
clean_appdir() {
    if [ ! -e "$APPDIR" ]; then
        return 0
    fi
    if [ -f "$APPDIR/.frameforge-appdir" ]; then
        rm -rf -- "$APPDIR"
        return 0
    fi
    if [ -d "$APPDIR" ] && [ -z "$(ls -A -- "$APPDIR")" ]; then
        rm -rf -- "$APPDIR"
        return 0
    fi
    fail "refusing to delete '$APPDIR': it exists, is non-empty, and was not created by this script (no .frameforge-appdir marker). Move it aside or pick another APPDIR under ${PROJECT_DIR}/build or ${TMPDIR:-/tmp}."
}

# Clean any previous staging dir now (before the long build) so a refused
# APPDIR fails fast instead of after minutes of compilation.
clean_appdir

echo "=== FrameForge AppImage Builder ==="
echo "Project dir: ${PROJECT_DIR}"
echo "AppDir: ${APPDIR}"
echo "Output: ${OUTPUT}"
echo "ARCH: ${ARCH}"
echo ""

echo "[1/5] Building frontend and Rust application..."
cd "${PROJECT_DIR}"
npm ci --prefix apps/tauri-app
npm --prefix apps/tauri-app run build
cargo build --release --locked --bin frameforge-tauri-app

echo "[2/5] Populating AppDir..."
mkdir -p "${APPDIR}/usr/bin"
mkdir -p "${APPDIR}/usr/lib"
mkdir -p "${APPDIR}/usr/share/applications"
mkdir -p "${APPDIR}/usr/share/icons/hicolor/128x128/apps"
touch "${APPDIR}/.frameforge-appdir"

cp "${PROJECT_DIR}/target/release/frameforge-tauri-app" "${APPDIR}/usr/bin/frameforge"
chmod +x "${APPDIR}/usr/bin/frameforge"

cp "${SCRIPT_DIR}/AppRun" "${APPDIR}/AppRun"
chmod +x "${APPDIR}/AppRun"

# .desktop file at the AppDir root (required by AppImage spec) and in usr/share.
cp "${PROJECT_DIR}/debian/frameforge.desktop" "${APPDIR}/frameforge.desktop"
cp "${PROJECT_DIR}/debian/frameforge.desktop" "${APPDIR}/usr/share/applications/frameforge.desktop"
# The debian/ desktop file targets the .deb layout (/usr/bin/frameforge-tauri-app),
# but the AppImage binary is named usr/bin/frameforge (see AppRun). Rewrite every
# Exec= line (including Desktop Actions) to the AppImage binary name, otherwise
# desktop integration launches a nonexistent command.
sed -i 's/^Exec=frameforge-tauri-app/Exec=frameforge/' \
    "${APPDIR}/frameforge.desktop" \
    "${APPDIR}/usr/share/applications/frameforge.desktop"

# Icon at the AppDir root and in the hicolor theme.
cp "${PROJECT_DIR}/apps/tauri-app/src-tauri/icons/128x128.png" "${APPDIR}/frameforge.png"
cp "${PROJECT_DIR}/apps/tauri-app/src-tauri/icons/128x128.png" "${APPDIR}/usr/share/icons/hicolor/128x128/apps/frameforge.png"

echo "[3/5] Bundling FFmpeg/mpv libraries..."
BIN_PATH="${APPDIR}/usr/bin/frameforge"
LIBDIR="${APPDIR}/usr/lib"
if command -v ldd >/dev/null 2>&1; then
    is_system_lib() {
        case "$1" in
            libc.so* | libm.so* | libdl.so* | libpthread.so* | librt.so* | ld-linux* | libgcc_s.so* | libstdc++.so*) return 0 ;;
            # Host-coherence exclusions: the GL/display stack must come from
            # the host, matching its Mesa/driver versions. Bundling distro-
            # era copies of these (pulled in transitively via libmpv) breaks
            # WebKitGTK's DMABUF renderer against a newer host Mesa
            # ("did not find extension DRI_Mesa version 1" + segfault).
            libEGL.so* | libGL.so* | libGLX.so* | libGLdispatch.so* | libOpenGL.so* | \
            libgbm.so* | libdrm.so* | libglapi.so* | libepoxy.so* | \
            libwayland-*.so* | libva.so* | libva-*.so* | \
            libX11.so* | libX11-xcb.so* | libXext.so* | libXfixes.so* | libXrandr.so* | \
            libXrender.so* | libXcursor.so* | libXi.so* | libxcb*.so* | libxkbcommon.so*) return 0 ;;
            *) return 1 ;;
        esac
    }
    copy_lib() {
        local src="$1" name
        name="$(basename -- "$src")"
        if [ ! -e "${LIBDIR}/${name}" ]; then
            cp -L -- "$src" "${LIBDIR}/${name}"
        fi
    }
    # Direct dependencies: the app-specific native stack (mpv + FFmpeg).
    ldd "$BIN_PATH" 2>/dev/null | awk '/=>/{print $3}' | grep -E '/lib(mpv|avcodec|avformat|avutil|swscale|swresample|avfilter)\.so' | while read -r lib; do
        if [ -n "$lib" ] && [ -f "$lib" ]; then
            copy_lib "$lib"
        fi
    done || true
    # Transitive non-system dependencies of the bundled libraries. Iterate
    # to a fixpoint — stop only after a full pass copies nothing new —
    # with a safety cap, instead of a fixed pass count that could stop
    # before a deeper dependency chain is fully bundled and leave a
    # library missing on the target machine.
    count_libs() {
        find "${LIBDIR}" -maxdepth 1 \( -name '*.so' -o -name '*.so.*' \) | wc -l | tr -d ' '
    }
    _fixpoint=0
    for _pass in 1 2 3 4 5 6 7 8 9 10; do
        _before="$(count_libs)"
        for so in "${LIBDIR}"/*.so*; do
            [ -f "$so" ] || continue
            LD_LIBRARY_PATH="$LIBDIR" ldd "$so" 2>/dev/null | awk '/=>/{print $3}' | while read -r dep; do
                [ -n "$dep" ] && [ -f "$dep" ] || continue
                base="$(basename -- "$dep")"
                if ! is_system_lib "$base" && [ ! -e "${LIBDIR}/${base}" ]; then
                    cp -L -- "$dep" "${LIBDIR}/${base}"
                fi
            done || true
        done
        _after="$(count_libs)"
        if [ "$_after" -le "$_before" ]; then
            echo "Library bundling reached fixpoint after ${_pass} pass(es) (${_after} libraries bundled)."
            _fixpoint=1
            break
        fi
    done
    if [ "$_fixpoint" -eq 0 ]; then
        echo "WARNING: library bundling still growing after 10 passes; stopping. AppRun will report any libraries still missing at startup." >&2
    fi
    echo "Bundled libraries:"
    if ls "${LIBDIR}"/*.so* >/dev/null 2>&1; then
        ls -1 "${LIBDIR}"
    else
        echo "  (none found — the binary did not link libmpv/libav* dynamically)"
    fi
    if command -v patchelf >/dev/null 2>&1; then
        # shellcheck disable=SC2016 # $ORIGIN must stay literal for patchelf
        patchelf --add-rpath '$ORIGIN/../lib' "$BIN_PATH" \
            || echo "WARNING: patchelf --add-rpath failed; AppRun's LD_LIBRARY_PATH still applies" >&2
    else
        echo "WARNING: patchelf not found; bundled libraries rely on AppRun's LD_LIBRARY_PATH" >&2
    fi
else
    echo "WARNING: ldd not found; skipping library bundling (binary will need host libmpv/FFmpeg)" >&2
fi

echo "[4/5] Locating appimagetool..."
APPIMAGETOOL_BIN=""
if [ -n "${APPIMAGETOOL:-}" ]; then
    APPIMAGETOOL_BIN="${APPIMAGETOOL}"
elif command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL_BIN="$(command -v appimagetool)"
elif [ -x "${PROJECT_DIR}/appimagetool" ]; then
    APPIMAGETOOL_BIN="${PROJECT_DIR}/appimagetool"
else
    echo "ERROR: appimagetool not found."
    echo "Download it from https://github.com/AppImage/AppImageKit/releases"
    echo "and either put it on PATH, place it at ${PROJECT_DIR}/appimagetool,"
    echo "or set APPIMAGETOOL=<path>."
    exit 1
fi
chmod +x "${APPIMAGETOOL_BIN}" || true

echo "[5/5] Building AppImage..."
# APPIMAGETOOL_ARGS is intentionally unquoted (word-splitting for flags).
# shellcheck disable=SC2086
"${APPIMAGETOOL_BIN}" ${APPIMAGETOOL_ARGS:-} "${APPDIR}" "${OUTPUT}"
chmod +x "${OUTPUT}"

echo ""
echo "=== AppImage built successfully ==="
echo "Output: ${OUTPUT}"
echo ""
echo "Notes:"
echo "  - Bundled: libmpv + FFmpeg (libav*) libraries under usr/lib."
echo "  - Host-provided: GTK 3, WebKitGTK 4.1, GL/EGL/GBM + GPU drivers (VAAPI/NVENC) — intentionally not bundled (host Mesa coherence)."
echo "  - AppRun verifies library resolution at startup and reports missing libs."
