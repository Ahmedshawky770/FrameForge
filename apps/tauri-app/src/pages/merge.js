// Merge page feature (extracted from main.js)
import { on } from '../ui/feedback.js';

let mergeClips = [];
let ctx = null;
let mergePage = null;
let mergeList = null;
let mergeEmpty = null;

export function getMergeClips() { return mergeClips; }
export function setMergeClips(clips) { mergeClips = Array.isArray(clips) ? clips : []; }

export function renderMergeList() {
  if (!mergeList) return;
  mergeList.innerHTML = '';
  mergeClips.forEach((c, idx) => {
    const div = document.createElement('div');
    div.className = 'merge-item';
    div.setAttribute('draggable', 'true');
    div.dataset.mergeIndex = idx;
    div.innerHTML = `
      <div class="merge-index">${idx + 1}</div>
      <div class="merge-name" title="${ctx.escHtml(c.name)}"><bdi>${ctx.escHtml(c.name)}</bdi></div>
      <div class="merge-actions">
        <button class="merge-btn merge-move-up" data-index="${idx}" aria-label="${ctx.t('btn.moveUp')}" ${idx === 0 ? 'disabled' : ''}>↑</button>
        <button class="merge-btn merge-move-down" data-index="${idx}" aria-label="${ctx.t('btn.moveDown')}" ${idx === mergeClips.length - 1 ? 'disabled' : ''}>↓</button>
        <button class="merge-btn merge-remove" data-index="${idx}">${ctx.t('btn.remove')}</button>
      </div>
    `;
    ctx.applyI18n(div);
    div.querySelector('.merge-move-up')?.addEventListener('click', () => moveMergeClip(idx, -1));
    div.querySelector('.merge-move-down')?.addEventListener('click', () => moveMergeClip(idx, 1));
    div.querySelector('.merge-remove')?.addEventListener('click', () => {
      mergeClips.splice(idx, 1);
      renderMergeList();
    });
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

function moveMergeClip(idx, direction) {
  const target = idx + direction;
  if (idx < 0 || idx >= mergeClips.length || target < 0 || target >= mergeClips.length) return;
  const [moved] = mergeClips.splice(idx, 1);
  mergeClips.splice(target, 0, moved);
  renderMergeList();
}

export function initMergePage(c) {
  ctx = c;
  mergePage = document.getElementById('merge-page');
  mergeList = document.getElementById('merge-list');
  mergeEmpty = document.getElementById('merge-empty');

  on('btn-show-merge', 'click', async () => {
    try { await ctx.invoke('player_set_fullscreen', { fullscreen: false }); }
    catch (err) { ctx.reportInvokeError('player_set_fullscreen', err); }
    document.getElementById('app').style.display = 'none';
    mergePage.style.display = 'block';
    renderMergeList();
  });

  on('btn-back-merge', 'click', async () => {
    mergePage.style.display = 'none';
    const app = document.getElementById('app');
    app.style.removeProperty('display');
    ctx.scheduleSync();
  });

  on('btn-merge-add', 'click', async () => {
    const paths = await ctx.invoke('open_video_files_dialog');
    if (!paths || paths.length === 0) return;
    for (const path of paths) {
      const name = path.split('/').pop() || path.split('\\').pop();
      let duration = 0;
      try {
        duration = await ctx.invoke('media_probe_duration', { path });
      } catch (e) { /* probe not available */ }
      if (duration > 0) {
        mergeClips.push({ path, name, duration });
      } else {
        ctx.toast(ctx.t('msg.duration-failed', { name }));
      }
    }
    renderMergeList();
    ctx.toast(ctx.t('msg.merge-added'));
  });

  on('btn-merge-export', 'click', async () => {
    if (ctx.isExportInProgress()) { ctx.toast(ctx.t('msg.export-busy')); return; }
    if (mergeClips.length < 2) { ctx.toast(ctx.t('msg.merge-empty')); return; }
    const path = await ctx.resolveExportDest();
    if (!path) return;
    const encoderPref = document.getElementById('export-encoder')?.value || 'x264';
    const qualityPreset = document.getElementById('export-preset')?.value || 'fast';
    const clips = mergeClips.map((c, i) => ({
      id: i + 1,
      path: c.path,
      segments: [{ start: 0, end: c.duration || 0 }],
    }));
    const edl = ctx.buildEdl({
      clips,
      mode: encoderPref === 'copy' ? 'stream-copy' : 'reencode',
      preset: qualityPreset,
      destination: path,
    });
    try {
      ctx.setExportBusy(true, 'merge');
      ctx.startExportPoll();
      await ctx.invoke('project_export', {
        edlJson: JSON.stringify(edl),
        outputPath: path,
        encoderPref: encoderPref,
        qualityPreset: qualityPreset,
      });
      ctx.stopExportPoll();
      ctx.toast(ctx.t('msg.merge-exported'));
      mergePage.style.display = 'none';
      const app = document.getElementById('app');
      app.style.removeProperty('display');
      ctx.scheduleSync();
    } catch (e) { ctx.toast(ctx.t('msg.merge-failed', { error: e })); }
    finally { ctx.stopExportPoll(); ctx.setExportBusy(false); }
  });
}
