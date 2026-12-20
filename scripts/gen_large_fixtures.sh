#!/usr/bin/env bash
# Generate large test fixtures for export-engine integration tests.
# CI-only: not committed.  Requires ffmpeg CLI.

set -euo pipefail

FIXTURE_DIR="crates/export-engine/tests/fixtures/large"
mkdir -p "$FIXTURE_DIR"

# 2GB H.264 + AAC, 10 min, 1080p, GOP=50, B-frames
ffmpeg -y -f lavfi -i testsrc=duration=600:size=1920x1080:rate=30 \
  -f lavfi -i sine=frequency=440:duration=600 \
  -c:v libx264 -preset ultrafast -crf 23 -g 50 -bf 3 \
  -c:a aac -b:a 128k -movflags +faststart \
  "$FIXTURE_DIR/test_2gb_h264.mp4"

# 5GB HEVC + AAC, 20 min, 4K, GOP=50
ffmpeg -y -f lavfi -i testsrc=duration=1200:size=3840x2160:rate=30 \
  -f lavfi -i sine=frequency=440:duration=1200 \
  -c:v libx265 -preset ultrafast -crf 28 -g 50 \
  -c:a aac -b:a 128k \
  "$FIXTURE_DIR/test_5gb_hevc.mkv"

# 1GB MPEG-TS: audio starts 50ms after video (itsoffset on audio input)
ffmpeg -y -f lavfi -i testsrc=duration=300:size=1280x720:rate=30 \
  -f lavfi -i sine=frequency=440:duration=300 \
  -c:v libx264 -preset ultrafast -crf 23 -g 50 \
  -c:a mp2 -b:a 128k \
  -map 0:v -map 1:a \
  -itsoffset 0.05 -map 1:a \
  -f mpegts \
  "$FIXTURE_DIR/test_1gb_ts.ts"

echo "Fixtures generated in $FIXTURE_DIR"
ls -lh "$FIXTURE_DIR"/
