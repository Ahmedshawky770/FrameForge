import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildEdl, toImportClips } from './edl.js';

test('buildEdl produces the import-DTO shape with defaults', () => {
  const edl = buildEdl({ clips: [], mode: 'stream-copy', destination: 'out.mp4' });
  assert.equal(edl.version, 1);
  assert.deepEqual(edl.tracks, [
    { kind: 'video', enabled: true, index: 0 },
    { kind: 'audio', enabled: true, index: 1 },
  ]);
  assert.deepEqual(edl.export, {
    mode: 'stream-copy',
    preset: 'fast',
    container: 'mp4',
    destination: 'out.mp4',
  });
});

test('buildEdl honors explicit mode/preset/container', () => {
  const edl = buildEdl({
    clips: [{ id: 0, path: 'a.mp4', segments: [{ start: 0, end: 5 }] }],
    mode: 'reencode',
    preset: 'slow',
    container: 'mkv',
    destination: 'out.mkv',
  });
  assert.equal(edl.export.mode, 'reencode');
  assert.equal(edl.export.preset, 'slow');
  assert.equal(edl.export.container, 'mkv');
  assert.equal(edl.export.destination, 'out.mkv');
});

test('toImportClips collapses each clip to one segment by default (export paths)', () => {
  const clips = [
    { path: 'a.mp4', start: 1, end: 4, segments: [{ start: 1, end: 2 }, { start: 3, end: 4 }] },
    { path: 'b.mp4', start: 0, end: 9 },
  ];
  assert.deepEqual(toImportClips(clips), [
    { id: 0, path: 'a.mp4', segments: [{ start: 1, end: 4 }] },
    { id: 1, path: 'b.mp4', segments: [{ start: 0, end: 9 }] },
  ]);
});

test('toImportClips preserves segment lists when asked (project save)', () => {
  const clips = [
    { path: 'a.mp4', start: 1, end: 4, segments: [{ start: 1, end: 2 }, { start: 3, end: 4 }] },
    { path: 'b.mp4', start: 0, end: 9, segments: [] },
  ];
  assert.deepEqual(toImportClips(clips, { preserveSegments: true }), [
    { id: 0, path: 'a.mp4', segments: [{ start: 1, end: 2 }, { start: 3, end: 4 }] },
    { id: 1, path: 'b.mp4', segments: [{ start: 0, end: 9 }] },
  ]);
});

test('toImportClips honors idBase (merge list is 1-based)', () => {
  const clips = toImportClips([{ path: 'a.mp4', start: 0, end: 5 }], { idBase: 1 });
  assert.equal(clips[0].id, 1);
});
