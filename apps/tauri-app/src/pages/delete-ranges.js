import { on } from '../ui/feedback.js';

let ctx = null;
    let deleteRanges = []; // [{start, end}]
    let previewEdited = false;
    let aroundCutRunning = false;
    let aroundCutCancel = false;

export function updateDurationCounter() {
  if (!ctx) return;
      const el = document.getElementById('ctx.getDuration()-counter');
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
      const out = Math.max(0, (ctx.getDuration() || 0) - removed);
      el.textContent = ctx.t('label.durationCounter', { original: ctx.formatTime(ctx.getDuration() || 0, ctx.getUseArabicDigits()), output: ctx.formatTime(out, ctx.getUseArabicDigits()) });
    }

    const delFromInput = document.getElementById('del-from');
    const delToInput = document.getElementById('del-to');
    const delRangesList = document.getElementById('delete-ranges-list');
    const delExportBtn = document.getElementById('btn-export-deleted');

export function formatSeconds(sec) { return ctx.formatDuration(sec, ctx.getUseArabicDigits()); }


    // Visualize deleted ranges on the timeline bar: hatched blocks in the
    // overlay layer plus edge ticks in the markers layer. Positions are
    // percentages of the *current file* ctx.getDuration(), mirrored in RTL.
    let deleteMarkersSignature = '';
export function renderDeleteRangeMarkers() {
  if (!ctx) return;
      const overlay = document.getElementById('deleted-overlay');
      const markers = document.getElementById('timeline-markers');
      if (!overlay || !markers) return;
      const sig = `${ctx.getDuration()}|${deleteRanges.map(r => `${r.start}-${r.end}`).join(',')}|${document.documentElement.dir}`;
      if (sig === deleteMarkersSignature) return;
      deleteMarkersSignature = sig;
      overlay.innerHTML = '';
      markers.innerHTML = '';
      if (!ctx.getDuration() || ctx.getDuration() <= 0 || deleteRanges.length === 0) return;
      const rtl = document.documentElement.dir === 'rtl';
      for (const r of deleteRanges) {
        const s = Math.max(0, Math.min(100, (r.start / ctx.getDuration()) * 100));
        const e = Math.max(s, Math.min(100, (r.end / ctx.getDuration()) * 100));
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

export function renderDeleteRanges() {
  if (!ctx) return;
      renderDeleteRangeMarkers();
      if (!delRangesList) return;
      delRangesList.innerHTML = '';
      deleteRanges.forEach((r, idx) => {
        const li = document.createElement('li');
        const span = document.createElement('span');
        span.textContent = `${ctx.formatSeconds(r.start)} - ${ctx.formatSeconds(r.end)}`;
        const btn = document.createElement('button');
        btn.className = 'del-range-remove';
        btn.dataset.index = String(idx);
        btn.textContent = '\u00d7';
        btn.setAttribute('aria-label', ctx.t('btn.remove'));
        btn.addEventListener('click', () => {
          deleteRanges.splice(idx, 1);
          renderDeleteRanges();
          ctx.toast(ctx.t('msg.delete-ranges-removed'));
        });
        li.appendChild(span);
        li.appendChild(btn);
        delRangesList.appendChild(li);
      });
      updateDurationCounter();
    }


export function initDeleteRangesPage(c) {
  ctx = c;
    on('btn-add-delete-range', 'click', async () => {
      if (!ctx.getCurrentFile() || String(ctx.getCurrentFile()).trim() === '') { ctx.toast(ctx.t('msg.no-video')); return; }
      const s = ctx.parseSeconds(delFromInput.value);
      const e = ctx.parseSeconds(delToInput.value);
      if (!ctx.getDuration() || e <= s || e > ctx.getDuration()) { ctx.toast(ctx.t('msg.invalid-range')); return; }
      deleteRanges.push({ start: s, end: e });
      deleteRanges.sort((a, b) => a.start - b.start);
      renderDeleteRanges();
      delFromInput.value = '';
      delToInput.value = '';
      ctx.toast(ctx.t('msg.delete-ranges-added'));
    });

    if (delExportBtn) {
       delExportBtn.addEventListener('click', async () => {
         if (ctx.isExportInProgress()) { ctx.toast(ctx.t('msg.export-busy')); return; }
         console.log('[DeleteExport] ctx.getCurrentFile()=', ctx.getCurrentFile(), 'ctx.getDuration()=', ctx.getDuration(), 'ranges=', deleteRanges.length);
         if (!ctx.getCurrentFile() || String(ctx.getCurrentFile()).trim() === '') { ctx.toast(ctx.t('msg.no-video')); return; }
         if (!ctx.getDuration() || ctx.getDuration() <= 0) { ctx.toast(ctx.t('msg.invalid-duration')); return; }
         if (deleteRanges.length === 0) { ctx.toast(ctx.t('msg.no-delete-ranges')); return; }
         try {
           const path = await ctx.resolveExportDest();
           if (!path) return;
       const encoderPref = document.getElementById('convert-encoder')?.value || 'copy';
       const qualityPreset = document.getElementById('convert-preset')?.value || 'fast';
      ctx.setExportBusy(true, 'delete-ranges');
           ctx.startExportPoll();
           const ranges = deleteRanges.map(r => [r.start, r.end]);
           await ctx.invoke('project_export_delete_ranges', {
             sourcePath: ctx.getCurrentFile(),
             duration: ctx.getDuration() || 0,
             deleteRanges: ranges,
             outputPath: path,
             encoderPref: encoderPref,
             qualityPreset: qualityPreset,
           });
           const name = path.split('/').pop() || path.split('\\').pop();
           const encoder = await ctx.exportEncoderLabel();
           ctx.toast(ctx.t('msg.export-complete', { name }) + (encoder ? ' \u2022 ' + encoder : ''));
         } catch (e) {
           ctx.stopExportPoll();
           ctx.toast(ctx.t('msg.export-failed', { error: e }) + ' — ' + ctx.t('msg.export-retry'));
         } finally {
           ctx.stopExportPoll();
           ctx.setExportBusy(false);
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
        ctx.toast(previewEdited ? ctx.t('msg.preview-edited') : ctx.t('msg.preview-original'));
      });
    }

    // ---- Preview around cut: play 3s before/after each cut boundary ----
    const btnAroundCut = document.getElementById('btn-preview-around-cut');
    if (btnAroundCut) {
      btnAroundCut.addEventListener('click', async () => {
        if (aroundCutRunning) { aroundCutCancel = true; ctx.invoke('player_clear_window').catch(e => ctx.reportInvokeError('player_clear_window', e)); return; }
        if (!ctx.getCurrentFile() || !ctx.getDuration()) { ctx.toast(ctx.t('msg.no-video')); return; }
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
        if (merged.length === 0) { ctx.toast(ctx.t('msg.no-cuts')); return; }
        // Kept intervals = complement of deleted ranges.
        const kept = [];
        let cursor = 0;
        for (const r of merged) {
          if (r.start > cursor) kept.push({ start: cursor, end: r.start });
          cursor = Math.max(cursor, r.end);
        }
        if (cursor < ctx.getDuration()) kept.push({ start: cursor, end: ctx.getDuration() });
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
        if (segments.length === 0) { ctx.toast(ctx.t('msg.no-cuts')); return; }
        aroundCutRunning = true;
        aroundCutCancel = false;
        btnAroundCut.classList.add('active');
        btnAroundCut.disabled = false;
        ctx.toast(ctx.t('msg.previewing-cuts'));
        try {
          if (!ctx.getIsPlaying()) {
            await ctx.invoke('player_play_pause').catch(e => ctx.reportInvokeError('player_play_pause', e));
            ctx.setIsPlaying(true);
          }
          for (const seg of segments) {
            if (aroundCutCancel) break;
            const start = seg.start;
            const end = seg.end;
            ctx.acquireSeekLock(start);
            ctx.setCurrentDisplayTime(start);
            try {
              const gen = await ctx.invoke('player_play_window', { start, end });
              await new Promise((resolve) => {
                let finished = false;
                const finish = () => { if (!finished) { finished = true; resolve(); } };
                const maxMs = Math.max(1000, Math.ceil(((end - start) + 2) * 1000));
                const to = setTimeout(finish, maxMs);
                const cancelCheck = setInterval(() => { if (aroundCutCancel) { clearTimeout(to); finish(); } }, 100);
                setTimeout(() => clearInterval(cancelCheck), maxMs + 50);
                (async () => {
                  try {
                    const unlisten = await ctx.listen('preview-window-ended', (e) => {
                      const p = e && e.payload;
                      const g = (p && typeof p === 'object') ? p.generation : p;
                      if (g === gen) { clearTimeout(to); finish(); }
                    });
                    setTimeout(() => { try { unlisten(); } catch (err) {} }, maxMs + 100);
                  } catch (err) { /* ignore */ }
                })();
              });
            } catch (e) {
              await ctx.seekPlayer(start);
            }
            if (aroundCutCancel) break;
          }
        } catch (e) {
          ctx.toast(ctx.t('msg.export-failed', { error: e }) + ' — ' + ctx.t('msg.export-retry'));
        } finally {
          if (ctx.getIsPlaying()) {
            await ctx.invoke('player_play_pause').catch(e => ctx.reportInvokeError('player_play_pause', e));
            ctx.setIsPlaying(false);
          }
          aroundCutRunning = false;
          aroundCutCancel = false;
          btnAroundCut.classList.remove('active');
          await ctx.invoke('player_clear_window').catch(e => ctx.reportInvokeError('player_clear_window', e));
          await ctx.refreshState();
        }
      });
    }

    updateDurationCounter();


}

export function getDeleteRanges() { return deleteRanges; }
export function setDeleteRanges(v) { deleteRanges = Array.isArray(v) ? v : []; }
export function getPreviewEdited() { return previewEdited; }
export function setPreviewEdited(v) { previewEdited = !!v; }

export function getAroundCutRunning() { return aroundCutRunning; }
export function setAroundCutRunning(v) { aroundCutRunning = v; }
export function getAroundCutCancel() { return aroundCutCancel; }
export function setAroundCutCancel(v) { aroundCutCancel = v; }
