import { on } from '../ui/feedback.js';

let ctx = null;
let convertClips = [];
let convertOutputDir = null;
let convertPage = null;
let convertList = null;
let convertEmpty = null;
let convertingConvertIndex = null;
let convertCancelRequested = false;
let convertStartMs = 0;


export function renderConvertList() {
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
       const safeBase = ctx.sanitizeSegmentName(outputName) || 'output.mp4';
       const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
       const outPathPreview = String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName;
       div.innerHTML = `
          <div class="convert-index">${idx + 1}</div>
          <span class="convert-status pending" aria-hidden="true"></span>
          <div class="convert-name" title="${ctx.escHtml(c.name)}"><bdi>${ctx.escHtml(c.name)}</bdi></div>
          <div class="convert-duration" title="${c.duration ? ctx.formatSeconds(c.duration) : '—'}">${c.duration ? ctx.formatSeconds(c.duration) : '—'}</div>
           <div class="convert-plan" style="font-size:0.7em;opacity:0.75;max-width:260px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;" title="${ctx.escHtml(c.plan||'')}">${ctx.escHtml(c.plan||'')}</div>
           <div class="convert-output">
             <input type="text" value="${ctx.escHtml(outputName)}" placeholder="output.mp4" data-index="${idx}" />
           </div>
           <div class="convert-outpath" title="${ctx.escHtml(outPathPreview)}" style="font-size:0.75em;opacity:0.7;max-width:180px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${ctx.escHtml(outPathPreview)}</div>
           <div class="convert-result" style="font-size:0.7em;opacity:0.8;max-width:220px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;"></div>
           <div class="convert-progress-wrap" style="flex:0 0 auto;min-width:110px;display:none;">
             <progress class="convert-item-progress" value="0" max="100" style="width:100%;height:6px;border-radius:3px;background:var(--bg);border:1px solid var(--border);"></progress>
             <span class="convert-pct" style="font-size:0.7em;">0%</span>
             <span class="convert-eta" style="font-size:0.7em;margin-left:6px;"></span>
           </div>
          <div class="convert-actions">
            <button class="convert-btn convert-convert-item" data-index="${idx}" title="${ctx.t('msg.convertItemTitle')}">${ctx.t('btn.convertItem')}</button>
            <button class="convert-btn convert-cancel-item" data-index="${idx}" style="display:none;" title="${ctx.t('btn.cancel')}">${ctx.t('btn.cancel')}</button>
            <button class="convert-btn convert-remove" data-index="${idx}">${ctx.t('btn.convertRemove')}</button>
          </div>
        `;
        ctx.applyI18n(div);
         div.querySelector('.convert-output input')?.addEventListener('input', (e) => {
           const i = parseInt(e.target.dataset.index, 10);
           if (isNaN(i)) return;
           const val = e.target.value.trim();
           convertClips[i].outputName = val;
           const c = convertClips[i];
           const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
           const baseDir = convertOutputDir || srcDir || '.';
           const safeBase = ctx.sanitizeSegmentName(val || 'output.mp4') || 'output.mp4';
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
          if (btn) { btn.disabled = true; btn.textContent = ctx.t('btn.cancel'); }
          ctx.invoke('project_export_cancel').catch(() => {});
        });
         div.querySelector('.convert-remove')?.addEventListener('click', () => {
           if (ctx.isExportInProgress()) { ctx.toast(ctx.t('msg.export-busy')); return; }
           convertClips.splice(idx, 1);
          renderConvertList();
        });
        // Restore in-progress UI when re-rendering while an export is running,
        // so leaving/re-entering the page does not make it look unstarted.
        if (convertingConvertIndex === idx) {
          updateConvertItemStatus(idx, 'converting');
          const progWrap = div.querySelector('.convert-progress-wrap');
          const cancelBtn = div.querySelector('.convert-cancel-item');
          const convertBtn = div.querySelector('.convert-convert-item');
          if (progWrap) progWrap.style.display = 'block';
          if (cancelBtn) { cancelBtn.style.display = 'inline-block'; cancelBtn.disabled = false; cancelBtn.textContent = ctx.t('btn.cancel'); }
          if (convertBtn) convertBtn.disabled = true;
          document.querySelectorAll('.convert-convert-item').forEach((b) => { b.disabled = true; });
        }
        convertList.appendChild(div);
      });
      if (convertEmpty) convertEmpty.style.display = convertClips.length === 0 ? 'block' : 'none';
    }



function updateConvertItemStatus(index, status) {
      const item = convertList?.children[index];
      if (!item) return;
      const badge = item.querySelector('.convert-status');
      if (!badge) return;
      badge.className = 'convert-status';
      badge.classList.add(status);
      badge.setAttribute('aria-label', ctx.t('status.convert-' + status));
    }

async function convertSingleItem(idx) {
      if (ctx.isExportInProgress()) { ctx.toast(ctx.t('msg.export-busy')); return; }
      const c = convertClips[idx];
      if (!c) return;
      if (!c.outputName || !c.outputName.trim()) {
        ctx.toast(ctx.t('msg.convert-output-required', { name: c.name }));
        return;
      }

      // Output folder: user-selected folder if provided, else source file folder
      const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
      const baseDir = convertOutputDir || srcDir || '.';
      const safeBase = ctx.sanitizeSegmentName(c.outputName) || 'output.mp4';
      const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
      const outPath = String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName;
       const srcNorm = String(c.path).replace(/\\/g, '/').toLowerCase();
       const outNorm = String(outPath).replace(/\\/g, '/').toLowerCase();
       if (outNorm === srcNorm) {
         ctx.toast(ctx.t('msg.convert-failed', { error: 'output path must differ from source' }));
         return;
       }

      const encoderPref = document.getElementById('convert-encoder')?.value || 'copy';
      const qualityPreset = document.getElementById('convert-preset')?.value || 'fast';
      const clips = [{
        id: 1,
        path: c.path,
        segments: [{ start: 0, end: c.duration || 0 }],
      }];
      const edl = ctx.buildEdl({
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
        if (cancelBtn) { cancelBtn.style.display = 'inline-block'; cancelBtn.disabled = false; cancelBtn.textContent = ctx.t('btn.cancel'); }
        if (convertBtn) convertBtn.disabled = true;
      }
      updateConvertItemStatus(idx, 'converting');
      ctx.setExportBusy(true, 'convert');
      ctx.startExportPoll();

      try {
        await ctx.invoke('project_export', {
          edlJson: JSON.stringify(edl),
          outputPath: outPath,
          encoderPref: encoderPref,
          qualityPreset: qualityPreset,
        });
         if (!convertCancelRequested) {
           try { await ctx.invoke('media_probe_duration', { path: outPath }); } catch (e) { console.warn('post-export probe failed (non-fatal):', e); }
           updateConvertItemStatus(idx, 'done');
           const bar = item?.querySelector('.convert-item-progress');
           if (bar) bar.value = 100;
           try {
             const rep = await ctx.invoke('convert_last_report');
             const resEl = item?.querySelector('.convert-result');
             if (resEl) { resEl.textContent = rep; resEl.title = rep; }
           } catch (e) {}
           ctx.toast(ctx.t('msg.convert-complete', { done: 1, total: 1 }));
        } else {
          updateConvertItemStatus(idx, 'cancelled');
          ctx.toast(ctx.t('msg.convert-cancelled'));
        }
      } catch (e) {
        if (convertCancelRequested) {
          updateConvertItemStatus(idx, 'cancelled');
          ctx.toast(ctx.t('msg.convert-cancelled'));
        } else {
          updateConvertItemStatus(idx, 'failed');
          ctx.toast(ctx.t('msg.convert-failed', { error: e }));
        }
      } finally {
        ctx.stopExportPoll();
        ctx.setExportBusy(false);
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
         // convertCancelRequested intentionally NOT reset here: resetting it
         // would let the "convert all" loop advance to the next file after a
         // cancellation. It is reset at the start of the next convertSingleItem.
       }
    }

export function initConvertPage(c) {
  ctx = c;
  convertPage = document.getElementById('convert-page');
  convertList = document.getElementById('convert-list');
  convertEmpty = document.getElementById('convert-empty');

    on('btn-convert-folder', 'click', async () => {
      try {
        const dir = await ctx.invoke('open_folder_dialog');
        if (dir) {
          convertOutputDir = dir;
          const el = document.getElementById('convert-output-dir');
          if (el) el.textContent = dir;
          ctx.toast(ctx.t('msg.convert-choose-folder') + ': ' + dir);
        }
      } catch (e) { ctx.reportInvokeError('open_folder_dialog', e); }
    });



    on('btn-show-convert', 'click', async () => {
      try { await ctx.invoke('player_set_fullscreen', { fullscreen: false }); }
      catch (err) { ctx.reportInvokeError('player_set_fullscreen', err); }
      document.getElementById('app').style.display = 'none';
      convertPage.style.display = 'block';
      renderConvertList();
      if (ctx.isExportInProgress()) { ctx.startExportPoll(); }
    });

    on('btn-back-convert', 'click', async () => {
      if (!ctx.isExportInProgress()) {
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
      ctx.scheduleSync();
    });

    on('btn-convert-add', 'click', async () => {
      const paths = await ctx.invoke('open_video_files_dialog');
      if (!paths || paths.length === 0) return;
      for (const path of paths) {
        const name = path.split('/').pop() || path.split('\\').pop();
        let duration = 0;
        try {
          duration = await ctx.invoke('media_probe_duration', { path });
        } catch (e) { /* probe not available */ }
        if (duration > 0) {
          const stem = name.replace(/\.[^.]*$/, '');
          const defaultOutput = stem + '.mp4';
          let plan = '';
          try { plan = await ctx.invoke('convert_probe_plan', { path }); } catch (e) { plan = ''; }
          convertClips.push({ path, name, duration, outputName: defaultOutput, plan });
        } else {
          ctx.toast(ctx.t('msg.duration-failed', { name }));
        }
      }
      renderConvertList();
      ctx.toast(ctx.t('msg.convert-added'));
    });


    
     on('btn-convert-all', 'click', async () => {
       if (ctx.isExportInProgress()) { ctx.toast(ctx.t('msg.export-busy')); return; }
        if (convertClips.length === 0) { ctx.toast(ctx.t('msg.convert-empty')); return; }
        // Collision guard: two clips must not target the same output file.
        const seenOuts = new Set();
        for (const c of convertClips) {
          const srcDir = String(c.path).replace(/\\/g, '/').replace(/[^\/]*$/, '');
          const baseDir = convertOutputDir || srcDir || '.';
          const safeBase = ctx.sanitizeSegmentName(c.outputName || 'output.mp4') || 'output.mp4';
          const safeName = /\.mp4$/i.test(safeBase) ? safeBase : safeBase + '.mp4';
          const op = String(baseDir).replace(/\\/g, '/').replace(/\/$/, '') + '/' + safeName;
          const key = op.toLowerCase();
          if (seenOuts.has(key)) { ctx.toast(ctx.t('msg.convert-failed', { error: 'duplicate output path: ' + safeName })); return; }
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
          if (convertCancelRequested) break;
          const st = convertList?.children[i]?.querySelector('.convert-status');
         if (st?.classList.contains('done')) done += 1;
         if (allBar) allBar.value = ((i + 1) / convertClips.length) * 100;
       }
       if (!convertCancelRequested) {
         ctx.toast(ctx.t('msg.convert-complete', { done, total: convertClips.length }));
       } else {
         ctx.toast(ctx.t('msg.convert-cancelled'));
       }
     });


}

export function getConvertList() { return convertList; }
export function getConvertingConvertIndex() { return convertingConvertIndex; }
export function setConvertingConvertIndex(v) { convertingConvertIndex = v; }
export function getConvertStartMs() { return convertStartMs; }
export function setConvertStartMs(v) { convertStartMs = v; }
