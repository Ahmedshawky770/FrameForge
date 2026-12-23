    import { invoke } from '@tauri-apps/api/core';
    import { listen } from '@tauri-apps/api/event';
    import { translate } from './lib/i18n.js';
    import { formatDuration, formatTime, parseSeconds, parseTimeInput, parseTimeToSeconds } from './lib/time.js';
    import { buildEdl, toImportClips } from './lib/edl.js';


    let currentLocale = 'en';
    let currentTheme = 'system';
    let useArabicDigits = false;

    // ---- Project state ----
    let projectClips = [];
    let isMuted = false;
    const UNDO_LIMIT = 20;
    const undoStack = [];
    const redoStack = [];
    function pushUndo() {
      undoStack.push(JSON.stringify(projectClips));
      if (undoStack.length > UNDO_LIMIT) undoStack.shift();
      redoStack.length = 0;
    }
    function undo() {
      if (undoStack.length === 0) { toast(t('msg.nothing-to-undo')); return; }
      redoStack.push(JSON.stringify(projectClips));
      projectClips = JSON.parse(undoStack.pop());
      selectedClipIndex = null;
      renderClipList();
      updateCompatibility();
      toast(t('msg.undo'));
    }
    function redo() {
      if (redoStack.length === 0) { toast(t('msg.nothing-to-redo')); return; }
      undoStack.push(JSON.stringify(projectClips));
      projectClips = JSON.parse(redoStack.pop());
      selectedClipIndex = null;
      renderClipList();
      updateCompatibility();
      toast(t('msg.redo'));
    }

    function t(key, params = {}) { return translate(currentLocale, key, params); }

    // Localize [data-i18n*] nodes under root (document or element, incl.
    // root itself). Dynamically created nodes call this right after
    // insertion so re-renders stay localized without a full applyLanguage().
    function applyI18n(root) {
      const scope = root || document;
      const els = [];
      if (scope.nodeType === 1) els.push(scope);
      scope.querySelectorAll('[data-i18n],[data-i18n-aria],[data-i18n-title]').forEach(el => els.push(el));
      els.forEach(el => {
        if (el.hasAttribute('data-i18n')) el.textContent = t(el.getAttribute('data-i18n'));
        if (el.hasAttribute('data-i18n-aria')) el.setAttribute('aria-label', t(el.getAttribute('data-i18n-aria')));
        if (el.hasAttribute('data-i18n-title')) el.setAttribute('title', t(el.getAttribute('data-i18n-title')));
      });
    }

    function applyLanguage() {
      document.documentElement.lang = currentLocale;
      document.documentElement.dir = currentLocale === 'ar' ? 'rtl' : 'ltr';
      document.title = t('app.title');
      applyI18n(document);
      const playOverlay = document.getElementById('play-overlay');
      if (playOverlay) playOverlay.setAttribute('aria-label', t('btn.play'));
      const elsMute = document.getElementById('btn-mute');
      if (elsMute) elsMute.setAttribute('aria-label', isMuted ? t('btn.unmute') : t('btn.mute'));
      const placeholder = document.getElementById('placeholder');
      if (placeholder) {
        // Placeholder text is rendered from data-i18n spans by applyLanguage();
        // nothing extra to do here.
      }

      document.querySelectorAll('#locale-dropdown .dropdown-item').forEach(el => {
        el.setAttribute('aria-selected', el.getAttribute('data-locale') === currentLocale ? 'true' : 'false');
      });
      // Re-render dynamic lists so their translated strings update.
      try { renderClipList(); } catch (e) { console.error('applyLanguage: renderClipList failed', e); }
      try { renderDeleteRanges(); } catch (e) { console.error('applyLanguage: renderDeleteRanges failed', e); }
      try { renderMergeList(); } catch (e) { console.error('applyLanguage: renderMergeList failed', e); }
      try { renderSplitList(); } catch (e) { console.error('applyLanguage: renderSplitList failed', e); }
      try { window.renderConvertList?.(); } catch (e) { console.error('applyLanguage: renderConvertList failed', e); }
      try { updateDurationCounter(); } catch (e) { console.error('applyLanguage: updateDurationCounter failed', e); }
      try {
        const elsMute = document.getElementById('btn-mute');
        if (elsMute) elsMute.setAttribute('aria-label', isMuted ? t('btn.unmute') : t('btn.mute'));
      } catch (e) {}
      try {
        const elsPanelToggle = document.getElementById('btn-toggle-panel');
        if (elsPanelToggle) {
          const collapsed = document.getElementById('project-panel')?.classList.contains('collapsed');
          elsPanelToggle.setAttribute('aria-label', collapsed ? t('btn.expandPanel') : t('btn.collapsePanel'));
        }
      } catch (e) {}
      // Re-position the mpv child window after RTL/LTR switch so it stays
      // aligned with #video-surface when the layout flips.
      if (currentFile) scheduleSync();
    }

    function applyTheme() {
      let effective = currentTheme;
      if (currentTheme === 'system') {
        effective = window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
      }
      document.documentElement.setAttribute('data-theme', effective);
      const meta = document.getElementById('meta-theme-color');
      if (meta) meta.setAttribute('content', effective === 'light' ? '#ebe6dc' : '#0f1115');
    }

    // Follow OS theme changes live while the user is on the system theme.
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
      if (currentTheme === 'system') applyTheme();
    });

    // ============================================================
    // UI HELPERS — أدوات واجهة المستخدم الجديدة
    // ============================================================

    function setButtonLoading(button, isLoading) {
      if (!button) return;
      if (isLoading) {
        button.classList.add('loading');
        button.disabled = true;
        button.setAttribute('aria-busy', 'true');
      } else {
        button.classList.remove('loading');
        button.disabled = false;
        button.removeAttribute('aria-busy');
      }
    }

    function showSkeleton(container, count = 3) {
      if (!container) return;
      container.innerHTML = '';
      for (let i = 0; i < count; i++) {
        const skel = document.createElement('div');
        skel.className = 'skeleton';
        skel.style.height = '48px';
        skel.style.width = '100%';
        container.appendChild(skel);
      }
    }

    function toast(msg, ms = 3000) {
      const el = document.getElementById('toast');
      if (!el) return;
      el.textContent = msg;
      el.setAttribute('aria-label', msg);
      el.classList.add('show');
      clearTimeout(el._toastTimer);
      el._toastTimer = setTimeout(() => {
        el.classList.remove('show');
      }, ms);
    }

    function setStatus(msg) {
      const el = document.getElementById('status');
      if (el) el.textContent = msg;
    }

    // Surface backend failures that used to vanish into unhandled promise
    // rejections (console-only). The status line is non-intrusive.
    function reportInvokeError(context, e) {
      console.error(context + ' failed', e);
      setStatus(t('msg.opFailed', { error: e }));
    }

    // Escape user-controlled text (file names) before innerHTML interpolation.
    function escHtml(s) {
      return String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
    }

    function on(id, ev, fn) {
      const el = document.getElementById(id);
      if (!el) { console.warn(`main.js: element #${id} missing for ${ev} listener`); return; }
      el.addEventListener(ev, fn);
    }

    function sanitizeSegmentName(name) {
      const base = String(name ?? '').trim().replace(/\\/g, '/').split('/').pop() || '';
      if (!base || base === '.' || base === '..') return '';
      return base;
    }

    function fmtTime(s) { return formatTime(s, useArabicDigits); }

    function updateTimeline() {
      const elsTimelineProgress = document.getElementById('timeline-progress');
      const elsTimelineThumb = document.getElementById('timeline-thumb');
      if (!elsTimelineProgress || !elsTimelineThumb) return;
      const t = getDisplayTime();
      const pct = duration > 0 ? ((t / duration) * 100) : 0;
      const rtl = document.documentElement.dir === 'rtl';
      const clamped = Math.max(0, Math.min(100, pct));
      elsTimelineProgress.style.width = `${clamped}%`;
      if (rtl) {
        elsTimelineProgress.style.marginLeft = 'auto';
        elsTimelineProgress.style.marginRight = '0';
        elsTimelineThumb.style.right = `${clamped}%`;
        elsTimelineThumb.style.left = 'auto';
        if (elsTimelineThumb) elsTimelineThumb.style.transform = 'translate(50%, -50%)';
      } else {
        elsTimelineProgress.style.marginLeft = '';
        elsTimelineProgress.style.marginRight = '';
        elsTimelineThumb.style.left = `${clamped}%`;
        elsTimelineThumb.style.right = 'auto';
        if (elsTimelineThumb) elsTimelineThumb.style.transform = 'translate(-50%, -50%)';
      }
      const elsTimelineBar = document.getElementById('timeline-bar');
      if (elsTimelineBar) elsTimelineBar.setAttribute('aria-valuenow', Math.round(pct));
    }

    // ---- State ----
    let isPlaying = false;
    let duration = 0;
    let currentFile = null;
    let currentDisplayTime = 0;
    let mpvTime = 0; // raw player time (logic only)
    let seekLockActive = false;
    let seekLockTarget = 0;
    let seekLockUntil = 0;
    let seekLockLastMpv = null;
    let seekLockStableCount = 0;
    let seekInvokeResolved = false;
    let preSeekTime = 0;
    let prevIsPlaying = false;
    let adReviewCandidates = [];
    let seekChain = Promise.resolve();
    let isScrubbing = false;

    // Export progress / cancellation state.
    let exportInProgress = false;
    let exportOwner = null; // 'main' | 'convert' | 'merge' | 'delete-ranges' | 'split' | 'ad-export'
    let exportProgressTimer = null;

    // ---- A/V sync (mpv audio-delay, playback only) ----
    // audioDelaySeconds is the file's GLOBAL audio-delay. syncRanges are per-range
    // ADDITIONAL offsets (no overlaps) applied only while the playhead is inside
    // [start,end). Effective = global + active_range.offset. Positive = audio is
    // heard later (use when audio leads the picture). The source file is never
    // modified. Per-file persistence (path+size+mtime) lives in Rust.
    let audioDelaySeconds = 0;
    let syncRanges = [];            // [{ start, end, offset }] seconds
    let lastAppliedDelay = null;    // last value sent to mpv (avoid redundant calls)
    const AVSYNC_STEP = 0.010;        // 10 ms per click
    const AVSYNC_STEP_LARGE = 0.100;  // 100 ms with Shift
    const AVSYNC_LIMIT = 5.0;         // clamp to ±5 s

    const clampDelay = (s) => Math.max(-AVSYNC_LIMIT, Math.min(AVSYNC_LIMIT, s));

    function updateAvsyncLabel() {
      const input = document.getElementById('avsync-input');
      if (!input) return;
      const ms = Math.round(audioDelaySeconds * 1000);
      // Don't clobber the field while the user is typing in it.
      if (document.activeElement !== input) input.value = String(ms);
    }

    // Effective delay for a raw playhead time: global + active range offset.
    function effectiveAudioDelay(t) {
      let extra = 0;
      for (const r of syncRanges) {
        if (t >= r.start && t < r.end) { extra = r.offset; break; }
      }
      return clampDelay(audioDelaySeconds + extra);
    }

    // Apply the effective delay for time t, only when it changed (or forced).
    async function applyEffectiveDelay(t, force = false) {
      const target = effectiveAudioDelay(t);
      if (!force && target === lastAppliedDelay) return;
      lastAppliedDelay = target;
      try { await invoke('player_set_audio_delay', { seconds: target }); }
      catch (e) { reportInvokeError('player_set_audio_delay', e); }
    }

    async function persistSync() {
      if (!currentFile) return;
      try {
        await invoke('audio_sync_set', {
          path: currentFile,
          global: audioDelaySeconds,
          ranges: syncRanges,
        });
      } catch (e) { reportInvokeError('audio_sync_set', e); }
    }

    // Change the GLOBAL offset (manual control). Persists and re-applies.
    async function applyGlobal(seconds, { persist = true } = {}) {
      audioDelaySeconds = clampDelay(seconds);
      updateAvsyncLabel();
      if (persist) await persistSync();
      await applyEffectiveDelay(mpvTime, true);
    }

    async function loadAudioDelayForFile() {
      audioDelaySeconds = 0;
      syncRanges = [];
      lastAppliedDelay = null;
      updateAvsyncLabel();
      renderSyncRanges();
      const fromEl = document.getElementById('sync-from');
      const toEl = document.getElementById('sync-to');
      if (fromEl) fromEl.value = '';
      if (toEl) toEl.value = '';
      updateAvSuggestion();
      if (!currentFile) return;
      // Restore this file's persisted sync state (keyed by path+size+mtime
      // in the backend, so a replaced file never inherits stale offsets).
      // This is the read half of persistSync(); without it the stored
      // state was write-only and edits were lost on reopen.
      try {
        const saved = await invoke('audio_sync_get', { path: currentFile });
        if (saved && (saved.global || (saved.ranges && saved.ranges.length))) {
          audioDelaySeconds = clampDelay(saved.global || 0);
          syncRanges = (saved.ranges || [])
            .filter(r => r && Number.isFinite(r.start) && Number.isFinite(r.end)
              && Number.isFinite(r.offset) && r.end > r.start)
            .map(r => ({ start: r.start, end: r.end, offset: clampDelay(r.offset) }))
            .sort((a, b) => a.start - b.start);
          updateAvsyncLabel();
          renderSyncRanges();
        }
      } catch (e) {
        reportInvokeError('audio_sync_get', e);
      }
      await applyEffectiveDelay(mpvTime, true);
      updateAvSuggestion();
    }

    // Hint-only auto-detection suggestion (container stream start times).
    // Never applied silently — mpv already honors container offsets, so
    // applying this automatically could double-correct an in-sync file.
    async function updateAvSuggestion() {
      const el = document.getElementById('avsync-suggestion');
      if (!el) return;
      if (!currentFile) { el.textContent = ''; return; }
      try {
        const v = await invoke('media_detect_av_offset', { path: currentFile });
        if (typeof v === 'number' && isFinite(v) && Math.abs(v) >= 0.001) {
          el.textContent = t('msg.avsyncSuggestion', { ms: Math.round(v * 1000) });
        } else {
          el.textContent = '';
        }
      } catch (e) {
        el.textContent = '';
      }
    }

    function nudgeAudioDelay(dir, large) {
      const step = (large ? AVSYNC_STEP_LARGE : AVSYNC_STEP) * dir;
      // "Audio later" (+dir) increases the delay; "Audio earlier" (-dir) lowers it.
      applyGlobal(audioDelaySeconds + step);
    }

    // ---- Per-range additional offsets (no overlaps) ----
    function rangesOverlap(s1, e1, s2, e2) {
      return s1 < e2 && s2 < e1;
    }

    function addSyncRange() {
      const start = parseTimeInput(document.getElementById('sync-from').value);
      const end = parseTimeInput(document.getElementById('sync-to').value);
      const offsetMs = parseFloat(document.getElementById('sync-range-offset').value);
      if (start == null || end == null) { toast(t('msg.rangeInvalid')); return; }
      if (!(end > start)) { toast(t('msg.rangeInvalid')); return; }
      if (start < 0 || (duration && end > duration)) { toast(t('msg.rangeInvalid')); return; }
      if (!Number.isFinite(offsetMs)) { toast(t('msg.rangeInvalid')); return; }
      for (const r of syncRanges) {
        if (rangesOverlap(start, end, r.start, r.end)) { toast(t('msg.rangeOverlap')); return; }
      }
      syncRanges.push({ start, end, offset: clampDelay(offsetMs / 1000) });
      syncRanges.sort((a, b) => a.start - b.start);
      document.getElementById('sync-from').value = '';
      document.getElementById('sync-to').value = '';
      renderSyncRanges();
      persistSync();
      applyEffectiveDelay(mpvTime, true);
    }

    function removeSyncRange(i) {
      syncRanges.splice(i, 1);
      renderSyncRanges();
      persistSync();
      applyEffectiveDelay(mpvTime, true);
    }

    function renderSyncRanges() {
      const ul = document.getElementById('sync-ranges-list');
      if (!ul) return;
      ul.innerHTML = '';
      syncRanges.forEach((r, i) => {
        const li = document.createElement('li');
        const span = document.createElement('span');
        const ms = Math.round(r.offset * 1000);
        span.textContent = `${fmtTime(r.start)} → ${fmtTime(r.end)}  (${ms > 0 ? '+' : ''}${ms} ms)`;
        const del = document.createElement('button');
        del.className = 'icon';
        del.textContent = '✕';
        del.setAttribute('aria-label', t('btn.removeRange'));
        del.title = t('btn.removeRange');
        del.addEventListener('click', () => removeSyncRange(i));
        li.appendChild(span);
        li.appendChild(del);
        ul.appendChild(li);
      });
    }

    async function seekPlayer(seconds) {
      seekInvokeResolved = false;
      preSeekTime = mpvTime;
      // The .catch() resets the chain to a resolved promise after a failed
      // seek; without it one rejection would poison every later seek
      // (each .then() on a rejected chain skips its callback and re-rejects).
      let seekFailed = false;
      await (seekChain = seekChain.then(async () => {
        await invoke('player_seek', { seconds });
        seekInvokeResolved = true;
      }).catch((e) => {
        seekFailed = true;
        reportInvokeError('player_seek', e);
        seekInvokeResolved = true;
      }));
      // Evaluate range switching at the seek destination immediately —
      // but only when the seek actually happened. After a failed seek the
      // playhead is still at the old position, and applying the delay for
      // `seconds` would switch A/V sync to the wrong range until the next
      // poll/property event corrected it.
      if (!seekFailed) applyEffectiveDelay(seconds, true);
    }

    function getDisplayTime() {
      return seekLockActive ? seekLockTarget : currentDisplayTime;
    }

    function seekLockTimeoutMs(target) {
      const prev = seekLockActive ? seekLockTarget : currentDisplayTime;
      const distMin = Math.abs(target - prev) / 60;
      return Math.min(60000, 10000 + Math.round(distMin * 500));
    }

    function acquireSeekLock(target) {
      seekLockActive = true;
      seekLockTarget = target;
      seekLockUntil = Date.now() + seekLockTimeoutMs(target);
      seekLockLastMpv = null;
      seekLockStableCount = 0;
      seekInvokeResolved = false;
      currentDisplayTime = target;
    }

    function releaseSeekLock(actualTime) {
      seekLockActive = false;
      if (Number.isFinite(actualTime)) currentDisplayTime = actualTime;
      seekLockTarget = 0;
      seekLockUntil = 0;
      seekLockLastMpv = null;
      seekLockStableCount = 0;
    }

    function waitForSeekLockRelease() {
      if (!seekLockActive) return Promise.resolve();
      return new Promise((resolve) => {
        const maxWait = Math.max(0, seekLockUntil - Date.now()) + 1000;
        const timer = setTimeout(() => resolve(), maxWait);
        const poll = () => {
          if (!seekLockActive) { clearTimeout(timer); resolve(); }
          else setTimeout(poll, 100);
        };
        poll();
      });
    }

    function updateTimeDisplays() {
      const t = getDisplayTime();
      const bar = document.getElementById('timeline-bar');
      if (bar) bar.classList.toggle('seeking', seekLockActive);
      const elsTime = document.getElementById('time-display');
      if (elsTime && !isTimeEditing) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
      const elsVideoTime = document.getElementById('video-current-time');
      if (elsVideoTime && !isTimeEditing) elsVideoTime.textContent = fmtTime(t);
      const elsDuration = document.getElementById('video-duration');
      if (elsDuration) elsDuration.textContent = fmtTime(duration);
      const elsProgressFill = document.getElementById('video-progress-fill');
      const elsProgressThumb = document.getElementById('video-progress-thumb');
      const pct = duration > 0 ? (t / duration) * 100 : 0;
      if (elsProgressFill) elsProgressFill.style.width = pct + '%';
      if (elsProgressThumb) elsProgressThumb.style.left = pct + '%';
      updateTimeline();
      // split indicator
      const splitIndicator = document.getElementById('split-indicator');
      const timelineBar = document.getElementById('timeline-bar');
      if (splitIndicator && timelineBar && duration > 0) {
        const p = (t / duration) * 100;
        const dir = document.documentElement.dir;
        if (dir === 'rtl') { splitIndicator.style.right = p + '%'; splitIndicator.style.left = 'auto'; }
        else { splitIndicator.style.left = p + '%'; splitIndicator.style.right = 'auto'; }
        splitIndicator.style.display = 'block';
      }
    }

    // Preview-edited auto-skip on raw mpvTime (never the seek-locked display
    // target). Shared by the poll path and the player://property event path.
    async function maybeSkipDeletedRange() {
      if (!(previewEdited && isPlaying && !isScrubbing && !seekLockActive && Number.isFinite(mpvTime))) return;
      for (const r of deleteRanges) {
        if (mpvTime >= r.start && mpvTime < r.end) {
          acquireSeekLock(r.end);
          await seekPlayer(r.end);
          break;
        }
      }
    }

    // Live state pushed by mpv property observation (player://property,
    // throttled to 10/s in the adapter). Time-pos updates the displays,
    // the seek-lock pin release, A/V-range switching and auto-skip
    // directly; pause/duration changes resync via a full refreshState().
    async function onPlayerProperty(name, value) {
      if (name === 'time-pos') {
        if (typeof value !== 'number' || !Number.isFinite(value)) return;
        mpvTime = value;
        if (!seekLockActive) {
          currentDisplayTime = value;
        } else if (seekInvokeResolved && Math.abs(mpvTime - seekLockTarget) <= 0.35) {
          releaseSeekLock(mpvTime);
        }
        updateTimeDisplays();
        applyEffectiveDelay(mpvTime);
        await maybeSkipDeletedRange();
      } else if (name === 'pause' || name === 'duration') {
        await refreshState();
      }
    }

    async function refreshState() {
      try {
        const st = await invoke('player_state');
        duration = st.duration;
        renderDeleteRangeMarkers();
        mpvTime = (typeof st.current_time === 'number' && isFinite(st.current_time)) ? st.current_time : mpvTime;
        prevIsPlaying = isPlaying;
        isPlaying = !st.paused;

        // Seek lock reconciliation (display only; logic uses mpvTime)
        if (seekLockActive) {
          const now = Date.now();
          const suspiciousZero = seekLockTarget > 0.5 && mpvTime === 0;
          const valid = Number.isFinite(mpvTime) && !suspiciousZero;
          let release = false;
          if (seekInvokeResolved && valid) {
            const sameAsPre = Math.abs(mpvTime - preSeekTime) < 0.05;
            const targetNearPre = Math.abs(seekLockTarget - preSeekTime) <= 0.35;
            if (!(sameAsPre && !targetNearPre)) {
              if (seekLockLastMpv !== null && Math.abs(mpvTime - seekLockLastMpv) < 0.05) {
                seekLockStableCount += 1;
              } else {
                seekLockStableCount = 0;
              }
              seekLockLastMpv = mpvTime;
              if (seekLockStableCount >= 1) release = true;
            }
          }
          if (!prevIsPlaying && isPlaying) release = true;
          if (now >= seekLockUntil) release = true;
          if (release) {
            const actual = valid ? mpvTime : seekLockTarget;
            releaseSeekLock(actual);
          }
        } else {
          currentDisplayTime = Number.isFinite(mpvTime) ? mpvTime : currentDisplayTime;
        }

        if (aroundCutRunning && !isPlaying && !aroundCutCancel) {
          aroundCutCancel = true;
          invoke('player_clear_window').catch(e => reportInvokeError('player_clear_window', e));
        }
        updateDurationCounter();
        // Preview edited: skip deleted ranges during playback (uses mpvTime, not locked target)
        await maybeSkipDeletedRange();
        const elsPlay = document.getElementById('btn-play-pause');
        if (elsPlay) elsPlay.textContent = isPlaying ? t('btn.pause') : t('btn.play');
        // All displays from getDisplayTime()
        updateTimeDisplays();
        // A/V sync: evaluate per-range offsets on raw mpvTime polling.
        // Boundary switching is therefore up to one poll (~500 ms) late; see note.
        applyEffectiveDelay(mpvTime);
        const elsPlayOverlay = document.getElementById('play-overlay');
        if (elsPlayOverlay) {
          elsPlayOverlay.classList.toggle('hidden', isPlaying);
        }
        const elsPlayIcon = document.getElementById('play-icon');
        const elsPauseIcon = document.getElementById('pause-icon');
        if (elsPlayIcon && elsPauseIcon) {
          elsPlayIcon.style.display = isPlaying ? 'none' : 'inline-flex';
          elsPauseIcon.style.display = isPlaying ? 'inline-flex' : 'none';
        }

        // Update split button enabled state for selected clip
        if (selectedClipIndex !== null) {
          const splitBtns = document.querySelectorAll('.btn-split');
          splitBtns.forEach(btn => {
            const btnIdx = parseInt(btn.dataset.clipIndex, 10);
            btn.disabled = btnIdx !== selectedClipIndex || !currentFile || !duration || seekLockActive;
          });
        }
      } catch (e) {
        setStatus(t('msg.error', { error: e }));
      }
    }

    // Confine mpv rendering to a dedicated X11 child window sized to #video-surface,
    // so video cannot cover the whole app.
    // X11 uses physical pixels; CSS getBoundingClientRect() returns CSS pixels, so
    // multiply by devicePixelRatio (e.g. 2 on HiDPI) to avoid wrong size/position.
    async function syncChildWindowGeometry() {
      if (!currentFile) return;
      const surface = document.getElementById('video-surface');
      if (!surface) return;
      const r = surface.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const w = Math.max(1, Math.round(r.width * dpr));
      const h = Math.max(1, Math.round(r.height * dpr));
      const x = Math.round(r.x * dpr);
      const y = Math.round(r.y * dpr);
      console.log('[mpv-child] geometry rect=', { x: r.x, y: r.y, w: r.width, h: r.height },
        'dpr=', dpr, 'sending=', { x, y, w, h });
      await invoke('player_resize_child_window', {
        x, y, width: w, height: h
      }).catch(e => reportInvokeError('mpv child window resize', e));
    }

    // Throttled geometry sync via requestAnimationFrame to avoid flooding X11 calls.
    let syncRaf = 0;
    const scheduleSync = () => {
      cancelAnimationFrame(syncRaf);
      syncRaf = requestAnimationFrame(async () => {
        syncRaf = 0;
        await syncChildWindowGeometry();
      });
    };

    // showScrubPreview / scheduleScrubPreview were dead code (never called,
    // and scheduleScrubPreview was the only caller). Removed.
    async function hideScrubPreview() {
      const elsScrubPreview = document.getElementById('scrub-preview');
      const elsTimelineScrubPreview = document.getElementById('timeline-scrub-preview');
      if (elsScrubPreview) elsScrubPreview.style.display = 'none';
      if (elsTimelineScrubPreview) elsTimelineScrubPreview.classList.remove('show');
    }

    function renderClipList() {
      const list = document.getElementById('clip-list');
      const empty = document.getElementById('clip-list-empty');
      if (!list) return;

      list.innerHTML = '';
      if (projectClips.length === 0) {
        if (empty) empty.style.display = 'block';
        return;
      }
      if (empty) empty.style.display = 'none';

      projectClips.forEach((clip, idx) => {
        const item = document.createElement('div');
        item.className = 'clip-item';
        item.setAttribute('role', 'listitem');
        item.setAttribute('aria-label', t('aria.clipSummary', { index: idx + 1, name: clip.name, start: fmtTime(clip.start), end: fmtTime(clip.end) }));
        item.setAttribute('draggable', 'true');
        item.dataset.clipIndex = idx;
        item.innerHTML = `
          <span class="clip-handle" role="button" aria-label="${t('title.dragToReorder')}" data-i18n-aria="title.dragToReorder" tabindex="0"><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/></svg></span>
          <span class="clip-name"><bdi>${escHtml(clip.name)}</bdi></span>
          <div class="clip-trim">
            <label data-i18n="label.in">${t('label.in')}</label>:
            <input type="text" class="trim-in" value="${fmtTime(clip.start)}" data-clip-index="${idx}" aria-label="${t('label.in')}" data-i18n-aria="label.in" />
            <label data-i18n="label.out">${t('label.out')}</label>:
            <input type="text" class="trim-out" value="${fmtTime(clip.end)}" data-clip-index="${idx}" aria-label="${t('label.out')}" data-i18n-aria="label.out" />
            <button class="trim-apply" data-clip-index="${idx}" aria-label="${t('title.applyTrim')}" data-i18n-aria="title.applyTrim" title="${t('title.applyTrim')}" data-i18n-title="title.applyTrim"><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg></button>
            <button class="trim-reset" data-clip-index="${idx}" aria-label="${t('title.resetTrim')}" data-i18n-aria="title.resetTrim" title="${t('title.resetTrim')}" data-i18n-title="title.resetTrim"><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 2v6h-6"/><path d="M3 12a9 9 0 0 1 15-6.7L21 8"/><path d="M3 22v-6h6"/><path d="M21 12a9 9 0 0 1-15 6.7L3 16"/></svg></button>
          </div>
          <div class="clip-actions">
            <button class="clip-btn btn-move-up" data-clip-index="${idx}" aria-label="${t('btn.moveUp')}" ${idx === 0 ? 'disabled' : ''}><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m18 15-6-6-6 6"/></svg></button>
            <button class="clip-btn btn-move-down" data-clip-index="${idx}" aria-label="${t('btn.moveDown')}" ${idx === projectClips.length - 1 ? 'disabled' : ''}><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg></button>
            <button class="clip-btn btn-split" data-clip-index="${idx}" title="${t('title.splitAtPlayhead')}" data-i18n-title="title.splitAtPlayhead" ${currentFile ? '' : 'disabled'}><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M20 4L8.12 15.88M14.47 14.48L20 20M8.12 8.12L12 12"/></svg> ${t('btn.split')}</button>
            <button class="clip-btn btn-remove" data-clip-index="${idx}" aria-label="${escHtml(t('btn.remove') + ' ' + clip.name)}">${t('btn.remove')}</button>
          </div>
        `;
        applyI18n(item);
        list.appendChild(item);
      });
    }

    function moveClip(idx, direction) {
      if (idx < 0 || idx >= projectClips.length) return;
      const target = idx + direction;
      if (target < 0 || target >= projectClips.length) return;
      pushUndo();
      const [moved] = projectClips.splice(idx, 1);
      projectClips.splice(target, 0, moved);
      if (selectedClipIndex === idx) selectedClipIndex = target;
      else if (selectedClipIndex !== null) {
        if (selectedClipIndex === target) selectedClipIndex = idx;
      }
      renderClipList();
      updateCompatibility();
    }

    function removeClip(idx) {
      pushUndo();
      projectClips.splice(idx, 1);
      if (selectedClipIndex === idx) selectedClipIndex = null;
      else if (selectedClipIndex !== null && selectedClipIndex > idx) selectedClipIndex--;
      renderClipList();
      updateCompatibility();
    }

    // ============================================================
    // DRAG & DROP REORDER — سحب وترتيب المقاطع
    // ============================================================
    let draggedClipIndex = null;

    function initDragDrop() {
      const list = document.getElementById('clip-list');
      if (!list) return;

      list.addEventListener('dragstart', (e) => {
        const item = e.target.closest('.clip-item');
        if (!item) return;
        draggedClipIndex = parseInt(item.dataset.clipIndex, 10);
        item.classList.add('is-dragging');
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', draggedClipIndex.toString());

        // Create drag ghost
        const ghost = document.createElement('div');
        ghost.id = 'drag-ghost';
        ghost.textContent = item.querySelector('.clip-name')?.textContent || t('label.clip');
        const indicator = document.getElementById('drag-indicator');
        if (indicator) {
          indicator.appendChild(ghost);
          indicator.classList.add('visible');
        }
      });

      list.addEventListener('dragend', (e) => {
        const item = e.target.closest('.clip-item');
        if (item) item.classList.remove('is-dragging');
        draggedClipIndex = null;
        const indicator = document.getElementById('drag-indicator');
        if (indicator) {
          indicator.classList.remove('visible');
          const ghost = document.getElementById('drag-ghost');
          if (ghost) ghost.remove();
        }
        // Remove drag-over from all items
        list.querySelectorAll('.clip-item').forEach(i => i.classList.remove('drag-over'));
      });

      list.addEventListener('dragover', (e) => {
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        const item = e.target.closest('.clip-item');
        if (item && item.dataset.clipIndex != draggedClipIndex) {
          list.querySelectorAll('.clip-item').forEach(i => i.classList.remove('drag-over'));
          item.classList.add('drag-over');
        }
      });

      list.addEventListener('dragleave', (e) => {
        const item = e.target.closest('.clip-item');
        if (item) item.classList.remove('drag-over');
      });

      list.addEventListener('drop', (e) => {
        e.preventDefault();
        const targetItem = e.target.closest('.clip-item');
        if (!targetItem || draggedClipIndex === null) return;

        const targetIndex = parseInt(targetItem.dataset.clipIndex, 10);
        if (targetIndex === draggedClipIndex) {
          targetItem.classList.remove('drag-over');
          return;
        }

        // Reorder the array
        pushUndo();
        const [movedClip] = projectClips.splice(draggedClipIndex, 1);
        projectClips.splice(targetIndex, 0, movedClip);

        if (selectedClipIndex === draggedClipIndex) selectedClipIndex = targetIndex;
        else if (selectedClipIndex !== null) {
          if (selectedClipIndex > draggedClipIndex && selectedClipIndex <= targetIndex) selectedClipIndex--;
          else if (selectedClipIndex < draggedClipIndex && selectedClipIndex >= targetIndex) selectedClipIndex++;
        }

        renderClipList();
        updateCompatibility();
      });
    }

    // Trim controls — parse MM:SS to seconds


    let isTimeEditing = false;

    function beginTimeEdit(span, opts) {
      if (!span || span._timeEditing) return;
      if (!currentFile || !duration) { toast(t('msg.no-video')); return; }
      span._timeEditing = true;
      isTimeEditing = true;
      span.classList.add('time-editing');
      const originalText = span.textContent;
      const input = document.createElement('input');
      input.type = 'text';
      input.className = 'time-edit-input';
      input.value = fmtTime(currentDisplayTime);
      input.setAttribute('aria-label', t('label.timeInput'));
      span.textContent = '';
      span.appendChild(input);
      if (opts && opts.suffix) {
        const suf = document.createElement('span');
        suf.className = 'time-edit-suffix';
        suf.textContent = opts.suffix();
        span.appendChild(suf);
      }

      let committed = false;
      const cleanup = () => {
        span._timeEditing = false;
        isTimeEditing = false;
        span.classList.remove('time-editing');
        if (span.contains(input)) span.removeChild(input);
        const suf = span.querySelector('.time-edit-suffix');
        if (suf) suf.remove();
      };

      const commit = async () => {
        if (committed) return;
        committed = true;
        const secs = parseTimeInput(input.value);
        if (secs === null) {
          toast(t('msg.invalid-time'));
          cleanup();
          span.textContent = originalText;
          await refreshState();
          return;
        }
        const clamped = Math.max(0, Math.min(duration, secs));
        currentDisplayTime = clamped;
        acquireSeekLock(clamped);
        cleanup();
        try {
          await seekPlayer(clamped);
        } catch (e) { /* ignore */ }
        await refreshState();
      };

      const cancel = async () => {
        if (committed) return;
        committed = true;
        cleanup();
        span.textContent = originalText;
        await refreshState();
      };

      input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') { e.preventDefault(); commit(); }
        else if (e.key === 'Escape') { e.preventDefault(); cancel(); }
      });
      input.addEventListener('blur', () => {
        // Defer to allow Enter/Escape handling to set committed first
        setTimeout(() => { if (!committed) commit(); }, 0);
      });
      // focus after DOM insertion
      requestAnimationFrame(() => { input.focus(); input.select(); });
    }

    function applyTrim(clipIndex) {
      if (clipIndex < 0 || clipIndex >= projectClips.length) return;
      const list = document.getElementById('clip-list');
      if (!list) return;
      const items = list.querySelectorAll('.clip-item');
      const item = items[clipIndex];
      if (!item) return;

      const trimIn = item.querySelector('.trim-in');
      const trimOut = item.querySelector('.trim-out');
      if (!trimIn || !trimOut) return;

      const startSec = parseTimeToSeconds(trimIn.value);
      const endSec = parseTimeToSeconds(trimOut.value);

      if (endSec <= startSec) {
        toast(t('msg.out-before-in'));
        return;
      }

      pushUndo();
      projectClips[clipIndex].start = startSec;
      projectClips[clipIndex].end = endSec;
      renderClipList();
      toast(t('msg.trim-applied'));
    }

    function resetTrim(clipIndex) {
      if (clipIndex < 0 || clipIndex >= projectClips.length) return;
      // Reset to full duration (0 to duration) — we'll set end to current duration
      pushUndo();
      projectClips[clipIndex].start = 0;
      projectClips[clipIndex].end = duration || 0;
      renderClipList();
      toast(t('msg.trim-reset'));
    }

    // Trim event delegation
    on('clip-list', 'click', (e) => {
      // Trim apply button
      const applyBtn = e.target.closest('.trim-apply');
      if (applyBtn) {
        const idx = parseInt(applyBtn.dataset.clipIndex, 10);
        applyTrim(idx);
        return;
      }

      // Trim reset button
      const resetBtn = e.target.closest('.trim-reset');
      if (resetBtn) {
        const idx = parseInt(resetBtn.dataset.clipIndex, 10);
        resetTrim(idx);
        return;
      }

      // Trim input Enter key
      const trimInput = e.target.closest('.trim-in, .trim-out');
      if (trimInput && e.key === 'Enter') {
        const idx = parseInt(trimInput.dataset.clipIndex, 10);
        applyTrim(idx);
      }
    });

    on('clip-list', 'keydown', (e) => {
      if (e.target.matches('.trim-in, .trim-out') && e.key === 'Enter') {
        const idx = parseInt(e.target.dataset.clipIndex, 10);
        applyTrim(idx);
      }
    });

    // ============================================================
    // SPLIT CLIP — تقسيم المقطع عند موضع التشغيل الحالي
    // ============================================================
    let selectedClipIndex = null;

    function selectClip(idx) {
      if (idx < 0 || idx >= projectClips.length) return;
      selectedClipIndex = idx;
      // Update UI selection
      document.querySelectorAll('.clip-item').forEach((item, i) => {
        if (i === idx) {
          item.classList.add('is-selected');
        } else {
          item.classList.remove('is-selected');
        }
      });
      // Enable/disable split button based on selection and loaded file
      const splitBtns = document.querySelectorAll('.btn-split');
      splitBtns.forEach(btn => {
        const btnIdx = parseInt(btn.dataset.clipIndex, 10);
        btn.disabled = btnIdx !== idx || !currentFile;
      });
    }

    async function splitClip(clipIndex) {
      if (clipIndex < 0 || clipIndex >= projectClips.length) return;
      if (!currentFile || !duration) return;
      if (seekLockActive) {
        await waitForSeekLockRelease();
      }

      const clip = projectClips[clipIndex];
      const currentTime = currentDisplayTime;

      // Can only split if playhead is within the clip's range
      if (currentTime <= clip.start || currentTime >= clip.end) {
        toast(t('msg.playhead-outside-clip'));
        return;
      }

      // Create two new clips: [start, currentTime] and [currentTime, end]
      const firstClip = {
        path: clip.path,
        name: clip.name,
        start: clip.start,
        end: currentTime,
      };
      const secondClip = {
        path: clip.path,
        name: clip.name,
        start: currentTime,
        end: clip.end,
      };

      // Replace the original clip with the two new clips
      pushUndo();
      projectClips.splice(clipIndex, 1, firstClip, secondClip);

      renderClipList();
      updateCompatibility();
      toast(t('msg.clip-split'));
    }

    // Event delegation for clip list (split / remove / select)
    on('clip-list', 'click', (e) => {
      const moveUpBtn = e.target.closest('.btn-move-up');
      if (moveUpBtn) {
        const idx = parseInt(moveUpBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) moveClip(idx, -1);
        return;
      }
      const moveDownBtn = e.target.closest('.btn-move-down');
      if (moveDownBtn) {
        const idx = parseInt(moveDownBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) moveClip(idx, 1);
        return;
      }
      const removeBtn = e.target.closest('.btn-remove');
      if (removeBtn) {
        const idx = parseInt(removeBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) removeClip(idx);
        return;
      }

      const splitBtn = e.target.closest('.btn-split');
      if (splitBtn) {
        const idx = parseInt(splitBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) {
          selectClip(idx);
          splitClip(idx);
        }
        return;
      }

      // Click on clip item to select it (not on buttons/inputs)
      const clipItem = e.target.closest('.clip-item');
      if (clipItem && !e.target.closest('button') && !e.target.closest('input')) {
        const idx = parseInt(clipItem.dataset.clipIndex, 10);
        if (!isNaN(idx)) selectClip(idx);
      }
    });

    async function updateCompatibility() {
      if (projectClips.length === 0) {
        const badge = document.getElementById('compatibility-badge');
        if (badge) badge.style.display = 'none';
        return;
      }
      try {
        const paths = projectClips.map(c => c.path);
        const info = await invoke('project_compatibility', { clipPaths: paths });
        const badge = document.getElementById('compatibility-badge');
        const text = document.getElementById('compat-badge-text');
        const reason = document.getElementById('compat-badge-reason');
        if (badge && text) {
          badge.style.display = 'block';
          badge.className = info.lossless_possible ? 'compat-good' : 'compat-bad';
          text.textContent = t(info.lossless_possible ? 'compat.lossless' : 'compat.reencode');
          if (reason) reason.textContent = info.reasons.join('; ') || info.alternative;
        }
      } catch (e) {
        // Ignore compatibility errors
      }
    }

    async function saveProject() {
      const btn = document.getElementById('btn-save-project');
      setButtonLoading(btn, true);
      try {
        const path = await invoke('save_project_dialog');
        if (!path) return; // user cancelled the dialog
        const edl = buildEdl({
          clips: toImportClips(projectClips, { preserveSegments: true }),
          mode: 'stream-copy',
          preset: 'fast',
          destination: path,
        });
        // NOTE: preserveSegments:true is effectively a no-op on the current
        // round-trip — loadProject flattens splitSegments into individual
        // project clips and never restores .segments records, so save emits
        // one [start,end] segment per clip. To preserve multi-segment
        // grouping across save/load, restore .segments on load instead of
        // flattening (TODO: data-model change; do not destabilize save/load).
        // Full-fidelity project file: the EDL alone cannot carry the UI
        // state (delete ranges, A/V sync, merge list, split segments,
        // export prefs), which the old format silently dropped on save.
        const projectFile = {
          format: 'frameforge-project',
          version: 2,
          edl: edl,
          ui: {
            deleteRanges: deleteRanges.map(r => ({ start: r.start, end: r.end })),
            syncFile: currentFile,
            sync: {
              global: audioDelaySeconds,
              ranges: syncRanges.map(r => ({ start: r.start, end: r.end, offset: r.offset })),
            },
            mergeClips: mergeClips.map(c => ({ path: c.path, name: c.name, duration: c.duration || 0 })),
            splitSegments: splitSegments.map(sp => ({ start: sp.start, end: sp.end, name: sp.name })),
            previewEdited: previewEdited,
            encoderPref: document.getElementById('export-encoder')?.value || null,
            qualityPreset: document.getElementById('export-preset')?.value || null,
          },
        };
        const edlJson = JSON.stringify(projectFile, null, 2);
        await invoke('project_save', { edlJson: edlJson, path });
        toast(t('msg.save-complete'));
      } catch (e) {
        toast(t('msg.save-failed', { error: e }));
      } finally {
        setButtonLoading(btn, false);
      }
    }

    async function loadProject() {
      const btn = document.getElementById('btn-load-project');
      setButtonLoading(btn, true);
      try {
        const path = await invoke('load_project_dialog');
        if (!path) return; // user cancelled the dialog
        const edlJson = await invoke('project_load', { path });
        const parsed = JSON.parse(edlJson);
        // v2 files wrap the EDL with UI state; bare EDLs are legacy v1.
        const edl = parsed.edl || parsed;
        const ui = parsed.ui || {};
        projectClips = [];
        for (const c of (edl.clips || [])) {
          const name = c.path.split('/').pop() || c.path.split('\\').pop();
          const segs = (c.segments && c.segments.length) ? c.segments : [{ start: 0, end: 0 }];
          for (const sg of segs) {
            projectClips.push({ path: c.path, name, start: sg.start ?? 0, end: sg.end ?? 0 });
          }
        }
        renderClipList();
        // Restore UI state saved with the project (delete ranges, sync,
        // merge list, split segments, export prefs).
        if (Array.isArray(ui.deleteRanges)) {
          deleteRanges = ui.deleteRanges
            .filter(r => r && Number.isFinite(r.start) && Number.isFinite(r.end) && r.end > r.start)
            .map(r => ({ start: r.start, end: r.end }));
          renderDeleteRanges();
        }
        if (ui.sync && Number.isFinite(ui.sync.global)) {
          audioDelaySeconds = clampDelay(ui.sync.global || 0);
          syncRanges = (ui.sync.ranges || [])
            .filter(r => r && Number.isFinite(r.start) && Number.isFinite(r.end) && Number.isFinite(r.offset) && r.end > r.start)
            .map(r => ({ start: r.start, end: r.end, offset: clampDelay(r.offset) }))
            .sort((a, b) => a.start - b.start);
          updateAvsyncLabel();
          renderSyncRanges();
          if (ui.syncFile && ui.syncFile === currentFile) {
            await applyEffectiveDelay(mpvTime, true);
          }
          if (ui.syncFile) {
            try {
              await invoke('audio_sync_set', {
                path: ui.syncFile,
                global: audioDelaySeconds,
                ranges: syncRanges,
              });
            } catch (e) { /* file unavailable on this machine — UI state still restored */ }
          }
        }
        if (Array.isArray(ui.mergeClips)) {
          mergeClips = ui.mergeClips
            .filter(c => c && typeof c.path === 'string')
            .map(c => ({ path: c.path, name: c.name || c.path.split('/').pop() || c.path, duration: c.duration || 0 }));
          renderMergeList();
        }
        if (Array.isArray(ui.splitSegments)) {
          splitSegments = ui.splitSegments
            .filter(sp => sp && Number.isFinite(sp.start) && Number.isFinite(sp.end))
            .map(sp => ({ start: sp.start, end: sp.end, name: sanitizeSegmentName(sp.name || '') }));
          renderSplitList();
        }
        if (typeof ui.previewEdited === 'boolean' && ui.previewEdited !== previewEdited) {
          previewEdited = ui.previewEdited;
          const btn = document.getElementById('btn-preview-edit');
          if (btn) {
            btn.classList.toggle('active', previewEdited);
            btn.setAttribute('aria-pressed', String(previewEdited));
          }
        }
        if (ui.encoderPref) {
          const sel = document.getElementById('export-encoder');
          if (sel) sel.value = ui.encoderPref;
        }
        if (ui.qualityPreset) {
          const sel = document.getElementById('export-preset');
          if (sel) sel.value = ui.qualityPreset;
        }
        await updateCompatibility();
        toast(t('msg.load-complete'));
      } catch (e) {
        toast(t('msg.load-failed', { error: e }));
      } finally {
        setButtonLoading(btn, false);
      }
    }

    // ---- Export progress / cancellation helpers ----

    function setExportBusy(busy, owner) {
      exportInProgress = busy;
      exportOwner = busy ? (owner || exportOwner || 'main') : null;
      const prog = document.getElementById('export-progress');
      const cancelBtn = document.getElementById('export-cancel-btn');
      if (prog) prog.style.display = busy ? 'block' : 'none';
      if (cancelBtn) cancelBtn.style.display = busy ? 'inline' : 'none';
      if (prog) prog.value = 0;
      if (prog) prog.removeAttribute('aria-valuenow');
      // Centralised export state machine: every export entry point is
      // disabled while an export is in flight and re-enabled on completion,
      // so a second concurrent export can never be started (which the backend
      // guard would otherwise reject with a confusing error).
      const exportEntryButtons = [
        'btn-export-with-sync', 'btn-export-deleted', 'btn-merge-export',
        'btn-split-export', 'btn-ad-export', 'btn-convert-add', 'btn-convert-all',
        'btn-convert-folder',
      ];
      exportEntryButtons.forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.disabled = busy;
      });
      document.querySelectorAll('.convert-convert-item').forEach((b) => { b.disabled = busy; });
      // Remove button is also blocked while exporting (already guarded, but
      // reflect the state visually).
      document.querySelectorAll('.convert-remove').forEach((b) => { b.disabled = busy; });
    }

    function startExportPoll() {
      stopExportPoll();
      exportProgressTimer = setInterval(pollExportProgress, 200);
      pollExportProgress();
    }

    function stopExportPoll() {
      if (exportProgressTimer) {
        clearInterval(exportProgressTimer);
        exportProgressTimer = null;
      }
    }

    // Encoder actually used by the last export (hardware prefs can fall back to
    // software), or null when unavailable.
    async function exportEncoderLabel() {
      try {
        const info = await invoke('project_export_encoder');
        return info || null;
      } catch (e) {
        return null;
      }
    }

    async function pollExportProgress() {
      if (!exportInProgress) return;
      try {
        const p = await invoke('project_export_progress');
        const prog = document.getElementById('export-progress');
        if (prog) {
          prog.value = Math.max(0, Math.min(1, p)) * 100;
          prog.setAttribute('aria-valuenow', Math.round(prog.value));
        }
        if (convertingConvertIndex !== null) {
          const item = convertList?.children[convertingConvertIndex];
           if (item) {
             const bar = item.querySelector('.convert-item-progress');
             if (bar) {
               bar.value = Math.max(0, Math.min(1, p)) * 100;
             }
             const pct = item.querySelector('.convert-pct');
             if (pct) pct.textContent = Math.round(Math.max(0, Math.min(1, p)) * 100) + '%';
             const eta = item.querySelector('.convert-eta');
             if (eta && p > 0.01 && p < 1) {
               const elapsed = Date.now() - convertStartMs;
               const remainingMs = elapsed * (1 - p) / p;
               const sec = Math.round(remainingMs / 1000);
               eta.textContent = sec > 0 ? ('~' + sec + 's') : '';
             } else if (eta && p >= 1) {
               eta.textContent = '';
             }
           }
        }
      } catch (e) {
        // Progress polling failure is non-fatal; the export owner reports errors.
      }
    }

    // Resolve the export destination: a non-empty typed path in the
    // destination field wins; otherwise fall back to the native save
    // dialog. Returns null when the user cancels the dialog.
    async function resolveExportDest() {
      const typed = document.getElementById('export-dest')?.value?.trim();
      if (typed) return typed;
      let dest = null;
      try { dest = await invoke('save_file_dialog'); }
      catch (e) { reportInvokeError('save_file_dialog', e); return null; }
      if (dest) {
        const destInput = document.getElementById('export-dest');
        if (destInput) destInput.value = dest;
      }
      return dest;
    }

    // Export with the audio-sync plan baked into the file (global + ranges).
    async function runExportWithSync(dest) {
      if (exportInProgress) { toast(t('msg.export-busy')); return; }
      if (!currentFile) { toast(t('msg.no-video')); return; }
      const encoder = document.getElementById('export-encoder').value || 'x264';
      const preset = document.getElementById('export-preset').value || 'fast';

      setExportBusy(true, 'main');
      startExportPoll();

      try {
        const edl = buildEdl({
          clips: toImportClips(projectClips),
          mode: 'reencode',
          preset: preset,
          destination: dest,
        });
        const edlJson = JSON.stringify(edl);

        await invoke('project_export_with_sync', {
          edlJson: edlJson,
          outputPath: dest,
          encoderPref: encoder,
          qualityPreset: preset,
          syncGlobal: document.getElementById('export-sync-apply-global')?.checked ? audioDelaySeconds : 0,
          applyGlobalToExport: document.getElementById('export-sync-apply-global')?.checked,
          syncRanges: syncRanges.map(r => ({ start: r.start, end: r.end, offset: r.offset })),
        });

        stopExportPoll();
        const prog = document.getElementById('export-progress');
        if (prog) { prog.value = 100; prog.setAttribute('aria-valuenow', 100); }
        const name = document.getElementById('export-dest').value || dest;
        const enc = await exportEncoderLabel();
        toast(t('msg.export-complete', { name }) + (enc ? ' \u2022 ' + enc : ''));
      } catch (e) {
        stopExportPoll();
        toast(t('msg.export-failed', { error: e }) + ' — ' + t('msg.export-retry'));
      } finally {
        setExportBusy(false);
      }
    }

    async function doExportWithSync() {
      if (exportInProgress) { toast(t('msg.export-busy')); return; }
      if (!currentFile) { toast(t('msg.no-video')); return; }
      const dest = await resolveExportDest();
      if (!dest) return;
      await runExportWithSync(dest);
    }

    async function init() {
      // Locale
      let localeInfo;
      try { localeInfo = await invoke('locale_get'); } catch (e) { localeInfo = { current: localStorage.getItem('ff-locale') || 'en' }; }
      currentLocale = localeInfo.current;
      applyLanguage();

      // Theme
      let themeInfo;
      try { themeInfo = await invoke('theme_get'); } catch (e) { themeInfo = { current: localStorage.getItem('ff-theme') || 'dark' }; }
      currentTheme = themeInfo.current;
      applyTheme();

      // Detect Wayland session and show hint only when relevant
      try {
        const isWayland = await invoke('player_is_wayland');
        const hint = document.getElementById('wayland-hint');
        if (hint) hint.style.display = isWayland ? 'block' : 'none';
      } catch (e) { /* player_is_wayland unavailable — leave hint hidden */ }

      const elsLocaleBtn = document.getElementById('btn-locale');
      const elsLocaleDropdown = document.getElementById('locale-dropdown');
      const elsThemeBtn = document.getElementById('btn-theme');
      const elsDigits = document.getElementById('btn-digits');
      const elsOpen = document.getElementById('btn-open');
      const elsPlay = document.getElementById('btn-play-pause');
      const elsScrubPrev = document.getElementById('btn-scrub-prev');
      const elsScrubNext = document.getElementById('btn-scrub-next');
      const elsSpeed = document.getElementById('speed-select');
      const elsVolume = document.getElementById('volume-bar');
      const elsSubSelect = document.getElementById('subtitle-select');
      const elsSubVisible = document.getElementById('subtitle-visible');
      const elsSubDelay = document.getElementById('subtitle-delay');
      const elsAvEarlier = document.getElementById('btn-audio-earlier');
      const elsAvLater = document.getElementById('btn-audio-later');
      const elsAvReset = document.getElementById('btn-avsync-reset');
      const elsAvInput = document.getElementById('avsync-input');
      const elsExportWithSync = document.getElementById('btn-export-with-sync');
      const elsSyncAdd = document.getElementById('btn-sync-add-range');
      const elsMute = document.getElementById('btn-mute');
      const elsTimeDisplayEdit = document.getElementById('time-display');
      const elsVideoTimeContainer = document.getElementById('video-time');
      const elsVideoCurrentTimeEdit = document.getElementById('video-current-time');
      const elsTimelineBar = document.getElementById('timeline-bar');
      const elsTimelineHoverTooltip = document.getElementById('timeline-hover-tooltip');
      const elsTimelineHoverLine = document.getElementById('timeline-hover-line');
      const elsTimelineRoot = document.getElementById('timeline');
      const elsExportCancel = document.getElementById('export-cancel-btn');
      const elsFullscreen = document.getElementById('btn-fullscreen');
      const elsDiagnosticsBtn = document.getElementById('btn-diagnostics');
      const elsPlayOverlay = document.getElementById('play-overlay');
      const elsVideoProgress = document.getElementById('video-progress-bar');
      // Shared across section functions below (handlers run after init
      // completes, by which time every section has assigned these).
      let refreshSubtitleTracks, applyMuted, syncVolumeFill;
      let moveTimelineHover, hideTimelineHover;
      let showCursor, hideCursor, mouseHideTimer, dragActive;
      let statePollTimer, propertyUnlisten;

      async function initLocaleDropdown() {
      // Locale dropdown
      const localeItems = Array.from(elsLocaleDropdown.querySelectorAll('.dropdown-item'));
      localeItems.forEach(it => it.setAttribute('tabindex', '-1'));

      function openLocaleDropdown(focusIndex = 0) {
        if (elsLocaleDropdown.classList.contains('show')) return;
        elsLocaleDropdown.classList.add('show');
        // The video is a native X11 child window painted above the WebView:
        // hide it so the menu is not drawn behind the video.
        invoke('player_set_child_window_visible', { visible: false }).catch(e => reportInvokeError('player_set_child_window_visible', e));
        placeDropdown(elsLocaleBtn, elsLocaleDropdown);
        const idx = Math.max(0, Math.min(focusIndex, localeItems.length - 1));
        requestAnimationFrame(() => localeItems[idx]?.focus());
      }
      function closeLocaleDropdown(returnFocus = true) {
        elsLocaleDropdown.classList.remove('show');
        invoke('player_set_child_window_visible', { visible: true }).catch(e => reportInvokeError('player_set_child_window_visible', e));
        if (returnFocus) elsLocaleBtn.focus();
      }

      elsLocaleBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        if (elsLocaleDropdown.classList.contains('show')) closeLocaleDropdown(false);
        else openLocaleDropdown(0);
      });
      elsLocaleBtn.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          openLocaleDropdown(0);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          openLocaleDropdown(localeItems.length - 1);
        }
      });

      async function selectLocale(item) {
        const loc = item.getAttribute('data-locale');
        try {
          const info = await invoke('locale_set', { locale: loc });
          currentLocale = info.current;
          applyLanguage();
          closeLocaleDropdown(true);
          toast(t('msg.localeChanged', { name: loc }));
        } catch (e) { toast(t('msg.unsupported-locale')); }
      }

      localeItems.forEach((item, idx) => {
        item.addEventListener('click', () => selectLocale(item));
        item.addEventListener('keydown', (e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            localeItems[(idx + 1) % localeItems.length].focus();
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            localeItems[(idx - 1 + localeItems.length) % localeItems.length].focus();
          } else if (e.key === 'Home') {
            e.preventDefault();
            localeItems[0].focus();
          } else if (e.key === 'End') {
            e.preventDefault();
            localeItems[localeItems.length - 1].focus();
          } else if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            selectLocale(item);
          } else if (e.key === 'Escape') {
            e.preventDefault();
            closeLocaleDropdown(true);
          } else if (e.key === 'Tab') {
            closeLocaleDropdown(false);
          }
        });
      });

      document.addEventListener('click', (e) => {
        if (!elsLocaleBtn.contains(e.target) && !elsLocaleDropdown.contains(e.target)) {
          closeLocaleDropdown(false);
        }
      });
      document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && elsLocaleDropdown.classList.contains('show')) {
          closeLocaleDropdown(true);
        }
      });
      // Never leave the video hidden if the menu is open and focus is lost.
      window.addEventListener('blur', () => {
        if (elsLocaleDropdown.classList.contains('show')) closeLocaleDropdown(false);
      });

      }
      async function initThemeToggle() {
      // Theme toggle
      elsThemeBtn.addEventListener('click', async () => {
        const order = ['system', 'light', 'dark'];
        const idx = order.indexOf(currentTheme);
        const next = order[(idx + 1) % order.length];
        try {
          const info = await invoke('theme_set', { theme: next });
          currentTheme = info.current;
          applyTheme();
        } catch (e) { setStatus(t('msg.themeError', { error: e })); }
      });

      }
      async function initArabicDigitsToggle() {
      // Arabic-Indic digits toggle
      if (elsDigits) {
        elsDigits.addEventListener('click', () => {
          useArabicDigits = !useArabicDigits;
          elsDigits.textContent = useArabicDigits ? '١٢٣' : '123';
          refreshState();
          renderClipList();
          renderDeleteRanges();
        });
      }

      }
      async function initOpenFile() {
      // Open file
      async function openVideoPath(path) {
        if (!path) return;
        currentFile = path;
        setStatus(t('status.loading'));
        try {
            // Size the mpv child window to #video-surface BEFORE load so mpv
            // draws into a correctly-sized window (avoids audio-only / black video).
            await syncChildWindowGeometry();
            const clipListEl = document.getElementById('clip-list');
            if (clipListEl) showSkeleton(clipListEl, 1);
            await invoke('player_load', { src: path });
            // Re-apply geometry after load (mpv may have reset sizing)
            await syncChildWindowGeometry();
            // Small delay then ensure no fullscreen and re-apply geometry once mpv is ready
            setTimeout(async () => {
                try { await invoke('player_set_fullscreen', { fullscreen: false }); } catch (err) { reportInvokeError('player_set_fullscreen', err); }
                // The window left fullscreen: drop the layout class too, or
                // the timeline/panel stay hidden in a windowed frame.
                document.getElementById('app')?.classList.remove('is-fullscreen');
                await syncChildWindowGeometry();
            }, 1000);
const elsPlaceholder = document.getElementById('placeholder');
            if (elsPlaceholder) elsPlaceholder.style.display = 'none';
            const elsPlay = document.getElementById('btn-play-pause');
            const elsSpeed = document.getElementById('speed-select');
            const elsVolume = document.getElementById('volume-bar');
            const elsFullscreen = document.getElementById('btn-fullscreen');
            const elsMuteBtn = document.getElementById('btn-mute');
            const elsScrubPrevBtn = document.getElementById('btn-scrub-prev');
            const elsScrubNextBtn = document.getElementById('btn-scrub-next');
            if (elsPlay) elsPlay.disabled = false;
            if (elsSpeed) elsSpeed.disabled = false;
            if (elsVolume) elsVolume.disabled = false;
            if (elsMuteBtn) elsMuteBtn.disabled = false;
            if (elsScrubPrevBtn) elsScrubPrevBtn.disabled = false;
            if (elsScrubNextBtn) elsScrubNextBtn.disabled = false;
            if (elsFullscreen) elsFullscreen.disabled = false;
            const elsAvEarlier = document.getElementById('btn-audio-earlier');
            const elsAvLater = document.getElementById('btn-audio-later');
            const elsAvReset = document.getElementById('btn-avsync-reset');
            const elsAvInput = document.getElementById('avsync-input');
            if (elsAvEarlier) elsAvEarlier.disabled = false;
            if (elsAvLater) elsAvLater.disabled = false;
            if (elsAvReset) elsAvReset.disabled = false;
            if (elsAvInput) elsAvInput.disabled = false;
            if (elsSubSelect) elsSubSelect.disabled = false;
            if (elsSubVisible) elsSubVisible.disabled = false;
            if (elsSubDelay) elsSubDelay.disabled = false;
            const btnSubLoad = document.getElementById('btn-subtitle-load');
            if (btnSubLoad) btnSubLoad.disabled = false;
            const btnSubDelay = document.getElementById('btn-subtitle-delay');
            if (btnSubDelay) btnSubDelay.disabled = false;
            if (typeof refreshSubtitleTracks === 'function') refreshSubtitleTracks();
            const elsExportWithSync = document.getElementById('btn-export-with-sync');
            if (elsExportWithSync) elsExportWithSync.disabled = false;

            const error = await invoke('player_get_last_error');
            if (error) {
              setStatus(t('msg.load-failed', { error }));
              toast(t('msg.load-failed', { error }));
            } else {
              setStatus(t('msg.loaded', { name: path.split('/').pop() }));
              toast(t('msg.loaded', { name: path.split('/').pop() }));
              await refreshState();
              // Layout is settled now; size the child window to #video-surface.
              scheduleSync();
              const elsDiagnosticsBtn = document.getElementById('btn-diagnostics');
              if (elsDiagnosticsBtn) elsDiagnosticsBtn.disabled = false;

              const name = path.split('/').pop() || path.split('\\').pop();
               projectClips.push({ path, name, start: 0, end: duration || 0 });
               deleteRanges.length = 0;
               renderDeleteRanges();
               renderClipList();
               await updateCompatibility();
                // Restore this file's saved A/V sync state (if any).
                 await loadAudioDelayForFile();
             }
          } catch (err) {
            setStatus(t('msg.load-failed', { error: err }));
            toast(t('msg.load-failed', { error: err }));
          }
      }

      function resetProjectState() {
        projectClips = [];
        deleteRanges = [];
        syncRanges = [];
        mergeClips = [];
        renderClipList();
        renderDeleteRanges();
        renderSyncRanges();
        renderMergeList();
        setStatus(t('status.idle'));
      }

      elsOpen.addEventListener('click', async () => {
        try {
          const path = await invoke('open_file_dialog');
          await openVideoPath(path);
        } catch (e) { setStatus(t('msg.dialog-error', { error: e })); }
      });
      // Desktop-entry launches (--open-file / positional path / --new-project):
      // consume the launch arguments parsed in Rust, exactly once.
      try {
        const pending = await invoke('cli_take_pending');
        if (pending && pending.openPath) await openVideoPath(pending.openPath);
        else if (pending && pending.newProject) resetProjectState();
      } catch (e) { reportInvokeError('cli_take_pending', e); }

      }
      async function initPlayPause() {
      // Play / pause
      elsPlay.addEventListener('click', async () => {
        try { await invoke('player_play_pause'); await refreshState(); }
        catch (e) { reportInvokeError('player_play_pause', e); }
      });

      }
      async function initScrubPrev() {
      // Scrub previous frame (precision frame-accurate)
      elsScrubPrev.addEventListener('click', async () => {
        if (!currentFile) return;
        try {
          const result = await invoke('player_scrub_prev_frame', { path: currentFile, seconds: currentDisplayTime });
          if (result && result.data_url) {
            const elsScrubPreviewImg = document.getElementById('scrub-preview-img');
            const elsScrubPreview = document.getElementById('scrub-preview');
            if (elsScrubPreviewImg) elsScrubPreviewImg.src = result.data_url;
            if (elsScrubPreview) elsScrubPreview.style.display = 'flex';
            if (result.pts_seconds) {
              currentDisplayTime = result.pts_seconds;
              const elsTime = document.getElementById('time-display');
              if (elsTime) elsTime.textContent = `${fmtTime(currentDisplayTime)} / ${fmtTime(duration)}`;
            }
          }
          await refreshState();
        } catch (e) { toast(t('msg.scrub-prev-failed', { error: e })); }
      });

      }
      async function initScrubNext() {
      // Scrub next frame (precision frame-accurate)
      elsScrubNext.addEventListener('click', async () => {
        if (!currentFile) return;
        try {
          const result = await invoke('player_scrub_next_frame', { path: currentFile, seconds: currentDisplayTime });
          if (result && result.data_url) {
            const elsScrubPreviewImg = document.getElementById('scrub-preview-img');
            const elsScrubPreview = document.getElementById('scrub-preview');
            if (elsScrubPreviewImg) elsScrubPreviewImg.src = result.data_url;
            if (elsScrubPreview) elsScrubPreview.style.display = 'flex';
            if (result.pts_seconds) {
              currentDisplayTime = result.pts_seconds;
              const elsTime = document.getElementById('time-display');
              if (elsTime) elsTime.textContent = `${fmtTime(currentDisplayTime)} / ${fmtTime(duration)}`;
            }
          }
          await refreshState();
        } catch (e) { toast(t('msg.scrub-next-failed', { error: e })); }
      });

      }
      async function initSpeed() {
      // Speed
      elsSpeed.addEventListener('change', async (e) => {
        try { await invoke('player_set_speed', { rate: parseFloat(e.target.value) }); }
        catch (err) { reportInvokeError('player_set_speed', err); }
      });

      }
      async function initVolume() {
      // Volume

      // Filled part of the volume slider: the stored level, or 0% while muted.
      syncVolumeFill = function syncVolumeFill() {
        if (!elsVolume) return;
        const level = Math.round((parseFloat(elsVolume.value) || 0) * 100);
        elsVolume.style.setProperty('--vol-pct', `${isMuted ? 0 : level}%`);
        elsVolume.setAttribute('aria-valuetext', isMuted ? t('btn.muted') : `${level}%`);
      }
      syncVolumeFill();

      elsVolume.addEventListener('input', async (e) => {
        // Adjusting the volume while muted brings the sound back. Await the
        // unmute so it cannot race the volume change that follows.
        if (isMuted) await applyMuted(false);
        try { await invoke('player_set_volume', { volume: parseFloat(e.target.value) }); }
        catch (err) { reportInvokeError('player_set_volume', err); }
        syncVolumeFill();
      });

      }
      async function initSubtitles() {
      // Subtitles: track select / visibility / delay / external load.
      refreshSubtitleTracks = async function refreshSubtitleTracks() {
        if (!elsSubSelect) return;
        try {
          const tracks = await invoke('player_get_tracks');
          const subs = (tracks || []).filter(tr => tr.kind === 'subtitle');
          elsSubSelect.innerHTML = '';
          const off = document.createElement('option');
          off.value = '';
          off.textContent = t('label.subtitlesOff');
          elsSubSelect.appendChild(off);
          let selectedVal = '';
          for (const tr of subs) {
            const opt = document.createElement('option');
            opt.value = String(tr.index);
            opt.textContent = tr.title || tr.lang || ('#' + tr.index);
            elsSubSelect.appendChild(opt);
            if (tr.selected) selectedVal = String(tr.index);
          }
          elsSubSelect.value = selectedVal;
        } catch (e) { reportInvokeError('player_get_tracks', e); }
      }
      elsSubSelect?.addEventListener('change', async () => {
        try {
          if (elsSubSelect.value === '') await invoke('player_disable_subtitles');
          else await invoke('player_select_subtitle_track', { index: parseInt(elsSubSelect.value, 10) });
        } catch (e) { reportInvokeError('subtitle track select', e); }
      });
      elsSubVisible?.addEventListener('change', async () => {
        try { await invoke('player_set_subtitle_visibility', { visible: elsSubVisible.checked }); }
        catch (e) { reportInvokeError('player_set_subtitle_visibility', e); }
      });
      document.getElementById('btn-subtitle-delay')?.addEventListener('click', async () => {
        const v = parseFloat(elsSubDelay?.value);
        if (!Number.isFinite(v)) { toast(t('msg.invalid-range')); return; }
        try { await invoke('player_set_subtitle_delay', { seconds: v }); }
        catch (e) { reportInvokeError('player_set_subtitle_delay', e); }
      });
      document.getElementById('btn-subtitle-load')?.addEventListener('click', async () => {
        try {
          const path = await invoke('open_subtitle_dialog');
          if (!path) return;
          await invoke('player_load_subtitle', { path });
          await refreshSubtitleTracks();
        } catch (e) { reportInvokeError('player_load_subtitle', e); }
      });

      }
      async function initAvSyncPanel() {
      // A/V sync (audio-delay, playback only). Effect-labelled: "earlier" and
      // "later" describe what the user hears, not the sign of the value.
      if (elsAvEarlier) elsAvEarlier.addEventListener('click', (e) => nudgeAudioDelay(-1, e.shiftKey));
      if (elsAvLater) elsAvLater.addEventListener('click', (e) => nudgeAudioDelay(1, e.shiftKey));
      if (elsAvReset) elsAvReset.addEventListener('click', async () => {
        audioDelaySeconds = 0;
        syncRanges = [];
        lastAppliedDelay = null;
        updateAvsyncLabel();
        renderSyncRanges();
        if (currentFile) await persistSync();
        await applyEffectiveDelay(mpvTime, true);
      });
      if (elsAvInput) elsAvInput.addEventListener('change', () => {
        const ms = parseFloat(elsAvInput.value);
        if (Number.isFinite(ms)) applyGlobal(ms / 1000);
        else updateAvsyncLabel();
      });
      if (elsExportWithSync) elsExportWithSync.addEventListener('click', () => {
        doExportWithSync();
      });
      if (elsSyncAdd) elsSyncAdd.addEventListener('click', () => addSyncRange());

      }
      async function initMuteToggle() {
      // Mute toggle. updateMuteUI() reflects isMuted into the button/row;
      // applyMuted() is the awaitable IPC path shared by the mute button
      // and the volume slider (unmuting on volume input must complete
      // before the volume change, not race it via a synthetic click).
      function updateMuteUI() {
        elsMute.innerHTML = isMuted
          ? '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11 5L6 9H2v6h4l5 4V5z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/></svg>'
          : '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11 5L6 9H2v6h4l5 4V5z"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/></svg>';
        elsMute.setAttribute('aria-label', isMuted ? t('btn.unmute') : t('btn.mute'));
        const elsVolumeRow = document.getElementById('volume-row');
        if (elsVolumeRow) elsVolumeRow.classList.toggle('is-muted', isMuted);
        syncVolumeFill();
      }
      applyMuted = async function applyMuted(muted) {
        const previous = isMuted;
        isMuted = muted;
        try {
          await invoke('player_set_muted', { muted: isMuted });
          updateMuteUI();
        } catch (e) {
          // Keep UI state in sync with the player on failure.
          isMuted = previous;
          reportInvokeError('player_set_muted', e);
        }
      }
      elsMute.addEventListener('click', () => { applyMuted(!isMuted); });

      }
      async function initTimeEdit() {
      // Double-click time to edit
      if (elsTimeDisplayEdit) {
        elsTimeDisplayEdit.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          beginTimeEdit(elsTimeDisplayEdit, { suffix: () => ` / ${fmtTime(duration)}` });
        });
      }
      const elsTimeLabel = document.querySelector('label[for="time-display"]');
      if (elsTimeLabel) {
        elsTimeLabel.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          const span = document.getElementById('time-display');
          if (span) beginTimeEdit(span, { suffix: () => ` / ${fmtTime(duration)}` });
        });
      }
      if (elsVideoTimeContainer) {
        elsVideoTimeContainer.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          const span = document.getElementById('video-current-time');
          if (span) beginTimeEdit(span, null);
        });
      }
      if (elsVideoCurrentTimeEdit) {
        elsVideoCurrentTimeEdit.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          beginTimeEdit(elsVideoCurrentTimeEdit, null);
        });
      }
      }
      async function initTimelineClick() {
      // Timeline bar click
      elsTimelineBar.addEventListener('click', async (e) => {
        if (aroundCutRunning) { aroundCutCancel = true; invoke('player_clear_window').catch(e => reportInvokeError('player_clear_window', e)); }
        if (!duration) return;
        const rect = elsTimelineBar.getBoundingClientRect();
        const dir = document.documentElement.dir;
        let pct;
        if (dir === 'rtl') {
          pct = (rect.right - e.clientX) / rect.width;
        } else {
          pct = (e.clientX - rect.left) / rect.width;
        }
        pct = Math.max(0, Math.min(1, pct));
        const t = pct * duration;
        currentDisplayTime = t;
        const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
         acquireSeekLock(t);
         await seekPlayer(t);
         await refreshState();
         updateTimeline();
         hideScrubPreview();
      });

      }
      async function initTimelineKeyboard() {
      // Timeline keyboard support
       elsTimelineBar.addEventListener('keydown', async (e) => {
         if (!duration) return;
         const rtl = document.documentElement.dir === 'rtl';
         let t = null;
         if (e.key === 'ArrowLeft') t = rtl ? Math.min(duration, currentDisplayTime + 1) : Math.max(0, currentDisplayTime - 1);
         if (e.key === 'ArrowRight') t = rtl ? Math.max(0, currentDisplayTime - 1) : Math.min(duration, currentDisplayTime + 1);
         if (e.key === 'Home') t = 0;
         if (e.key === 'End') t = duration;
         if (t === null) {
           if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); await invoke('player_play_pause'); await refreshState(); }
           return;
         }
         e.preventDefault();
         currentDisplayTime = t;
         const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
         acquireSeekLock(t);
         await seekPlayer(t);
         await refreshState();
         updateTimeline();
         hideScrubPreview();
       });

      }
      async function initTimelineDrag() {
      // Timeline drag
      let dragStartX = 0;
      let dragStartPct = 0;
      let dragCurrentPct = 0;
      dragActive = false;

      const startDrag = (clientX) => {
        if (!duration) return;
        dragActive = true;
        isScrubbing = true;
        const rect = elsTimelineBar.getBoundingClientRect();
        const dir = document.documentElement.dir;
        if (dir === 'rtl') {
          dragStartPct = (rect.right - clientX) / rect.width;
        } else {
          dragStartPct = (clientX - rect.left) / rect.width;
        }
        dragStartPct = Math.max(0, Math.min(1, dragStartPct));
        dragCurrentPct = dragStartPct;
        dragStartX = clientX;
        acquireSeekLock(dragStartPct * duration);
        moveTimelineHover(clientX);
      };

      const doDrag = (clientX) => {
        if (!dragActive || !duration) return;
        const rect = elsTimelineBar.getBoundingClientRect();
        const dir = document.documentElement.dir;
        let delta;
        if (dir === 'rtl') {
          delta = (dragStartX - clientX) / rect.width;
        } else {
          delta = (clientX - dragStartX) / rect.width;
        }
        let pct = dragStartPct + delta;
        pct = Math.max(0, Math.min(1, pct));
        const t = pct * duration;
        dragCurrentPct = pct;
        if (seekLockActive) {
          seekLockTarget = t;
          currentDisplayTime = t;
          seekLockUntil = Math.max(seekLockUntil, Date.now() + 1000);
          seekLockLastMpv = null;
          seekLockStableCount = 0;
        }
        const elsTime = document.getElementById('time-display');
        if (elsTime && !isTimeEditing) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;

        const elsTimelineProgress = document.getElementById('timeline-progress');
        const elsTimelineThumb = document.getElementById('timeline-thumb');
        const rtlDrag = document.documentElement.dir === 'rtl';
        if (elsTimelineProgress) {
          elsTimelineProgress.style.width = `${pct * 100}%`;
          if (rtlDrag) { elsTimelineProgress.style.marginLeft = 'auto'; elsTimelineProgress.style.marginRight = '0'; }
          else { elsTimelineProgress.style.marginLeft = ''; elsTimelineProgress.style.marginRight = ''; }
        }
        if (elsTimelineThumb) {
          if (rtlDrag) { elsTimelineThumb.style.right = `${pct * 100}%`; elsTimelineThumb.style.left = 'auto'; elsTimelineThumb.style.transform = 'translate(50%, -50%)'; }
          else { elsTimelineThumb.style.left = `${pct * 100}%`; elsTimelineThumb.style.right = 'auto'; elsTimelineThumb.style.transform = 'translate(-50%, -50%)'; }
        }
        moveTimelineHover(clientX);
      };

      const endDrag = async () => {
        if (!dragActive) return;
        dragActive = false;
        isScrubbing = false;
        
        const finalPct = dragCurrentPct;
        const t = finalPct * duration;
        currentDisplayTime = t;
        const elsTime = document.getElementById('time-display');
        if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
         acquireSeekLock(t);
         await seekPlayer(t);
         await refreshState();
         updateTimeline();
        
        if (!elsTimelineBar.matches(':hover')) hideTimelineHover();
        hideScrubPreview();
      };

      elsTimelineBar.addEventListener('mousedown', (e) => {
        if (e.button !== 0) return;
        startDrag(e.clientX);
        doDrag(e.clientX);
      });
      window.addEventListener('mousemove', (e) => {
        if (dragActive) doDrag(e.clientX);
        clearTimeout(mouseHideTimer);
        if (document.getElementById('app').classList.contains('is-fullscreen')) {
          showCursor();
          mouseHideTimer = setTimeout(hideCursor, 3000);
        }
      });
      window.addEventListener('mouseup', endDrag);

      elsTimelineBar.addEventListener('touchstart', (e) => {
        startDrag(e.touches[0].clientX);
        doDrag(e.touches[0].clientX);
        e.preventDefault();
      }, { passive: false });
      window.addEventListener('touchmove', (e) => {
        if (dragActive) doDrag(e.touches[0].clientX);
        e.preventDefault();
      }, { passive: false });
      window.addEventListener('touchend', endDrag);

      }
      async function initTimelineHover() {
      // Hover time readout on the timeline bar

      moveTimelineHover = function moveTimelineHover(clientX) {
        if (!duration || !elsTimelineHoverTooltip || !elsTimelineHoverLine || !elsTimelineRoot) return;
        const barRect = elsTimelineBar.getBoundingClientRect();
        if (barRect.width <= 0) return;
        const x = Math.max(barRect.left, Math.min(barRect.right, clientX));
        const physicalPct = (x - barRect.left) / barRect.width;
        const pct = document.documentElement.dir === 'rtl' ? 1 - physicalPct : physicalPct;
        const t = Math.max(0, Math.min(duration, pct * duration));

        elsTimelineHoverLine.style.left = `${physicalPct * 100}%`;
        elsTimelineHoverLine.classList.add('visible');

        elsTimelineHoverTooltip.textContent = fmtTime(t);
        elsTimelineHoverTooltip.classList.add('visible');
        elsTimelineHoverTooltip.setAttribute('aria-hidden', 'false');

        const rootRect = elsTimelineRoot.getBoundingClientRect();
        const half = elsTimelineHoverTooltip.offsetWidth / 2;
        const barLeft = barRect.left - rootRect.left;
        const minLeft = barLeft + half + 2;
        const maxLeft = barLeft + barRect.width - half - 2;
        const left = Math.max(minLeft, Math.min(maxLeft, x - rootRect.left));
        elsTimelineHoverTooltip.style.left = `${left}px`;
        // Sit just above the bar, fully inside the timeline strip: the video is
        // a native child window that covers anything drawn above the strip.
        const barTop = barRect.top - rootRect.top;
        const tooltipHeight = elsTimelineHoverTooltip.offsetHeight;
        elsTimelineHoverTooltip.style.top = `${Math.max(2, barTop - tooltipHeight - 2)}px`;
      }

      hideTimelineHover = function hideTimelineHover() {
        if (elsTimelineHoverLine) elsTimelineHoverLine.classList.remove('visible');
        if (elsTimelineHoverTooltip) {
          elsTimelineHoverTooltip.classList.remove('visible');
          elsTimelineHoverTooltip.setAttribute('aria-hidden', 'true');
        }
      }

      elsTimelineBar.addEventListener('mousemove', (e) => {
        if (!dragActive) moveTimelineHover(e.clientX);
      });
      elsTimelineBar.addEventListener('mouseleave', () => {
        if (!dragActive) hideTimelineHover();
      });

      }
      async function initExportButtons() {
      // Export buttons (section-specific handlers are wired per-section).
      document.getElementById('btn-open-empty')?.addEventListener('click', () => document.getElementById('btn-open')?.click());
      document.getElementById('btn-undo')?.addEventListener('click', undo);
      document.getElementById('btn-redo')?.addEventListener('click', redo);
      document.getElementById('btn-save-project')?.addEventListener('click', saveProject);
      document.getElementById('btn-load-project')?.addEventListener('click', loadProject);

      // Abort an in-flight export.
      if (elsExportCancel) {
        elsExportCancel.addEventListener('click', async () => {
          try {
            await invoke('project_export_cancel');
            stopExportPoll();
            setExportBusy(false);
            toast(t('msg.export-cancelled'));
          } catch (e) {
            toast(t('msg.cancel-failed', { error: e }));
          }
        });
      }

      }
      async function initFullscreen() {
      // Fullscreen
      hideCursor = () => {
        const app = document.getElementById('app');
        if (app.classList.contains('is-fullscreen')) {
          app.classList.add('cursor-hidden');
        }
      };
      showCursor = () => {
        document.getElementById('app').classList.remove('cursor-hidden');
      };
      
      elsFullscreen.addEventListener('click', async () => {
        let isFs;
        try { isFs = await invoke('player_toggle_fullscreen'); }
        catch (e) { reportInvokeError('player_toggle_fullscreen', e); return; }
        const app = document.getElementById('app');
        if (isFs) app.classList.add('is-fullscreen'); else app.classList.remove('is-fullscreen');
        if (isFs) {
          on('video-surface', 'mousemove', showCursor);
          on('video-surface', 'mouseleave', hideCursor);
          mouseHideTimer = setTimeout(hideCursor, 3000);
        } else {
          document.getElementById('video-surface').removeEventListener('mousemove', showCursor);
          document.getElementById('video-surface')?.removeEventListener('mouseleave', hideCursor);
          clearTimeout(mouseHideTimer);
          showCursor();
        }
      });

      // Overlay exit button (visible only in fullscreen, with the cursor):
      // the timeline's own fullscreen button is hidden in that mode, so
      // without this there was no clickable way back out — only F/Esc.
      const elsFullscreenExit = document.getElementById('btn-fullscreen-exit');
      elsFullscreenExit?.addEventListener('click', async () => {
        try { await invoke('player_set_fullscreen', { fullscreen: false }); }
        catch (err) { reportInvokeError('player_set_fullscreen', err); }
        document.getElementById('app').classList.remove('is-fullscreen');
        const surface = document.getElementById('video-surface');
        surface?.removeEventListener('mousemove', showCursor);
        surface?.removeEventListener('mouseleave', hideCursor);
        clearTimeout(mouseHideTimer);
        showCursor();
      });

      }
      async function initDiagnosticsButton() {
      // Diagnostics
      elsDiagnosticsBtn.addEventListener('click', async () => {
        try { await showDiagnostics(); }
        catch (e) { reportInvokeError('showDiagnostics', e); }
      });
      document.getElementById('diag-hwdec-select')?.addEventListener('change', async (e) => {
        try { await invoke('player_set_hwdec', { mode: e.target.value }); }
        catch (err) { reportInvokeError('player_set_hwdec', err); }
      });
      document.getElementById('diag-vo-select')?.addEventListener('change', async (e) => {
        try { await invoke('player_set_vo', { vo: e.target.value }); }
        catch (err) { reportInvokeError('player_set_vo', err); }
      });

      // Click on video: single click toggles play/pause (fullscreen via button/F key)
      on('video-surface', 'click', async () => {
        try { await invoke('player_play_pause'); await refreshState(); }
        catch (e) { reportInvokeError('player_play_pause', e); }
      });
      }

      async function initAdDetection() {
      // Ad Detection tab
      const btnDetectAds = document.getElementById('btn-detect-ads');
      const adDetectProgress = document.getElementById('ad-detect-progress');
      const adDetectProgressBar = document.getElementById('ad-detect-progress-bar');
      const adDetectStatus = document.getElementById('ad-detect-status');
      const adDetectResults = document.getElementById('ad-detect-results');
      const adCandidatesList = document.getElementById('ad-candidates-list');
      const btnConfirmAll = document.getElementById('btn-ad-detect-confirm-all');
      const btnClear = document.getElementById('btn-ad-detect-clear');

      // Listen for ad detection progress events from the Rust backend
      try {
        await listen('ad-detect-progress', (event) => {
          const pct = event.payload?.progress ?? 0;
          if (adDetectProgressBar) {
            adDetectProgressBar.value = Math.round(pct);
          }
        });
      } catch (e) {
        // listen may not be available in all Tauri versions; progress bar stays static
      }

      let currentCandidates = [];

      btnDetectAds?.addEventListener('click', async () => {
        if (!currentFile) {
          toast(t('msg.noFileLoaded'));
          return;
        }
        
        // Show progress
        adDetectProgress.style.display = 'block';
        adDetectResults.style.display = 'none';
        adDetectProgressBar.value = 0;
        adDetectStatus.textContent = t('status.detecting');
        btnDetectAds.disabled = true;
        
        try {
          const config = {
            min_ad_duration_sec: 30,
            max_ad_duration_sec: 480,
            black_threshold: 22,
            scene_change_threshold: 35,
            silence_rms_threshold: 0.018,
            loudness_jump_threshold: 0.05,
            confidence_threshold: 0.60,
            min_black_run_sec: 0.5,
            weight_black: 1.0,
            weight_scene: 1.5,
            weight_silence: 1.0,
            weight_loudness: 2.0,
            weight_logo: 3.0,
            weight_cc: 0.10,
            weight_fingerprint: 0.40,
            logo_change_threshold: 25,
            weight_aspect: 0.05,
          };
          
            const result = await invoke('detect_ads', {
              sourcePath: currentFile,
              config: {
                minAdDurationSec: config.min_ad_duration_sec,
                maxAdDurationSec: config.max_ad_duration_sec,
                confidenceThreshold: config.confidence_threshold,
                blackThreshold: config.black_threshold,
                minBlackRunSec: config.min_black_run_sec,
                sceneChangeThreshold: config.scene_change_threshold,
                silenceRmsThreshold: config.silence_rms_threshold,
                loudnessJumpThreshold: config.loudness_jump_threshold,
                logoChangeThreshold: config.logo_change_threshold,
                weightBlack: config.weight_black,
                weightScene: config.weight_scene,
                weightSilence: config.weight_silence,
                weightLoudness: config.weight_loudness,
                weightAspect: config.weight_aspect,
                weightLogo: config.weight_logo,
                weightCc: config.weight_cc,
                weightFingerprint: config.weight_fingerprint,
                enableFingerprint: false,
              },
            });
            
            currentCandidates = result.candidates || [];
            adReviewCandidates = result.candidates || [];
            renderAdCandidates(currentCandidates);
            renderAdReview(adReviewCandidates);
          
          adDetectProgress.style.display = 'none';
          adDetectResults.style.display = 'block';
          toast(t('msg.adDetectionComplete', { count: currentCandidates.length }));
        } catch (err) {
          reportInvokeError('detect_ads', err);
          adDetectProgress.style.display = 'none';
        } finally {
          btnDetectAds.disabled = false;
        }
      });

      btnConfirmAll?.addEventListener('click', async () => {
        // Add all candidates to delete ranges
        if (currentCandidates.length === 0) return;
        
        const newRanges = currentCandidates.map(c => ({
          start: c.start_sec,
          end: c.end_sec,
        }));
        
        try {
          await invoke('project_add_delete_ranges', { input: { ranges: newRanges.map(r => [r.start, r.end]) } });
          deleteRanges.push(...newRanges);
          deleteRanges.sort((a, b) => a.start - b.start);
          toast(t('msg.rangesAdded', { count: newRanges.length }));
          renderDeleteRanges();
          renderAdCandidates(currentCandidates); // Refresh to show confirmed state
        } catch (err) {
          reportInvokeError('project_add_delete_ranges', err);
        }
      });

      btnClear?.addEventListener('click', () => {
        currentCandidates = [];
        renderAdCandidates([]);
        adDetectResults.style.display = 'none';
        toast(t('msg.cleared'));
      });

      function renderAdCandidates(candidates) {
        if (!adCandidatesList) return;
        
        if (candidates.length === 0) {
          adCandidatesList.innerHTML = `<div class="empty-state"><p data-i18n="label.noAdsDetected">No ads detected</p></div>`;
          return;
        }
        
        adCandidatesList.innerHTML = candidates.map((c, idx) => {
          const startTime = formatTime(c.start_sec);
          const endTime = formatTime(c.end_sec);
          const duration = formatDuration(c.end_sec - c.start_sec);
          const signals = c.signals ? c.signals.join(', ') : '';
          
          return `
            <div class="ad-candidate" data-index="${idx}">
              <div class="ad-candidate-info">
                <span class="ad-candidate-time">${startTime} - ${endTime} (${duration})</span>
                <span class="ad-candidate-signals">${signals}</span>
                <span class="ad-candidate-confidence">Confidence: ${Math.round(c.confidence * 100)}%</span>
              </div>
              <div class="ad-candidate-actions">
                <button class="ad-candidate-preview" data-index="${idx}" data-i18n="btn.preview" title="${t('btn.preview')}">▶</button>
                <button class="ad-candidate-confirm" data-index="${idx}" data-i18n="btn.confirm" title="${t('btn.confirm')}">✓</button>
                <button class="ad-candidate-remove" data-index="${idx}" data-i18n="btn.remove" title="${t('btn.remove')}">✕</button>
              </div>
            </div>
          `;
        }).join('');
        
        // Add event listeners for preview/confirm/remove buttons
        adCandidatesList.querySelectorAll('.ad-candidate-preview').forEach(btn => {
          btn.addEventListener('click', async (e) => {
            const idx = parseInt(e.currentTarget.dataset.index);
            const c = currentCandidates[idx];
            if (c) {
              try {
                await invoke('player_seek', { seconds: c.start_sec });
                await refreshState();
              } catch (err) { reportInvokeError('player_seek', err); }
            }
          });
        });
        
        adCandidatesList.querySelectorAll('.ad-candidate-confirm').forEach(btn => {
          btn.addEventListener('click', async (e) => {
            const idx = parseInt(e.currentTarget.dataset.index);
            const c = currentCandidates[idx];
            if (c) {
              try {
                await invoke('project_add_delete_ranges', { input: { ranges: [[c.start_sec, c.end_sec]] } });
                toast(t('msg.rangeAdded'));
                renderDeleteRanges();
              } catch (err) { reportInvokeError('project_add_delete_ranges', err); }
            }
          });
        });
        
        adCandidatesList.querySelectorAll('.ad-candidate-remove').forEach(btn => {
          btn.addEventListener('click', (e) => {
            const idx = parseInt(e.currentTarget.dataset.index);
            currentCandidates.splice(idx, 1);
            renderAdCandidates(currentCandidates);
          });
        });
      }
      }
      async function initAdReview() {
      // Ad Review tab
      const adReviewSection = document.getElementById('ad-review-section');
      const adReviewList = document.getElementById('ad-review-list');
      const adReviewProgress = document.getElementById('ad-review-progress');
      const adReviewProgressBar = document.getElementById('ad-review-progress-bar');
      const adReviewStatus = document.getElementById('ad-review-status');
      const btnReviewConfirmAll = document.getElementById('btn-ad-review-confirm-all');
      const btnReviewClearAll = document.getElementById('btn-ad-review-clear-all');
      const btnReviewSaveFingerprints = document.getElementById('btn-ad-review-save-fingerprints');
      const chkShowConfirmed = document.getElementById('ad-review-show-confirmed');
      const chkShowPending = document.getElementById('ad-review-show-pending');

      btnReviewConfirmAll?.addEventListener('click', async () => {
        const pending = adReviewCandidates.filter(c => !c.signals.includes('UserConfirmed'));
        if (pending.length === 0) return;
        for (const c of pending) {
          try {
            await invoke('project_add_delete_ranges', { input: { ranges: [[c.start_sec, c.end_sec]] } });
            await invoke('fingerprint_add', {
              startSec: c.start_sec,
              endSec: c.end_sec,
              durationSec: c.end_sec - c.start_sec,
              sourcePath: currentFile,
              videoHash: '0000000000000000',
              audioHash: '0000000000000000',
              channelId: null,
              programId: null,
              confidence: c.confidence,
              dbPath: 'ad_fingerprints.db',
            });
            c.signals.push('UserConfirmed');
            c.status = 'confirmed';
          } catch (err) { reportInvokeError('fingerprint_add', err); }
        }
        renderAdReview(adReviewCandidates);
        toast(t('msg.rangesAdded', { count: pending.length }));
      });

      btnReviewClearAll?.addEventListener('click', () => {
        adReviewCandidates = [];
        renderAdReview([]);
        toast(t('msg.cleared'));
      });

      btnReviewSaveFingerprints?.addEventListener('click', async () => {
        const confirmed = adReviewCandidates.filter(c => c.signals.includes('UserConfirmed'));
        if (confirmed.length === 0) { toast(t('msg.noConfirmedAds')); return; }
        try {
          // Fingerprints are already saved on individual confirm; this is a bulk save placeholder
          toast(t('msg.fingerprintsSaved', { count: confirmed.length }));
        } catch (err) { reportInvokeError('fingerprint_save', err); }
      });

      chkShowConfirmed?.addEventListener('change', () => renderAdReview(adReviewCandidates));
      chkShowPending?.addEventListener('change', () => renderAdReview(adReviewCandidates));

      // Initial render
      renderAdReview(adReviewCandidates);
      }
      async function initPlayOverlay() {
      // Play overlay click
      elsPlayOverlay.addEventListener('click', async () => {
        try { await invoke('player_play_pause'); await refreshState(); }
        catch (e) { reportInvokeError('player_play_pause', e); }
      });
      elsPlayOverlay.addEventListener('keydown', async (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          try { await invoke('player_play_pause'); await refreshState(); }
          catch (err) { reportInvokeError('player_play_pause', err); }
        }
      });

      }
      async function initVideoProgressClick() {
      // Click on in-video progress bar to seek
      if (elsVideoProgress) {
        elsVideoProgress.addEventListener('click', async (e) => {
          if (!duration || duration <= 0) return;
          const rect = elsVideoProgress.getBoundingClientRect();
          const physicalPct = (e.clientX - rect.left) / rect.width;
          // Mirror the timeline bar's RTL inversion (same isRTL() logic as timeline :1920-1924).
          const pct = Math.max(0, Math.min(1, document.documentElement.dir === 'rtl' ? 1 - physicalPct : physicalPct));
          const seconds = Math.max(0, Math.min(duration, pct * duration));
          try { await invoke('player_seek', { seconds }); await refreshState(); }
          catch (err) { reportInvokeError('player_seek', err); }
        });
        elsVideoProgress.addEventListener('keydown', async (e) => {
          if (!duration || duration <= 0) return;
          let pct = parseFloat(elsVideoProgress.getAttribute('aria-valuenow') || '0') / 100;
          const rtl = document.documentElement.dir === 'rtl';
          if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') { e.preventDefault(); pct = rtl ? Math.min(1, pct + 0.05) : Math.max(0, pct - 0.05); }
          else if (e.key === 'ArrowRight' || e.key === 'ArrowUp') { e.preventDefault(); pct = rtl ? Math.max(0, pct - 0.05) : Math.min(1, pct + 0.05); }
          else if (e.key === 'Home') { e.preventDefault(); pct = 0; }
          else if (e.key === 'End') { e.preventDefault(); pct = 1; }
          else if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); try { await invoke('player_play_pause'); await refreshState(); } catch (err) { reportInvokeError('player_play_pause', err); } return; }
          else return;
           const seconds = pct * duration;
           elsVideoProgress.setAttribute('aria-valuenow', Math.round(pct * 100));
           currentDisplayTime = seconds;
           acquireSeekLock(seconds);
           await (seekChain = seekChain.then(() => invoke('player_seek', { seconds })).catch(e => reportInvokeError('player_seek', e)));
           await refreshState();
           updateTimeline();
        });
      }

      }
      async function initKeyboardShortcuts() {
      // Keyboard shortcuts — use e.code (physical key) so Arabic-layout
      // keyboards still trigger J/K/L/F/P/O, and don't block all shortcuts
      // after clicking a button (only Space/Enter on a button are reserved).
      const rtl = () => document.documentElement.dir === 'rtl';
      document.addEventListener('keydown', async (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        const el = e.target, tag = el.tagName;
        if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable) return;
        if (el.getAttribute?.('role') === 'slider') return;
        if (tag === 'BUTTON' && (e.code === 'Space' || e.code === 'Enter')) return;
        switch (e.code) {
          case 'Space':
          case 'KeyK': e.preventDefault(); try { await invoke('player_play_pause'); await refreshState(); } catch (err) { reportInvokeError('player_play_pause', err); } break;
          case 'ArrowLeft': e.preventDefault(); { const r = rtl(); const s = (r ? 1 : -1) * (e.shiftKey ? 10 : 1); const tt = Math.max(0, Math.min(duration, currentDisplayTime + s)); currentDisplayTime = tt; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(tt)} / ${fmtTime(duration)}`; acquireSeekLock(tt); await seekPlayer(tt); await refreshState(); updateTimeline(); } break;
          case 'ArrowRight': e.preventDefault(); { const r = rtl(); const s = (r ? -1 : 1) * (e.shiftKey ? 10 : 1); const tt = Math.max(0, Math.min(duration, currentDisplayTime + s)); currentDisplayTime = tt; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(tt)} / ${fmtTime(duration)}`; acquireSeekLock(tt); await seekPlayer(tt); await refreshState(); updateTimeline(); } break;
          case 'ArrowUp': e.preventDefault(); try { await invoke('player_set_volume', { volume: Math.min(1, (parseFloat(elsVolume.value) || 0) + 0.05) }); } catch (err) { reportInvokeError('player_set_volume', err); } break;
          case 'ArrowDown': e.preventDefault(); try { await invoke('player_set_volume', { volume: Math.max(0, (parseFloat(elsVolume.value) || 0) - 0.05) }); } catch (err) { reportInvokeError('player_set_volume', err); } break;
          case 'KeyJ': e.preventDefault(); { const tt = Math.max(0, currentDisplayTime - 10); currentDisplayTime = tt; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(tt)} / ${fmtTime(duration)}`; acquireSeekLock(tt); await seekPlayer(tt); await refreshState(); updateTimeline(); } break;
          case 'KeyL': e.preventDefault(); { const tt = Math.min(duration, currentDisplayTime + 10); currentDisplayTime = tt; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(tt)} / ${fmtTime(duration)}`; acquireSeekLock(tt); await seekPlayer(tt); await refreshState(); updateTimeline(); } break;
          case 'KeyP': e.preventDefault(); document.getElementById('btn-preview-edit')?.click(); break;
          case 'KeyO': e.preventDefault(); elsOpen.click(); break;
          case 'KeyF': e.preventDefault();
            {
              let isFs;
              try { isFs = await invoke('player_toggle_fullscreen'); }
              catch (err) { reportInvokeError('player_toggle_fullscreen', err); break; }
              const app = document.getElementById('app');
              if (isFs) app.classList.add('is-fullscreen'); else app.classList.remove('is-fullscreen');
              if (app.classList.contains('is-fullscreen')) {
              on('video-surface', 'mousemove', showCursor);
              on('video-surface', 'mouseleave', hideCursor);
              mouseHideTimer = setTimeout(hideCursor, 3000);
            } else {
              document.getElementById('video-surface').removeEventListener('mousemove', showCursor);
              document.getElementById('video-surface')?.removeEventListener('mouseleave', hideCursor);
              clearTimeout(mouseHideTimer);
              showCursor();
            }
            }
            break;
          case 'Escape': e.preventDefault();
            {
              try { await invoke('player_set_fullscreen', { fullscreen: false }); }
              catch (err) { reportInvokeError('player_set_fullscreen', err); }
              const app = document.getElementById('app');
              app.classList.remove('is-fullscreen');
              const surface = document.getElementById('video-surface');
              surface?.removeEventListener('mousemove', showCursor);
              surface?.removeEventListener('mouseleave', hideCursor);
              clearTimeout(mouseHideTimer);
              showCursor();
            }
            break;
        }
      });

      document.addEventListener('keydown', (e) => {
        if ((e.ctrlKey || e.metaKey) && (e.key === 'z' || e.key === 'Z') && !e.shiftKey) {
          const tag = document.activeElement?.tagName;
          if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
          e.preventDefault();
          undo();
        }
        if ((e.ctrlKey || e.metaKey) && ((e.key === 'y' || e.key === 'Y') || ((e.key === 'z' || e.key === 'Z') && e.shiftKey))) {
          const tag = document.activeElement?.tagName;
          if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
          e.preventDefault();
          redo();
        }
      });

      }
      async function initProjectPanel() {
      // Project panel tabs
      const panelTabs = Array.from(document.querySelectorAll('.panel-tab'));
      panelTabs.forEach((tab, idx) => {
        tab.addEventListener('keydown', (e) => {
          if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
            e.preventDefault();
            panelTabs[(idx + 1) % panelTabs.length].focus();
            panelTabs[(idx + 1) % panelTabs.length].click();
          } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
            e.preventDefault();
            panelTabs[(idx - 1 + panelTabs.length) % panelTabs.length].focus();
            panelTabs[(idx - 1 + panelTabs.length) % panelTabs.length].click();
          }
        });
        tab.addEventListener('click', () => {
          const target = tab.getAttribute('data-tab');
          document.querySelectorAll('.panel-tab').forEach(t => {
            t.classList.toggle('active', t === tab);
            t.setAttribute('aria-selected', String(t === tab));
          });
          document.querySelectorAll('.panel-section').forEach(sec => {
            const match = sec.getAttribute('data-tab-panel') === target;
            sec.classList.toggle('active', match);
          });
        });
      });
      // initial: ensure clips active
      document.querySelectorAll('.panel-section').forEach(sec => {
        sec.classList.toggle('active', sec.getAttribute('data-tab-panel') === 'clips');
      });
      }

      async function initAdEval() {
      // Ad Evaluation tab
      const btnLoadTruth = document.getElementById('btn-ad-eval-load-truth');
      const btnRunEval = document.getElementById('btn-ad-eval-run');
      const adEvalProgress = document.getElementById('ad-eval-progress');
      const adEvalProgressBar = document.getElementById('ad-eval-progress-bar');
      const adEvalStatus = document.getElementById('ad-eval-status');
      const adEvalResults = document.getElementById('ad-eval-results');
      const adEvalMetrics = document.getElementById('ad-eval-metrics');
      const adEvalMatches = document.getElementById('ad-eval-matches');
      const chkUseTruth = document.getElementById('ad-eval-use-truth');
      const inputIouThreshold = document.getElementById('ad-eval-iou-threshold');
      const inputDuration = document.getElementById('ad-eval-duration');

      let loadedTruth = null;

      btnLoadTruth?.addEventListener('click', async () => {
        // In a real app this would open a file dialog. For now, prompt for path.
        const path = prompt(t('msg.evalNoTruth') + '\nEnter ground truth file path:');
        if (!path) return;
        try {
          const result = await invoke('ad_detect_load_truth', { truthPath: path });
          loadedTruth = result.ads;
          toast(t('msg.evalComplete') + ': ' + result.total_ads + ' ads loaded');
        } catch (err) {
          reportInvokeError('ad_detect_load_truth', err);
        }
      });

      btnRunEval?.addEventListener('click', async () => {
        if (adReviewCandidates.length === 0) {
          toast(t('msg.evalNoTruth'));
          return;
        }
        const iouThreshold = parseFloat(inputIouThreshold?.value || '0.5');
        const durationSec = parseFloat(inputDuration?.value || '0');

        adEvalProgress.style.display = 'block';
        adEvalResults.style.display = 'none';
        adEvalStatus.textContent = t('status.evaluating');
        btnRunEval.disabled = true;

        try {
          const result = await invoke('ad_detect_evaluate', {
            candidates: adReviewCandidates.map(c => ({
              start_sec: c.start_sec,
              end_sec: c.end_sec,
              confidence: c.confidence,
              signals: c.signals,
            })),
            truthPath: loadedTruth ? 'loaded' : '',
            iouThreshold: iouThreshold,
            durationSec: durationSec,
          });

          adEvalMetrics.innerHTML = `
            <div class="eval-metric"><strong>${t('label.hits')}:</strong> ${result.hits}/${result.total_gt}</div>
            <div class="eval-metric"><strong>${t('label.precision')}:</strong> ${(result.precision * 100).toFixed(2)}%</div>
            <div class="eval-metric"><strong>${t('label.recall')}:</strong> ${(result.recall * 100).toFixed(2)}%</div>
            <div class="eval-metric"><strong>F1:</strong> ${(result.f1 * 100).toFixed(2)}%</div>
            <div class="eval-metric"><strong>False alarms:</strong> ${result.false_alarms} (${result.fa_per_hour.toFixed(1)}/hour)</div>
            <div class="eval-metric"><strong>Mean IoU:</strong> ${result.mean_iou.toFixed(3)}</div>
            <div class="eval-metric"><strong>Mean boundary error:</strong> ${result.mean_boundary_error_sec.toFixed(2)}s</div>
          `;

          adEvalMatches.innerHTML = '<h6>Matched Ads</h6>' + (result.matches?.map?.((m, i) => `
            <div class="eval-match">
              ${i + 1}: GT [${m.gt_start_sec.toFixed(1)}s - ${m.gt_end_sec.toFixed(1)}s] → Detected [${m.cand_start_sec.toFixed(1)}s - ${m.cand_end_sec.toFixed(1)}s] (IoU: ${m.iou.toFixed(2)}, boundary error: ${m.boundary_error_sec.toFixed(2)}s)
            </div>
          `).join('') || '<p>No matches</p>');

          adEvalProgress.style.display = 'none';
          adEvalResults.style.display = 'block';
          toast(t('msg.evalComplete'));
        } catch (err) {
          reportInvokeError('ad_detect_evaluate', err);
          adEvalProgress.style.display = 'none';
        } finally {
          btnRunEval.disabled = false;
        }
      });
      }
      async function initAdExport() {
      // Ad Export tab
      const btnExportAds = document.getElementById('btn-ad-export');
      const adExportResults = document.getElementById('ad-export-results');
      const adExportMessage = document.getElementById('ad-export-message');
      const selectFormat = document.getElementById('ad-export-format');
      const inputPath = document.getElementById('ad-export-path');

      btnExportAds?.addEventListener('click', async () => {
        if (adReviewCandidates.length === 0) {
          toast(t('msg.evalNoTruth'));
          return;
        }
        const format = selectFormat?.value || 'ranges-json';
        const outputPath = inputPath?.value || 'ad_ranges.json';

        try {
          const result = await invoke('ad_detect_export', {
            candidates: adReviewCandidates.map(c => ({
              start_sec: c.start_sec,
              end_sec: c.end_sec,
              confidence: c.confidence,
              signals: c.signals,
            })),
            format: format,
            outputPath: outputPath,
          });

          adExportMessage.innerHTML = `
            <div class="eval-metric"><strong>Success:</strong> ${result.success}</div>
            <div class="eval-metric"><strong>Output:</strong> ${result.output_path}</div>
            <div class="eval-metric"><strong>Count:</strong> ${result.count}</div>
          `;
          adExportResults.style.display = 'block';
          toast(t('msg.exportComplete'));
        } catch (err) {
          adExportMessage.textContent = t('msg.exportFailed', { error: err });
          adExportResults.style.display = 'block';
        }
      });
      }
      async function initPollingAndVisibility() {
      // Primary live updates arrive via player://property events (mpv
      // property observation, ~10/s for time-pos); the poll below is only
      // a slow safety net for seek-lock expiry and uncovered state.
      // Skip the poll while hidden; refresh immediately when visible again.
      statePollTimer = setInterval(() => { if (!document.hidden) refreshState(); }, 2000);
      propertyUnlisten = null;
      (async () => {
        try {
          const { listen } = await import('@tauri-apps/api/event');
          propertyUnlisten = await listen('player://property', (e) => {
            const p = e && e.payload;
            if (p && typeof p.name === 'string') onPlayerProperty(p.name, p.value);
          });
        } catch (err) {
          reportInvokeError('player property events unavailable (polling fallback active)', err);
        }
      })();
      document.addEventListener('visibilitychange', () => {
        if (!document.hidden) refreshState();
      });

      await refreshState();
      setStatus(t('status.idle'));
      renderClipList();
      initDragDrop();
      await updateCompatibility();

      }
      async function initResizeHandling() {
      // Handle window resize — throttled via scheduleSync (requestAnimationFrame).
      window.addEventListener('resize', scheduleSync);

      // Re-apply child window geometry when entering/leaving fullscreen
      // (#video-surface bounds change when timeline/project panel are hidden).
      const appEl = document.getElementById('app');
      let appObserver = null;
      if (appEl) {
        appObserver = new MutationObserver(scheduleSync);
        appObserver.observe(appEl, { attributes: true, attributeFilter: ['class'] });
      }

      // fullscreenchange event (mpv or browser fullscreen toggle).
      document.addEventListener('fullscreenchange', () => {
        const app = document.getElementById('app');
        if (document.fullscreenElement) app.classList.add('is-fullscreen');
        else app.classList.remove('is-fullscreen');
        scheduleSync();
      });

      // ResizeObserver catches #video-surface size changes even when the window
      // itself is not resized (e.g. sidebar collapse, RTL layout switch).
      const surfaceEl = document.getElementById('video-surface');
      let surfaceObserver = null;
      if (surfaceEl) {
        surfaceObserver = new ResizeObserver(scheduleSync);
        surfaceObserver.observe(surfaceEl);
      }

      window.addEventListener('beforeunload', () => {
        if (appObserver) appObserver.disconnect();
        if (surfaceObserver) surfaceObserver.disconnect();
        if (statePollTimer) clearInterval(statePollTimer);
        if (propertyUnlisten) { try { propertyUnlisten(); } catch (e) {} }
      });

      // Locale dropdown still needs its own debounced handler.
      if (elsLocaleDropdown && elsLocaleBtn) {
        window.addEventListener('resize', debounce(async () => {
          if (elsLocaleDropdown.classList.contains('show')) {
            placeDropdown(elsLocaleBtn, elsLocaleDropdown);
          }
        }, 100));
      }
      }
      await initLocaleDropdown();
      await initThemeToggle();
      await initArabicDigitsToggle();
      await initSubtitles();
      await initOpenFile();
      await initPlayPause();
      await initScrubPrev();
      await initScrubNext();
      await initSpeed();
      await initVolume();
      await initAvSyncPanel();
      await initMuteToggle();
      await initTimeEdit();
      await initTimelineClick();
      await initTimelineKeyboard();
      await initTimelineDrag();
      await initTimelineHover();
      await initExportButtons();
      await initFullscreen();
      await initDiagnosticsButton();
      await initAdDetection();
      await initAdReview();
      await initAdEval();
      await initAdExport();
      await initPlayOverlay();
      await initVideoProgressClick();
      await initKeyboardShortcuts();
      await initProjectPanel();
      await initPollingAndVisibility();
      await initResizeHandling();

      // ---- Ads page navigation: open dedicated Ads page from the project panel ----
      const btnAdManager = document.getElementById('btn-ad-manager');
      const btnBackAds = document.getElementById('btn-back-ads');
      if (btnAdManager) btnAdManager.addEventListener('click', () => showAdsPage());
      if (btnBackAds) btnBackAds.addEventListener('click', () => hideAdsPage());
      initAdsTabs();
    }

    // ---- Ads page navigation (dedicated section, same pattern as Merge Videos) ----
    function showAdsPage() {
      const app = document.getElementById('app');
      const adsPage = document.getElementById('ads-page');
      if (app) app.style.display = 'none';
      if (adsPage) adsPage.style.display = 'block';
    }

    function hideAdsPage() {
      const app = document.getElementById('app');
      const adsPage = document.getElementById('ads-page');
      if (adsPage) adsPage.style.display = 'none';
      if (app) app.style.display = '';
      scheduleSync();
    }

    // ---- Ads page tab switching ----
    function initAdsTabs() {
      const tabs = document.querySelectorAll('#ads-page .panel-tab');
      tabs.forEach(tab => {
        tab.addEventListener('click', () => {
          const target = tab.getAttribute('data-tab');
          tabs.forEach(t => {
            t.classList.toggle('active', t === tab);
            t.setAttribute('aria-selected', String(t === tab));
          });
          document.querySelectorAll('#ads-page .ads-tab-panel').forEach(sec => {
            sec.classList.toggle('active', sec.getAttribute('data-tab-panel') === target);
          });
        });
      });
      // initial: ensure detect active
      document.querySelectorAll('#ads-page .ads-tab-panel').forEach(sec => {
        sec.classList.toggle('active', sec.getAttribute('data-tab-panel') === 'ad-detect');
      });
    }

    // ---- Dropdown viewport boundary detection (auto flip) ----
    function placeDropdown(btnEl, menuEl) {
      if (!btnEl || !menuEl) return;
      const pad = 8;
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const b = btnEl.getBoundingClientRect();

      menuEl.style.display = 'block';
      menuEl.style.visibility = 'hidden';
      menuEl.style.left = '0';
      menuEl.style.top = '0';
      const m = menuEl.getBoundingClientRect();
      menuEl.style.display = '';
      menuEl.style.visibility = '';

      let top = b.bottom + pad;
      let flipV = false;
      if (top + m.height > vh - pad && b.top - m.height - pad > pad) {
        top = b.top - m.height - pad;
        flipV = true;
      }
      top = Math.max(pad, Math.min(top, vh - m.height - pad));

      let left = b.right - m.width;
      let flipH = false;
      if (left < pad && b.left + m.width <= vw - pad) {
        left = b.left;
        flipH = true;
      }
      left = Math.max(pad, Math.min(left, vw - m.width - pad));

      menuEl.style.left = left + 'px';
      menuEl.style.top = top + 'px';
      menuEl.style.right = 'auto';
      menuEl.style.bottom = 'auto';
      menuEl.style.transformOrigin = (flipH ? 'right' : 'left') + ' ' + (flipV ? 'bottom' : 'top');
    }

    function debounce(fn, delay) {
      let timeoutId;
      return (...args) => {
        clearTimeout(timeoutId);
        timeoutId = setTimeout(() => fn(...args), delay);
      };
    }

    // Panel collapse toggle (only visible on narrow layouts)
      const elsPanelToggle = document.getElementById('btn-toggle-panel');
      if (elsPanelToggle) {
        elsPanelToggle.addEventListener('click', () => {
          const panel = document.getElementById('project-panel');
          const collapsed = panel.classList.toggle('collapsed');
          panel.setAttribute('aria-expanded', !collapsed);
          elsPanelToggle.innerHTML = collapsed
            ? '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 6l6 6-6 6"/></svg>'
            : '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6"/></svg>';
          elsPanelToggle.setAttribute('aria-label',
            collapsed ? t('btn.expandPanel') : t('btn.collapsePanel'));
        });
      }
    

    async function showDiagnostics() {
      try {
        const [error, vo, hwdec, tracks] = await Promise.all([
          invoke('player_get_last_error'),
          invoke('player_get_vo'),
          invoke('player_get_hwdec'),
          invoke('player_get_tracks'),
        ]);

        const lines = [
          t('diag.title'),
          t('diag.lastError', { value: error || t('diag.none') }),
          t('diag.videoOutput', { value: vo || t('diag.unknown') }),
          t('diag.hwDecoding', { value: hwdec || t('diag.unknown') }),
          '',
          t('diag.tracks'),
        ];

        if (tracks && tracks.length > 0) {
          tracks.forEach(track => {
            lines.push(`  [${track.index}] ${track.kind} ${track.selected ? '★' : ' '} ${track.title || ''} ${track.lang || ''}`);
          });
        } else {
          lines.push(t('diag.noTracks'));
        }

        // Scrub latency (moved from main UI)
        try {
          const lat = await invoke('scrub_latency');
          lines.push('');
          lines.push(t('diag.scrubLatency'));
          lines.push(t('diag.latency', { p50: lat.p50_ms, p95: lat.p95_ms, n: lat.count }));
        } catch (e) { /* ignore */ }

        lines.push('');
        lines.push(t('diag.environment'));
        lines.push(t('diag.userAgent', { value: navigator.userAgent }));
        lines.push(t('diag.platform', { value: navigator.platform }));
        lines.push(t('diag.screen', { w: screen.width, h: screen.height }));
        lines.push(t('diag.window', { w: window.innerWidth, h: window.innerHeight }));

        const out = document.getElementById('diagnostics-output');
        if (out) out.textContent = lines.join('\n');
        // Reflect the live values in the hwdec/vo selectors.
        const hwdecSel = document.getElementById('diag-hwdec-select');
        if (hwdecSel && hwdec) hwdecSel.value = hwdec;
        const voSel = document.getElementById('diag-vo-select');
        if (voSel && vo) voSel.value = vo;
        const modal = document.getElementById('diagnostics-modal');
        const previouslyFocused = document.activeElement;
        if (modal) { modal.classList.add('show'); modal.removeAttribute('hidden'); }
        const closeBtn = document.getElementById('btn-close-diagnostics');
        // aria-modal promises a focus trap: cycle Tab inside the dialog and
        // return focus to the control that opened it on close.
        const focusables = () => (modal ? Array.from(modal.querySelectorAll('button:not([disabled]), select:not([disabled]), input:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])')).filter((el) => el.offsetParent !== null) : []);
        const onKey = (ev) => {
          if (ev.key === 'Escape') { close(); return; }
          if (ev.key !== 'Tab') return;
          const list = focusables();
          if (!list.length) return;
          const first = list[0]; const last = list[list.length - 1];
          if (ev.shiftKey && document.activeElement === first) { ev.preventDefault(); last.focus(); }
          else if (!ev.shiftKey && document.activeElement === last) { ev.preventDefault(); first.focus(); }
        };
        const close = () => {
          modal.classList.remove('show');
          modal.setAttribute('hidden', '');
          document.removeEventListener('keydown', onKey);
          if (previouslyFocused && typeof previouslyFocused.focus === 'function') previouslyFocused.focus();
        };
        if (closeBtn) closeBtn.focus();
        if (closeBtn) closeBtn.onclick = close;
        modal.onclick = (ev) => { if (ev.target === modal) close(); };
        document.addEventListener('keydown', onKey);
      } catch (e) {
        toast(t('msg.diagnostics-failed', { error: e }));
      }
    }

function renderAdReview(candidates) {
  const adReviewList = document.getElementById('ad-review-list');
  const chkShowConfirmed = document.getElementById('ad-review-show-confirmed');
  const chkShowPending = document.getElementById('ad-review-show-pending');
  if (!adReviewList) return;
  const showConf = chkShowConfirmed ? chkShowConfirmed.checked : true;
  const showPend = chkShowPending ? chkShowPending.checked : true;

  const pending = candidates.filter(c => !c.signals.includes('UserConfirmed'));
  const confirmed = candidates.filter(c => c.signals.includes('UserConfirmed'));

  let html = '';
  const toShow = [];
  if (showPend) toShow.push(...pending.map(c => ({...c, status: 'pending'})));
  if (showConf) toShow.push(...confirmed.map(c => ({...c, status: 'confirmed'})));

  if (toShow.length === 0) {
    html = `<div class="empty-state"><p data-i18n="label.noAdsToReview">No ads to review</p></div>`;
  } else {
    html = toShow.map((c, idx) => {
      const startTime = formatTime(c.start_sec);
      const endTime = formatTime(c.end_sec);
      const duration = formatTime(c.end_sec - c.start_sec);
      const signals = c.signals ? c.signals.join(', ') : '';
      const confPct = Math.round(c.confidence * 100);
      const isConfirmed = c.status === 'confirmed';

      return `
        <div class="ad-review-item" data-index="${idx}" data-status="${c.status}">
          <div class="ad-review-info">
            <span class="ad-review-time">${startTime} - ${endTime} (${duration})</span>
            <span class="ad-review-signals">${signals}</span>
            <span class="ad-review-confidence">Confidence: ${confPct}%</span>
            <span class="ad-review-status-badge ${isConfirmed ? 'confirmed' : 'pending'}">${isConfirmed ? 'Confirmed' : 'Pending'}</span>
          </div>
          <div class="ad-review-actions">
            <button class="ad-review-preview" data-index="${idx}" data-i18n="btn.preview" title="${t('btn.preview')}">▶</button>
            ${!isConfirmed ? `
              <button class="ad-review-confirm" data-index="${idx}" data-i18n="btn.confirm" title="${t('btn.confirm')}">✓ Confirm</button>
              <button class="ad-review-reject" data-index="${idx}" data-i18n="btn.reject" title="Reject">✕ Reject</button>
            ` : `
              <button class="ad-review-unconfirm" data-index="${idx}" data-i18n="btn.unconfirm" title="Unconfirm">↺ Unconfirm</button>
            `}
            <button class="ad-review-adjust" data-index="${idx}" data-i18n="btn.adjust" title="Adjust boundaries">✎ Adjust</button>
          </div>
        </div>
      `;
    }).join('');
  }
  adReviewList.innerHTML = html;

  adReviewList.querySelectorAll('.ad-review-preview').forEach(btn => {
    btn.addEventListener('click', async (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      const c = toShow[idx];
      if (c) {
        try { await invoke('player_seek', { seconds: c.start_sec }); await refreshState(); } catch (err) { reportInvokeError('player_seek', err); }
      }
    });
  });

  adReviewList.querySelectorAll('.ad-review-confirm').forEach(btn => {
    btn.addEventListener('click', async (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      const c = toShow[idx];
      if (!c) return;
      try {
        await invoke('project_add_delete_ranges', { input: { ranges: [[c.start_sec, c.end_sec]] } });
        await invoke('fingerprint_add', {
          startSec: c.start_sec,
          endSec: c.end_sec,
          durationSec: c.end_sec - c.start_sec,
          sourcePath: currentFile,
          videoHash: '0000000000000000',
          audioHash: '0000000000000000',
          channelId: null,
          programId: null,
          confidence: c.confidence,
          dbPath: 'ad_fingerprints.db',
        });
        c.signals.push('UserConfirmed');
        c.status = 'confirmed';
        renderAdReview(adReviewCandidates);
        toast(t('msg.rangeAdded'));
      } catch (err) { reportInvokeError('fingerprint_add', err); }
    });
  });

  adReviewList.querySelectorAll('.ad-review-reject').forEach(btn => {
    btn.addEventListener('click', (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      adReviewCandidates = adReviewCandidates.filter((_, i) => i !== idx);
      renderAdReview(adReviewCandidates);
      toast(t('msg.cleared'));
    });
  });

  adReviewList.querySelectorAll('.ad-review-unconfirm').forEach(btn => {
    btn.addEventListener('click', (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      const c = adReviewCandidates[idx];
      if (c) {
        c.signals = c.signals.filter(s => s !== 'UserConfirmed');
        c.status = 'pending';
        renderAdReview(adReviewCandidates);
      }
    });
  });

  adReviewList.querySelectorAll('.ad-review-adjust').forEach(btn => {
    btn.addEventListener('click', (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      const c = adReviewCandidates[idx];
      if (!c) return;
      const newStart = prompt(t('msg.adjustStart', { default: c.start_sec }), String(c.start_sec));
      const newEnd = prompt(t('msg.adjustEnd', { default: c.end_sec }), String(c.end_sec));
      if (newStart !== null && newEnd !== null) {
        const ns = parseFloat(newStart);
        const ne = parseFloat(newEnd);
        if (!isNaN(ns) && !isNaN(ne) && ns < ne) {
          c.start_sec = ns;
          c.end_sec = ne;
          renderAdReview(adReviewCandidates);
        }
      }
    });
  });
     }

     on('btn-convert-all', 'click', async () => {
       if (exportInProgress) { toast(t('msg.export-busy')); return; }
        if (convertClips.length === 0) { toast(t('msg.convert-empty')); return; }
        // Collision guard: two clips must not target the same output file.
        const seenOuts = new Set();
        for (const c of convertClips) {
          const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
          const baseDir = convertOutputDir || srcDir || '.';
          const safeBase = sanitizeSegmentName(c.outputName || 'output.mp4') || 'output.mp4';
          const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
          const op = String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName;
          const key = op.toLowerCase();
          if (seenOuts.has(key)) { toast(t('msg.convert-failed', { error: 'duplicate output path: ' + safeName })); return; }
          seenOuts.add(key);
        }
        convertCancelRequested = false;
       const allBar = document.getElementById('convert-all-progress');
       if (allBar) { allBar.value = 0; }
       let done = 0;
       for (let i = 0; i < convertClips.length; i++) {
         if (convertCancelRequested) break;
         if (allBar) allBar.value = (i / convertClips.length) * 100;
         await convertSingleItem(i);
         const st = convertList?.children[i]?.querySelector('.convert-status');
         if (st?.classList.contains('done')) done += 1;
         if (allBar) allBar.value = ((i + 1) / convertClips.length) * 100;
       }
       if (!convertCancelRequested) {
         toast(t('msg.convert-complete', { done, total: convertClips.length }));
       } else {
         toast(t('msg.convert-cancelled'));
       }
     });

    /* ============================================================
   DELETE RANGES FEATURE
   ============================================================ */
    let deleteRanges = []; // [{start, end}]
    let previewEdited = false;
    let aroundCutRunning = false;
    let aroundCutCancel = false;

    function updateDurationCounter() {
      const el = document.getElementById('duration-counter');
      if (!el) return;
      // Merge overlapping ranges so the removed time is not double-counted.
      const sorted = [...deleteRanges].sort((a, b) => (a.start || 0) - (b.start || 0));
      let removed = 0;
      let cur = null;
      for (const r of sorted) {
        const s = r.start || 0;
        const e = r.end || 0;
        if (!cur || s > cur.end) {
          if (cur) removed += Math.max(0, cur.end - cur.start);
          cur = { start: s, end: e };
        } else {
          cur.end = Math.max(cur.end, e);
        }
      }
      if (cur) removed += Math.max(0, cur.end - cur.start);
      const out = Math.max(0, (duration || 0) - removed);
      el.textContent = t('label.durationCounter', { original: fmtTime(duration || 0), output: fmtTime(out) });
    }

    const delFromInput = document.getElementById('del-from');
    const delToInput = document.getElementById('del-to');
    const delRangesList = document.getElementById('delete-ranges-list');
    const delExportBtn = document.getElementById('btn-export-deleted');

    function formatSeconds(sec) { return formatDuration(sec, useArabicDigits); }


    // Visualize deleted ranges on the timeline bar: hatched blocks in the
    // overlay layer plus edge ticks in the markers layer. Positions are
    // percentages of the *current file* duration, mirrored in RTL.
    let deleteMarkersSignature = '';
    function renderDeleteRangeMarkers() {
      const overlay = document.getElementById('deleted-overlay');
      const markers = document.getElementById('timeline-markers');
      if (!overlay || !markers) return;
      const sig = `${duration}|${deleteRanges.map(r => `${r.start}-${r.end}`).join(',')}|${document.documentElement.dir}`;
      if (sig === deleteMarkersSignature) return;
      deleteMarkersSignature = sig;
      overlay.innerHTML = '';
      markers.innerHTML = '';
      if (!duration || duration <= 0 || deleteRanges.length === 0) return;
      const rtl = document.documentElement.dir === 'rtl';
      for (const r of deleteRanges) {
        const s = Math.max(0, Math.min(100, (r.start / duration) * 100));
        const e = Math.max(s, Math.min(100, (r.end / duration) * 100));
        const w = Math.max(0, e - s);
        const block = document.createElement('div');
        block.style.cssText = `position:absolute;top:0;bottom:0;width:${w}%;` +
          `background:repeating-linear-gradient(45deg, rgba(220,60,60,0.55) 0 4px, rgba(220,60,60,0.18) 4px 8px);`;
        if (rtl) block.style.right = `${s}%`; else block.style.left = `${s}%`;
        overlay.appendChild(block);
        for (const pct of [s, e]) {
          const tick = document.createElement('div');
          tick.className = 'timeline-marker';
          tick.style.height = '8px';
          tick.style.width = '2px';
          tick.style.background = 'rgba(220,60,60,0.9)';
          tick.style.opacity = '1';
          if (rtl) tick.style.right = `${pct}%`; else tick.style.left = `${pct}%`;
          markers.appendChild(tick);
        }
      }
    }

    function renderDeleteRanges() {
      renderDeleteRangeMarkers();
      if (!delRangesList) return;
      delRangesList.innerHTML = '';
      deleteRanges.forEach((r, idx) => {
        const li = document.createElement('li');
        const span = document.createElement('span');
        span.textContent = `${formatSeconds(r.start)} - ${formatSeconds(r.end)}`;
        const btn = document.createElement('button');
        btn.className = 'del-range-remove';
        btn.dataset.index = String(idx);
        btn.textContent = '\u00d7';
        btn.setAttribute('aria-label', t('btn.remove'));
        btn.addEventListener('click', () => {
          deleteRanges.splice(idx, 1);
          renderDeleteRanges();
          toast(t('msg.delete-ranges-removed'));
        });
        li.appendChild(span);
        li.appendChild(btn);
        delRangesList.appendChild(li);
      });
      updateDurationCounter();
    }

    on('btn-add-delete-range', 'click', async () => {
      if (!currentFile || String(currentFile).trim() === '') { toast(t('msg.no-video')); return; }
      const s = parseSeconds(delFromInput.value);
      const e = parseSeconds(delToInput.value);
      if (!duration || e <= s || e > duration) { toast(t('msg.invalid-range')); return; }
      deleteRanges.push({ start: s, end: e });
      deleteRanges.sort((a, b) => a.start - b.start);
      renderDeleteRanges();
      delFromInput.value = '';
      delToInput.value = '';
      toast(t('msg.delete-ranges-added'));
    });

    if (delExportBtn) {
       delExportBtn.addEventListener('click', async () => {
         if (exportInProgress) { toast(t('msg.export-busy')); return; }
         console.log('[DeleteExport] currentFile=', currentFile, 'duration=', duration, 'ranges=', deleteRanges.length);
         if (!currentFile || String(currentFile).trim() === '') { toast(t('msg.no-video')); return; }
         if (!duration || duration <= 0) { toast(t('msg.invalid-duration')); return; }
         if (deleteRanges.length === 0) { toast(t('msg.no-delete-ranges')); return; }
         try {
           const path = await resolveExportDest();
           if (!path) return;
       const encoderPref = document.getElementById('convert-encoder')?.value || 'copy';
       const qualityPreset = document.getElementById('convert-preset')?.value || 'fast';
      setExportBusy(true, 'delete-ranges');
           startExportPoll();
           const ranges = deleteRanges.map(r => [r.start, r.end]);
           await invoke('project_export_delete_ranges', {
             sourcePath: currentFile,
             duration: duration || 0,
             deleteRanges: ranges,
             outputPath: path,
             encoderPref: encoderPref,
             qualityPreset: qualityPreset,
           });
           const name = path.split('/').pop() || path.split('\\').pop();
           const encoder = await exportEncoderLabel();
           toast(t('msg.export-complete', { name }) + (encoder ? ' \u2022 ' + encoder : ''));
         } catch (e) {
           stopExportPoll();
           toast(t('msg.export-failed', { error: e }) + ' — ' + t('msg.export-retry'));
         } finally {
           stopExportPoll();
           setExportBusy(false);
         }
       });
    }

    // ---- Preview edit toggle (skip deleted ranges during playback) ----
    const btnPreviewEdit = document.getElementById('btn-preview-edit');
    if (btnPreviewEdit) {
      btnPreviewEdit.setAttribute('aria-pressed', 'false');
      btnPreviewEdit.addEventListener('click', () => {
        previewEdited = !previewEdited;
        btnPreviewEdit.classList.toggle('active', previewEdited);
        btnPreviewEdit.setAttribute('aria-pressed', String(previewEdited));
        toast(previewEdited ? t('msg.preview-edited') : t('msg.preview-original'));
      });
    }

    // ---- Preview around cut: play 3s before/after each cut boundary ----
    const btnAroundCut = document.getElementById('btn-preview-around-cut');
    if (btnAroundCut) {
      btnAroundCut.addEventListener('click', async () => {
        if (aroundCutRunning) { aroundCutCancel = true; invoke('player_clear_window').catch(e => reportInvokeError('player_clear_window', e)); return; }
        if (!currentFile || !duration) { toast(t('msg.no-video')); return; }
        // Merge overlapping delete ranges so preview reflects actual final cuts.
        const sortedRanges = [...deleteRanges].sort((a, b) => (a.start || 0) - (b.start || 0));
        const merged = [];
        for (const r of sortedRanges) {
          const s = r.start || 0;
          const e = r.end || 0;
          if (!isFinite(s) || !isFinite(e) || e <= s) continue;
          if (merged.length && s <= merged[merged.length - 1].end) {
            merged[merged.length - 1].end = Math.max(merged[merged.length - 1].end, e);
          } else {
            merged.push({ start: s, end: e });
          }
        }
        if (merged.length === 0) { toast(t('msg.no-cuts')); return; }
        // Kept intervals = complement of deleted ranges.
        const kept = [];
        let cursor = 0;
        for (const r of merged) {
          if (r.start > cursor) kept.push({ start: cursor, end: r.start });
          cursor = Math.max(cursor, r.end);
        }
        if (cursor < duration) kept.push({ start: cursor, end: duration });
        function leftKept(t) {
          let best = null;
          for (const k of kept) {
            if (k.end <= t + 1e-9 && k.start < t) {
              if (!best || k.end > best.end) best = k;
            }
          }
          return best;
        }
        function rightKept(t) {
          let best = null;
          for (const k of kept) {
            if (k.start >= t - 1e-9 && k.end > t) {
              if (!best || k.start < best.start) best = k;
            }
          }
          return best;
        }
        // Preview up to 3s of KEPT content on each side of a cut, never
        // crossing into deleted material.
        const segs = [];
        for (const r of merged) {
          const lk = leftKept(r.start);
          if (lk) {
            const s = Math.max(lk.start, r.start - 3);
            const e = r.start;
            if (e - s > 0.01) segs.push({ start: s, end: e });
          }
          const rk = rightKept(r.end);
          if (rk) {
            const s = r.end;
            const e = Math.min(rk.end, r.end + 3);
            if (e - s > 0.01) segs.push({ start: s, end: e });
          }
        }
        segs.sort((a, b) => a.start - b.start);
        const segments = [];
        for (const sg of segs) {
          const last = segments[segments.length - 1];
          if (last && Math.abs(last.start - sg.start) < 1e-9 && Math.abs(last.end - sg.end) < 1e-9) continue;
          segments.push(sg);
        }
        if (segments.length === 0) { toast(t('msg.no-cuts')); return; }
        aroundCutRunning = true;
        aroundCutCancel = false;
        btnAroundCut.classList.add('active');
        btnAroundCut.disabled = false;
        toast(t('msg.previewing-cuts'));
        try {
          if (!isPlaying) {
            await invoke('player_play_pause').catch(e => reportInvokeError('player_play_pause', e));
            isPlaying = true;
          }
          for (const seg of segments) {
            if (aroundCutCancel) break;
            const start = seg.start;
            const end = seg.end;
            acquireSeekLock(start);
            currentDisplayTime = start;
            try {
              const gen = await invoke('player_play_window', { start, end });
              await new Promise((resolve) => {
                let finished = false;
                const finish = () => { if (!finished) { finished = true; resolve(); } };
                const maxMs = Math.max(1000, Math.ceil(((end - start) + 2) * 1000));
                const to = setTimeout(finish, maxMs);
                const cancelCheck = setInterval(() => { if (aroundCutCancel) { clearTimeout(to); finish(); } }, 100);
                setTimeout(() => clearInterval(cancelCheck), maxMs + 50);
                (async () => {
                  try {
                    const { listen } = await import('@tauri-apps/api/event');
                    const unlisten = await listen('preview-window-ended', (e) => {
                      const p = e && e.payload;
                      const g = (p && typeof p === 'object') ? p.generation : p;
                      if (g === gen) { clearTimeout(to); finish(); }
                    });
                    setTimeout(() => { try { unlisten(); } catch (err) {} }, maxMs + 100);
                  } catch (err) { /* ignore */ }
                })();
              });
            } catch (e) {
              await seekPlayer(start);
            }
            if (aroundCutCancel) break;
          }
        } catch (e) {
          toast(t('msg.export-failed', { error: e }) + ' — ' + t('msg.export-retry'));
        } finally {
          if (isPlaying) {
            await invoke('player_play_pause').catch(e => reportInvokeError('player_play_pause', e));
            isPlaying = false;
          }
          aroundCutRunning = false;
          aroundCutCancel = false;
          btnAroundCut.classList.remove('active');
          await invoke('player_clear_window').catch(e => reportInvokeError('player_clear_window', e));
          await refreshState();
        }
      });
    }

    updateDurationCounter();

/* ============================================================
   MERGE PAGE FEATURE
   ============================================================ */
    let mergeClips = []; // [{path, name, duration}]
    const mergePage = document.getElementById('merge-page');
    const mergeList = document.getElementById('merge-list');
    const mergeEmpty = document.getElementById('merge-empty');

    function moveMergeClip(idx, direction) {
      const target = idx + direction;
      if (idx < 0 || idx >= mergeClips.length || target < 0 || target >= mergeClips.length) return;
      const [moved] = mergeClips.splice(idx, 1);
      mergeClips.splice(target, 0, moved);
      renderMergeList();
    }

    function renderMergeList() {
      if (!mergeList) return;
      mergeList.innerHTML = '';
      mergeClips.forEach((c, idx) => {
        const div = document.createElement('div');
        div.className = 'merge-item';
        div.setAttribute('draggable', 'true');
        div.dataset.mergeIndex = idx;
        div.innerHTML = `
          <div class="merge-index">${idx + 1}</div>
          <div class="merge-name" title="${escHtml(c.name)}"><bdi>${escHtml(c.name)}</bdi></div>
          <div class="merge-actions">
            <button class="merge-btn merge-move-up" data-index="${idx}" aria-label="${t('btn.moveUp')}" ${idx === 0 ? 'disabled' : ''}>↑</button>
            <button class="merge-btn merge-move-down" data-index="${idx}" aria-label="${t('btn.moveDown')}" ${idx === mergeClips.length - 1 ? 'disabled' : ''}>↓</button>
            <button class="merge-btn merge-remove" data-index="${idx}">${t('btn.remove')}</button>
          </div>
        `;
        applyI18n(div);
        div.querySelector('.merge-move-up')?.addEventListener('click', () => moveMergeClip(idx, -1));
        div.querySelector('.merge-move-down')?.addEventListener('click', () => moveMergeClip(idx, 1));
        div.querySelector('.merge-remove')?.addEventListener('click', () => {
          mergeClips.splice(idx, 1);
          renderMergeList();
        });
        // Drag & drop reorder
        div.addEventListener('dragstart', (e) => {
          e.dataTransfer.effectAllowed = 'move';
          e.dataTransfer.setData('text/plain', idx.toString());
          div.classList.add('is-dragging');
        });
        div.addEventListener('dragend', () => div.classList.remove('is-dragging'));
        div.addEventListener('dragover', (e) => { e.preventDefault(); div.classList.add('drag-over'); });
        div.addEventListener('dragleave', () => div.classList.remove('drag-over'));
        div.addEventListener('drop', (e) => {
          e.preventDefault();
          div.classList.remove('drag-over');
          const from = parseInt(e.dataTransfer.getData('text/plain'), 10);
          if (isNaN(from) || from === idx) return;
          const [moved] = mergeClips.splice(from, 1);
          mergeClips.splice(idx, 0, moved);
          renderMergeList();
        });
        mergeList.appendChild(div);
      });
      if (mergeEmpty) mergeEmpty.style.display = mergeClips.length === 0 ? 'block' : 'none';
    }

    on('btn-show-merge', 'click', async () => {
      // Best-effort: leaving fullscreen must not block opening the merge
      // page if mpv rejects the call.
      try { await invoke('player_set_fullscreen', { fullscreen: false }); }
      catch (err) { reportInvokeError('player_set_fullscreen', err); }
      document.getElementById('app').style.display = 'none';
      mergePage.style.display = 'block';
      renderMergeList();
    });

    on('btn-back-merge', 'click', async () => {
      mergePage.style.display = 'none';
      const app = document.getElementById('app');
      app.style.removeProperty('display');
      scheduleSync();
    });

    on('btn-merge-add', 'click', async () => {
      const paths = await invoke('open_video_files_dialog');
      if (!paths || paths.length === 0) return;
      for (const path of paths) {
        const name = path.split('/').pop() || path.split('\\').pop();
        // Try to get duration via probe command if available, fallback 0
        let duration = 0;
        try {
          duration = await invoke('media_probe_duration', { path });
        } catch (e) { /* probe not available */ }
        if (duration > 0) {
          mergeClips.push({ path, name, duration });
        } else {
          toast(t('msg.duration-failed', { name }));
        }
      }
      renderMergeList();
      toast(t('msg.merge-added'));
    });

    on('btn-merge-export', 'click', async () => {
      if (exportInProgress) { toast(t('msg.export-busy')); return; }
      if (mergeClips.length < 2) { toast(t('msg.merge-empty')); return; }
      const path = await resolveExportDest();
      if (!path) return;
      const encoderPref = document.getElementById('export-encoder')?.value || 'x264';
      const qualityPreset = document.getElementById('export-preset')?.value || 'fast';
      const clips = mergeClips.map((c, i) => ({
        id: i + 1,
        path: c.path,
        segments: [{ start: 0, end: c.duration || 0 }],
      }));
      const edl = buildEdl({
        clips,
        mode: encoderPref === 'copy' ? 'stream-copy' : 'reencode',
        preset: qualityPreset,
        destination: path,
      });
      try {
      setExportBusy(true, 'merge');
        startExportPoll();
        await invoke('project_export', {
          edlJson: JSON.stringify(edl),
          outputPath: path,
          encoderPref: encoderPref,
          qualityPreset: qualityPreset,
        });
        stopExportPoll();
        toast(t('msg.merge-exported'));
        mergePage.style.display = 'none';
        const app = document.getElementById('app');
        app.style.removeProperty('display');
        scheduleSync();
      } catch (e) { toast(t('msg.merge-failed', { error: e })); }
      finally { stopExportPoll(); setExportBusy(false); }
    });

    /* ============================================================
       CONVERT TS TO MP4 FEATURE — كل ملف TS يُصدَّر إلى MP4 مستقل باسم مخصص
       ============================================================ */
    let convertClips = []; // [{path, name, duration, outputName}]
    let convertOutputDir = null;
    const convertPage = document.getElementById('convert-page');
    const convertList = document.getElementById('convert-list');
    const convertEmpty = document.getElementById('convert-empty');
     let convertingConvertIndex = null;
     let convertCancelRequested = false;
     let convertStartMs = 0;

    function renderConvertList() {
      if (!convertList) return;
      convertList.innerHTML = '';
      convertClips.forEach((c, idx) => {
        const div = document.createElement('div');
        div.className = 'convert-item';
        div.dataset.convertIndex = idx;
        const defaultOutput = (c.name || 'output').replace(/\.ts$/i, '.mp4');
       const outputName = c.outputName || defaultOutput;
       const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
       const baseDir = convertOutputDir || srcDir || '.';
       const safeBase = sanitizeSegmentName(outputName) || 'output.mp4';
       const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
       const outPathPreview = String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName;
       div.innerHTML = `
          <div class="convert-index">${idx + 1}</div>
          <span class="convert-status pending" aria-hidden="true"></span>
          <div class="convert-name" title="${escHtml(c.name)}"><bdi>${escHtml(c.name)}</bdi></div>
          <div class="convert-duration" title="${c.duration ? formatSeconds(c.duration) : '—'}">${c.duration ? formatSeconds(c.duration) : '—'}</div>
           <div class="convert-output">
             <input type="text" value="${escHtml(outputName)}" placeholder="output.mp4" data-index="${idx}" />
           </div>
           <div class="convert-outpath" title="${escHtml(outPathPreview)}" style="font-size:0.75em;opacity:0.7;max-width:180px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escHtml(outPathPreview)}</div>
           <div class="convert-progress-wrap" style="flex:0 0 auto;min-width:110px;display:none;">
             <progress class="convert-item-progress" value="0" max="100" style="width:100%;height:6px;border-radius:3px;background:var(--bg);border:1px solid var(--border);"></progress>
             <span class="convert-pct" style="font-size:0.7em;">0%</span>
             <span class="convert-eta" style="font-size:0.7em;margin-left:6px;"></span>
           </div>
          <div class="convert-actions">
            <button class="convert-btn convert-convert-item" data-index="${idx}" title="${t('msg.convertItemTitle')}">${t('btn.convertItem')}</button>
            <button class="convert-btn convert-cancel-item" data-index="${idx}" style="display:none;" title="${t('btn.cancel')}">${t('btn.cancel')}</button>
            <button class="convert-btn convert-remove" data-index="${idx}">${t('btn.convertRemove')}</button>
          </div>
        `;
        applyI18n(div);
         div.querySelector('.convert-output input')?.addEventListener('input', (e) => {
           const i = parseInt(e.target.dataset.index, 10);
           if (isNaN(i)) return;
           const val = e.target.value.trim();
           convertClips[i].outputName = val;
           const c = convertClips[i];
           const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
           const baseDir = convertOutputDir || srcDir || '.';
           const safeBase = sanitizeSegmentName(val || 'output.mp4') || 'output.mp4';
           const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
           const outPath = (String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName).toLowerCase();
           const outPathEl = div?.querySelector('.convert-outpath');
           if (outPathEl) {
             outPathEl.textContent = outPath;
             outPathEl.title = outPath;
           }
         });
        div.querySelector('.convert-convert-item')?.addEventListener('click', async () => {
          const i = parseInt(div.dataset.convertIndex, 10);
          if (isNaN(i)) return;
          await convertSingleItem(i);
        });
        div.querySelector('.convert-cancel-item')?.addEventListener('click', () => {
          const i = parseInt(div.dataset.convertIndex, 10);
          if (isNaN(i)) return;
          convertCancelRequested = true;
          const btn = div.querySelector('.convert-cancel-item');
          if (btn) { btn.disabled = true; btn.textContent = t('btn.cancel'); }
          invoke('project_export_cancel').catch(() => {});
        });
         div.querySelector('.convert-remove')?.addEventListener('click', () => {
           if (exportInProgress) { toast(t('msg.export-busy')); return; }
           convertClips.splice(idx, 1);
          renderConvertList();
        });
        convertList.appendChild(div);
      });
      if (convertEmpty) convertEmpty.style.display = convertClips.length === 0 ? 'block' : 'none';
    }
    window.renderConvertList = renderConvertList;

    on('btn-convert-folder', 'click', async () => {
      try {
        const dir = await invoke('open_folder_dialog');
        if (dir) {
          convertOutputDir = dir;
          const el = document.getElementById('convert-output-dir');
          if (el) el.textContent = dir;
          toast(t('msg.convert-choose-folder') + ': ' + dir);
        }
      } catch (e) { reportInvokeError('open_folder_dialog', e); }
    });

    function updateConvertItemStatus(index, status) {
      const item = convertList?.children[index];
      if (!item) return;
      const badge = item.querySelector('.convert-status');
      if (!badge) return;
      badge.className = 'convert-status';
      badge.classList.add(status);
      badge.setAttribute('aria-label', t('status.convert-' + status));
    }

    on('btn-show-convert', 'click', async () => {
      try { await invoke('player_set_fullscreen', { fullscreen: false }); }
      catch (err) { reportInvokeError('player_set_fullscreen', err); }
      document.getElementById('app').style.display = 'none';
      convertPage.style.display = 'block';
      renderConvertList();
    });

    on('btn-back-convert', 'click', async () => {
      if (!exportInProgress) {
        // Drop any stale per-item progress state so the next visit starts
        // clean instead of showing a half-filled bar from a previous run.
        convertingConvertIndex = null;
        document.querySelectorAll('.convert-progress-wrap').forEach((el) => { el.style.display = 'none'; });
        document.querySelectorAll('.convert-item-progress').forEach((el) => { el.value = 0; });
        document.querySelectorAll('.convert-pct').forEach((el) => { el.textContent = '0%'; });
      }
      convertPage.style.display = 'none';
      const app = document.getElementById('app');
      app.style.removeProperty('display');
      scheduleSync();
    });

    on('btn-convert-add', 'click', async () => {
      const paths = await invoke('open_video_files_dialog');
      if (!paths || paths.length === 0) return;
      for (const path of paths) {
        const name = path.split('/').pop() || path.split('\\').pop();
        let duration = 0;
        try {
          duration = await invoke('media_probe_duration', { path });
        } catch (e) { /* probe not available */ }
        if (duration > 0) {
          const stem = name.replace(/\.[^.]*$/, '');
          const defaultOutput = stem + '.mp4';
          convertClips.push({ path, name, duration, outputName: defaultOutput });
        } else {
          toast(t('msg.duration-failed', { name }));
        }
      }
      renderConvertList();
      toast(t('msg.convert-added'));
    });
    async function convertSingleItem(idx) {
      if (exportInProgress) { toast(t('msg.export-busy')); return; }
      const c = convertClips[idx];
      if (!c) return;
      if (!c.outputName || !c.outputName.trim()) {
        toast(t('msg.convert-output-required', { name: c.name }));
        return;
      }

      // Output folder: user-selected folder if provided, else source file folder
      const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
      const baseDir = convertOutputDir || srcDir || '.';
      const safeBase = sanitizeSegmentName(c.outputName) || 'output.mp4';
      const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
      const outPath = String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName;
       const srcNorm = String(c.path).replace(/\\/g, '/').toLowerCase();
       const outNorm = String(outPath).replace(/\\/g, '/').toLowerCase();
       if (outNorm === srcNorm) {
         toast(t('msg.convert-failed', { error: 'output path must differ from source' }));
         return;
       }

      const encoderPref = document.getElementById('convert-encoder')?.value || 'copy';
      const qualityPreset = document.getElementById('convert-preset')?.value || 'fast';
      const clips = [{
        id: 1,
        path: c.path,
        segments: [{ start: 0, end: c.duration || 0 }],
      }];
      const edl = buildEdl({
        clips,
        mode: encoderPref === 'copy' ? 'stream-copy' : 'reencode',
        preset: qualityPreset,
        container: 'mp4',
        destination: outPath,
      });

       convertingConvertIndex = idx;
       convertCancelRequested = false;
       convertStartMs = Date.now();
      const item = convertList?.children[idx];
      // Disable every per-item convert button while an export is in flight so
      // a second click cannot start a concurrent export (which the backend
      // guard would reject silently from the user's point of view).
      document.querySelectorAll('.convert-convert-item').forEach((b) => { b.disabled = true; });
      if (item) {
        const progWrap = item.querySelector('.convert-progress-wrap');
        const cancelBtn = item.querySelector('.convert-cancel-item');
        const convertBtn = item.querySelector('.convert-convert-item');
        if (progWrap) progWrap.style.display = 'block';
        if (cancelBtn) { cancelBtn.style.display = 'inline-block'; cancelBtn.disabled = false; cancelBtn.textContent = t('btn.cancel'); }
        if (convertBtn) convertBtn.disabled = true;
      }
      updateConvertItemStatus(idx, 'converting');
      setExportBusy(true, 'convert');
      startExportPoll();

      try {
        await invoke('project_export', {
          edlJson: JSON.stringify(edl),
          outputPath: outPath,
          encoderPref: encoderPref,
          qualityPreset: qualityPreset,
        });
         if (!convertCancelRequested) {
           try { await invoke('media_probe_duration', { path: outPath }); } catch (e) { console.warn('post-export probe failed (non-fatal):', e); }
           updateConvertItemStatus(idx, 'done');
           const bar = item?.querySelector('.convert-item-progress');
           if (bar) bar.value = 100;
           toast(t('msg.convert-complete', { done: 1, total: 1 }));
        } else {
          updateConvertItemStatus(idx, 'cancelled');
          toast(t('msg.convert-cancelled'));
        }
      } catch (e) {
        if (convertCancelRequested) {
          updateConvertItemStatus(idx, 'cancelled');
          toast(t('msg.convert-cancelled'));
        } else {
          updateConvertItemStatus(idx, 'failed');
          toast(t('msg.convert-failed', { error: e }));
        }
      } finally {
        stopExportPoll();
        setExportBusy(false);
        if (item) {
          const progWrap = item.querySelector('.convert-progress-wrap');
          const cancelBtn = item.querySelector('.convert-cancel-item');
          const convertBtn = item.querySelector('.convert-convert-item');
          if (progWrap) progWrap.style.display = 'none';
          if (cancelBtn) cancelBtn.style.display = 'none';
          if (convertBtn) convertBtn.disabled = false;
        }
        // Re-enable per-item convert buttons now that the export finished.
        document.querySelectorAll('.convert-convert-item').forEach((b) => { b.disabled = false; });
        convertingConvertIndex = null;
        convertCancelRequested = false;
      }
    }

    /* ============================================================
       SPLIT VIDEO FEATURE
       ============================================================ */
    let splitSegments = [];
    function renderSplitList() {
      const list = document.getElementById('split-list');
      if (!list) return;
      list.innerHTML = '';
      splitSegments.forEach((sp, idx) => {
        const li = document.createElement('li');
        li.textContent = `${formatSeconds(sp.start)} - ${formatSeconds(sp.end)} -> ${sp.name}`;
        const btn = document.createElement('button');
        btn.textContent = '\u00d7';
        btn.addEventListener('click', () => { splitSegments.splice(idx, 1); renderSplitList(); });
        li.appendChild(btn);
        list.appendChild(li);
      });
    }
    document.getElementById('btn-add-split')?.addEventListener('click', () => {
      if (!currentFile) { toast(t('msg.no-video')); return; }
      const s = parseSeconds(document.getElementById('split-from').value);
      const e = parseSeconds(document.getElementById('split-to').value);
      const name = document.getElementById('split-name').value.trim();
      if (!duration || e <= s || e > duration) { toast(t('msg.invalid-range')); return; }
      if (!name) { toast(t('msg.enterOutputName')); return; }
      splitSegments.push({ start: s, end: e, name });
      renderSplitList();
    });
    document.getElementById('btn-split-export')?.addEventListener('click', async () => {
      if (exportInProgress) { toast(t('msg.export-busy')); return; }
      if (!currentFile || splitSegments.length === 0) { toast(t('msg.no-delete-ranges')); return; }
      const dir = String(currentFile).replace(/\\/g, '/').replace(/[^\/]*$/, '');
      const segs = splitSegments.map(sp => ({ start: sp.start, end: sp.end, output_path: dir + sanitizeSegmentName(sp.name) }));
      setExportBusy(true, 'split');
      try {
        await invoke('split_video', { sourcePath: currentFile, segments: segs });
        toast(t('msg.splitExportComplete'));
      } catch (err) {
        toast(t('msg.export-failed', { error: err }) + ' — ' + t('msg.export-retry'));
      } finally {
        setExportBusy(false);
      }
    });

    init().catch((e) => { console.error('init failed', e); reportInvokeError('init', e); });
    
