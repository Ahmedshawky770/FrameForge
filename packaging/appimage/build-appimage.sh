#!/bin/bash
# FrameForge AppImage build script.
#
# Prerequisites: cargo/rustc, node+npm (frontend build), appimagetool
# (set APPIMAGETOOL to its path, put it on PATH, or place it at the repo root).
#
# Usage:
#   bash packaging/appimage/build-appimage.sh
# Environment:
#   ARCH=x86_64                     architecture for appimagetool (default x86_64)
#   OUTPUT=<path>                   output AppImage (default <repo>/FrameForge-0.1.0-x86_64.AppImage)
#   APPDIR=<path>                   staging AppDir (default <repo>/build/AppDir)
#   APPIMAGETOOL=<path>             path to appimagetool binary
#   APPIMAGETOOL_ARGS="..."         extra args (e.g. --appimage-extract-and-run in CI without FUSE)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
APPDIR="${APPDIR:-${PROJECT_DIR}/build/AppDir}"
OUTPUT="${OUTPUT:-${PROJECT_DIR}/FrameForge-0.1.0-x86_64.AppImage}"
export ARCH="${ARCH:-x86_64}"

echo "=== FrameForge AppImage Builder ==="
echo "Project dir: ${PROJECT_DIR}"
echo "AppDir: ${APPDIR}"
echo "Output: ${OUTPUT}"
echo "ARCH: ${ARCH}"
echo ""

echo "[1/4] Building frontend and Rust application..."
cd "${PROJECT_DIR}"
npm ci --prefix apps/tauri-app
npm --prefix apps/tauri-app run build
cargo build --release --locked --bin frameforge-tauri-app

echo "[2/4] Populating AppDir..."
rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin"
mkdir -p "${APPDIR}/usr/lib"
mkdir -p "${APPDIR}/usr/share/applications"
mkdir -p "${APPDIR}/usr/share/icons/hicolor/128x128/apps"

cp "${PROJECT_DIR}/target/release/frameforge-tauri-app" "${APPDIR}/usr/bin/frameforge"
chmod +x "${APPDIR}/usr/bin/frameforge"

cp "${SCRIPT_DIR}/AppRun" "${APPDIR}/AppRun"
chmod +x "${APPDIR}/AppRun"

# .desktop file at the AppDir root (required by AppImage spec) and in usr/share.
cp "${PROJECT_DIR}/debian/frameforge.desktop" "${APPDIR}/frameforge.desktop"
cp "${PROJECT_DIR}/debian/frameforge.desktop" "${APPDIR}/usr/share/applications/frameforge.desktop"

# Icon at the AppDir root and in the hicolor theme.
cp "${PROJECT_DIR}/apps/tauri-app/src-tauri/icons/128x128.png" "${APPDIR}/frameforge.png"
cp "${PROJECT_DIR}/apps/tauri-app/src-tauri/icons/128x128.png" "${APPDIR}/usr/share/icons/hicolor/128x128/apps/frameforge.png"

echo "[3/4] Locating appimagetool..."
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

echo "[4/4] Building AppImage..."
# APPIMAGETOOL_ARGS is intentionally unquoted (word-splitting for flags).
# shellcheck disable=SC2086
"${APPIMAGETOOL_BIN}" ${APPIMAGETOOL_ARGS:-} "${APPDIR}" "${OUTPUT}"
chmod +x "${OUTPUT}"

echo ""
echo "=== AppImage built successfully ==="
echo "Output: ${OUTPUT}"
echo ""
echo "Notes:"
echo "  - This AppImage relies on host system libraries (GTK, WebKitGTK,"
echo "    libmpv, FFmpeg) and host GPU drivers for VAAPI/NVENC."
