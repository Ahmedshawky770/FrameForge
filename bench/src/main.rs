//! Real criterion benchmarks over pub APIs:
//! - media-probe `KeyframeIndex` binary searches (`latest_keyframe_at_or_before`,
//!   `first_keyframe_at_or_after`) over a synthetic sorted index.
//! - core-types `Timestamp::from_seconds` / `to_seconds` round-trips.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use frameforge_core_types::{Timebase, Timestamp};
use frameforge_media_probe::{KeyframeEntry, KeyframeIndex};

fn synthetic_index(n: u64) -> KeyframeIndex {
    let tb = Timebase::new(1, 1_000_000);
    KeyframeIndex {
        entries: (0..n)
            .map(|i| KeyframeEntry {
                pts: Timestamp::new((i * 2_000_000) as i64, tb),
                file_offset: i * 4096,
            })
            .collect(),
    }
}

fn bench_latest_keyframe(c: &mut Criterion) {
    let index = synthetic_index(10_000);
    let tb = Timebase::new(1, 1_000_000);
    c.bench_function("media_probe_latest_keyframe_at_or_before", |b| {
        b.iter(|| {
            let target = black_box(Timestamp::from_seconds(12_345.678, tb));
            black_box(
                index
                    .latest_keyframe_at_or_before(&target)
                    .map(|e| e.file_offset),
            )
        })
    });
}

fn bench_first_keyframe(c: &mut Criterion) {
    let index = synthetic_index(10_000);
    let tb = Timebase::new(1, 1_000_000);
    c.bench_function("media_probe_first_keyframe_at_or_after", |b| {
        b.iter(|| {
            let target = black_box(Timestamp::from_seconds(12_345.678, tb));
            black_box(
                index
                    .first_keyframe_at_or_after(&target)
                    .map(|e| e.file_offset),
            )
        })
    });
}

fn bench_timestamp_roundtrip(c: &mut Criterion) {
    let tb = Timebase::new(1, 1_000_000);
    c.bench_function("core_types_timestamp_roundtrip", |b| {
        b.iter(|| {
            let ts = Timestamp::from_seconds(black_box(3_600.123_456), tb);
            black_box(ts.to_seconds())
        })
    });
}

criterion_group!(
    benches,
    bench_latest_keyframe,
    bench_first_keyframe,
    bench_timestamp_roundtrip
);
criterion_main!(benches);
