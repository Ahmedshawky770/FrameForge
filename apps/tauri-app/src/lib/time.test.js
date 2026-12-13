import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  convertDigits,
  formatDuration,
  formatTime,
  parseSeconds,
  parseTimeInput,
  parseTimeToSeconds,
} from './time.js';

test('formatTime renders M:SS.mmm and H:MM:SS.mmm', () => {
  assert.equal(formatTime(0), '0:00.000');
  assert.equal(formatTime(65.5), '1:05.500');
  assert.equal(formatTime(3661.25), '1:01:01.250');
});

test('formatTime clamps invalid input to zero', () => {
  assert.equal(formatTime(-5), '0:00.000');
  assert.equal(formatTime(Number.NaN), '0:00.000');
  assert.equal(formatTime(Infinity), '0:00.000');
});

test('formatDuration renders HH:MM:SS.mmm', () => {
  assert.equal(formatDuration(0), '00:00:00.000');
  assert.equal(formatDuration(3661.5), '01:01:01.500');
  assert.equal(formatDuration(90), '00:01:30.000');
});

test('arabic-indic digits are opt-in', () => {
  assert.equal(formatTime(65.5, false), '1:05.500');
  assert.equal(formatTime(65.5, true), '١:٠٥.٥٠٠');
  assert.equal(convertDigits('a1b2', true), 'a١b٢');
  assert.equal(convertDigits('a1b2', false), 'a1b2');
});

test('parseTimeInput is strict: invalid input yields null', () => {
  assert.equal(parseTimeInput('1:05.5'), 65.5);
  assert.equal(parseTimeInput('90'), 90);
  assert.equal(parseTimeInput(' 2:00 '), 120);
  assert.equal(parseTimeInput('1:02:03'), 3723);
  assert.equal(parseTimeInput('abc'), null);
  assert.equal(parseTimeInput('1:xx'), null);
  assert.equal(parseTimeInput('1:'), null);
  assert.equal(parseTimeInput(''), null);
  assert.equal(parseTimeInput('-5'), null);
  assert.equal(parseTimeInput(42), null);
});

test('parseTimeToSeconds is lenient: invalid input becomes 0 (pinned legacy behavior)', () => {
  assert.equal(parseTimeToSeconds('1:30'), 90);
  assert.equal(parseTimeToSeconds('1:2:3'), 3723);
  assert.equal(parseTimeToSeconds('45'), 45);
  assert.equal(parseTimeToSeconds('abc'), 0);
  assert.equal(parseTimeToSeconds(''), 0);
  assert.equal(parseTimeToSeconds(null), 0);
});

test('parseSeconds is lenient: invalid input becomes 0 (pinned legacy behavior)', () => {
  assert.equal(parseSeconds('1:30'), 90);
  assert.equal(parseSeconds('1:2:3'), 3723);
  assert.equal(parseSeconds('45'), 45);
  assert.equal(parseSeconds('abc'), 0);
  assert.equal(parseSeconds(''), 0);
});
