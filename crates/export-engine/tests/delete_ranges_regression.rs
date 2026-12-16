//! Regression: smart-render export with a deleted middle range must not
//! freeze/corrupt frames at the splices.
//!
//! The source is a realistic B-frame MP4 (x264 preset medium, bf=3, GOP 30)
//! generated with the ffmpeg CLI — the fixture generators used elsewhere
//! (ultrafast, bf=0) cannot reproduce this because their SPS matches the
//! boundary encoder's by accident. Keeping (0,2.5)s + (5.5,12)s exercises
//! copy -> reencode -> reencode -> copy -> reencode splices in one file.
//!
//! Assertions are end-to-end and would have caught the original bug three
//! independent ways: sequential decode stderr must be empty, the decoded
//! frame sequence must contain no duplicates (freeze) or gaps, and the
//! copied spans must be byte-identical to the source frames (proving the
//! stream-copy path ran instead of silently falling back to re-encode).
mod fixtures;
use fixtures::ts;

use frameforge_core_types::{
    Clip, Container, Edl, ExportMode, ExportSettings, Segment, SourceId, TimeRange, Track,
    TrackKind,
};
use frameforge_edit_engine::plan_export;
use frameforge_export_engine::{CancelToken, ExportExecutor, SmartRenderExecutor};
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn make_edl(path: &Path, ranges: &[(f64, f64)]) -> Edl {
    let segs: Vec<Segment> = ranges
        .iter()
        .map(|(a, b)| Segment {
            range: TimeRange::new(ts(*a), ts(*b)),
            source_id: SourceId(1),
        })
        .collect();
    Edl {
        version: 1,
        clips: vec![Clip {
            id: SourceId(1),
            path: path.to_path_buf(),
            segments: segs,
        }],
        tracks: vec![Track {
            kind: TrackKind::Video,
            enabled: true,
            index: Some(0),
            name: "V".into(),
            height: 80.0,
            muted: false,
            solo: false,
            locked: false,
            items: vec![],
        }],
        export: ExportSettings {
            mode: ExportMode::StreamCopy,
            preset: "fast".into(),
            container: Container::Mp4,
            vcodec: None,
            acodec: None,
            width: None,
            height: None,
            fps_num: None,
            fps_den: None,
            audio_sample_rate: None,
            audio_channels: None,
            destination: PathBuf::new(),
        },
    }
}

fn gen_source(path: &Path) {
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=30:duration=12",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=12",
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "23",
            "-bf",
            "3",
            "-g",
            "30",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(path)
        .status()
        .expect("ffmpeg must be available");
    assert!(status.success(), "ffmpeg failed to generate source");
}

/// Decode the whole file sequentially; returns per-frame raw bytes and the
/// decoder's stderr at `-v error` (empty iff the stream decodes cleanly).
fn decode_frames(path: &Path) -> (Vec<Vec<u8>>, String) {
    let null_out = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-i"])
        .arg(path)
        .args(["-f", "null", "-"])
        .output()
        .expect("ffmpeg decode");
    let stderr = String::from_utf8_lossy(&null_out.stderr).into_owned();

    let raw = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v", "-vsync", "0", "-f", "rawvideo", "-"])
        .output()
        .expect("ffmpeg raw decode");
    assert!(
        raw.status.success(),
        "raw decode failed for {}",
        path.display()
    );
    let frame_size = 320 * 240 * 3 / 2;
    let frames = raw
        .stdout
        .chunks_exact(frame_size)
        .map(|c| c.to_vec())
        .collect();
    (frames, stderr)
}

/// Sorted presentation timestamps must step uniformly: no holes (freeze)
/// and no collisions (dropped/merged frames) at the splices.
fn assert_pts_continuous(path: &Path) {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "packet=pts",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .expect("ffprobe must be available");
    let mut pts: Vec<i64> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<i64>().ok())
        .collect();
    pts.sort_unstable();
    assert!(pts.len() >= 100, "too few packets in {}", path.display());
    let mut steps: Vec<i64> = pts.windows(2).map(|w| w[1] - w[0]).collect();
    steps.sort_unstable();
    let median = steps[steps.len() / 2];
    assert!(median > 0, "non-positive median step in {}", path.display());
    for (i, s) in steps.iter().enumerate() {
        assert!(
            *s >= median * 2 / 5 && *s <= median * 19 / 10,
            "pts step {s} at sorted idx {i} outside [{}, {}] (median {median}) in {}",
            median * 2 / 5,
            median * 19 / 10,
            path.display()
        );
        let _ = i;
    }
}

#[test]
fn smart_delete_middle_decodes_clean_without_freeze() {
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg not available");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ff_delreg_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");
    gen_source(&src);
    let (src_frames, src_err) = decode_frames(&src);
    assert!(
        src_err.trim().is_empty(),
        "source must decode clean: {src_err}"
    );
    assert_eq!(src_frames.len(), 360, "source frame count");

    // Keep (0,2.5)s + (5.5,12)s: 75 + 195 = 270 frames.
    // Part layout: Copy[0,60) Reenc[60,75) | Reenc[75,90) Copy[90,240) Reenc[240,270)
    let edl = make_edl(&src, &[(0.0, 2.5), (5.5, 12.0)]);
    let plan = plan_export(&edl).expect("plan_export");

    // The "high" variant matters: its preset CRF (18) differs from the
    // source's (23), so boundary pic_init_qp would diverge unless the
    // boundary encoder is steered to the source value.
    for (ext, quality) in [("mp4", "medium"), ("mkv", "medium"), ("mp4", "high")] {
        let out = dir.join(format!("out_{quality}.{ext}"));
        let mut exec = SmartRenderExecutor::new(
            edl.clips.clone(),
            out.clone(),
            "copy".into(),
            quality.into(),
        );
        exec.run(&plan, &|_| {}, &CancelToken::new())
            .unwrap_or_else(|e| panic!("smart export to {ext} failed: {e}"));

        let (frames, err) = decode_frames(&out);
        assert!(
            err.trim().is_empty(),
            "decoded {ext} must have zero decode errors, got:\n{}",
            err.lines().take(5).collect::<Vec<_>>().join("\n")
        );
        assert_eq!(frames.len(), 270, "{ext} frame count (2 lost at joins?)");

        // No freeze: testsrc2 content changes every frame, so adjacent
        // decoded frames must never be byte-identical.
        for w in frames.windows(2) {
            assert_ne!(w[0], w[1], "consecutive identical frames (freeze) in {ext}");
        }

        // Copied spans must be bit-exact vs the source (stream copy ran);
        // a silent full-reencode fallback would fail here.
        assert_eq!(frames[0..60], src_frames[0..60], "{ext} head copy span");
        assert_eq!(frames[90..240], src_frames[180..330], "{ext} mid copy span");

        assert_pts_continuous(&out);
    }

    let _ = std::fs::remove_dir_all(&dir);
}
