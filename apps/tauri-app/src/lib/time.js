// Time parsing/formatting utilities (pure; no DOM, no Tauri).
// Extracted from main.js. The two dialects are preserved deliberately:
// - parseTimeInput: strict (null on invalid) — used for sync ranges.
// - parseTimeToSeconds / parseSeconds: lenient (invalid becomes 0) —
//   used by trim/delete/split fields. Tests pin both behaviors so a
//   future unification is a conscious decision, not an accident.

export function convertDigits(str, arabicDigits = false) {
  if (!arabicDigits) return str;
  const map = ['٠','١','٢','٣','٤','٥','٦','٧','٨','٩'];
  return String(str).replace(/[0-9]/g, d => map[d]);
}
export function formatTime(s, arabicDigits = false) {
  const toArabicDigits = (x) => convertDigits(x, arabicDigits);
  if (!isFinite(s) || s < 0) s = 0;
  const totalSeconds = Math.round(s * 1000) / 1000;
  const h = Math.floor(totalSeconds / 3600);
  const m = Math.floor((totalSeconds % 3600) / 60);
  const sec = totalSeconds % 60;
  const secStr = sec.toFixed(3).padStart(6, '0');
  if (h > 0) return toArabicDigits(`${h}:${String(m).padStart(2, '0')}:${secStr}`);
  return toArabicDigits(`${m}:${secStr}`);
}
export function formatDuration(sec, arabicDigits = false) {
  const toArabicDigits = (x) => convertDigits(x, arabicDigits);
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  const whole = Math.floor(s);
  const ms = Math.round((s - whole) * 1000);
  return toArabicDigits(`${String(h).padStart(2,'0')}:${String(m).padStart(2,'0')}:${String(whole).padStart(2,'0')}.${String(ms).padStart(3,'0')}`);
}
export function parseTimeToSeconds(str) {
  if (!str) return 0;
  const parts = str.split(':').map(p => parseFloat(p) || 0);
  if (parts.length === 2) return parts[0] * 60 + parts[1];
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
  return Number(str) || 0;
}
export function parseTimeInput(str) {
  if (typeof str !== 'string') return null;
  const s = str.trim();
  if (!s) return null;
  if (s.includes(':')) {
    const parts = s.split(':').map(p => p.trim());
    if (parts.some(p => p === '' || !isFinite(Number(p)))) return null;
    return parseTimeToSeconds(s);
  }
  const n = Number(s);
  if (!isFinite(n) || n < 0) return null;
  return n;
}
export function parseSeconds(str) {
  if (!str) return 0;
  const parts = str.split(':').map(p => parseFloat(p) || 0);
  if (parts.length === 3) return parts[0]*3600 + parts[1]*60 + parts[2];
  if (parts.length === 2) return parts[0]*60 + parts[1];
  return parts[0];
}