// Split video feature (extracted from main.js)
let splitSegments = [];
let ctx = null;

export function getSplitSegments() { return splitSegments; }
export function setSplitSegments(v) { splitSegments = Array.isArray(v) ? v : []; }

export function renderSplitList() {
  const list = document.getElementById('split-list');
  if (!list) return;
  list.innerHTML = '';
  splitSegments.forEach((sp, idx) => {
    const li = document.createElement('li');
    li.textContent = `${ctx.formatSeconds(sp.start)} - ${ctx.formatSeconds(sp.end)} -> ${sp.name}`;
    const btn = document.createElement('button');
    btn.textContent = '\u00d7';
    btn.addEventListener('click', () => { splitSegments.splice(idx, 1); renderSplitList(); });
    li.appendChild(btn);
    list.appendChild(li);
  });
}

export function initSplitPage(c) {
  ctx = c;
  const addBtn = document.getElementById('btn-add-split');
  const exportBtn = document.getElementById('btn-split-export');
  if (addBtn) addBtn.addEventListener('click', () => {
    if (!ctx.getCurrentFile()) { ctx.toast(ctx.t('msg.no-video')); return; }
    const s = ctx.parseSeconds(document.getElementById('split-from').value);
    const e = ctx.parseSeconds(document.getElementById('split-to').value);
    const name = document.getElementById('split-name').value.trim();
    const dur = ctx.getDuration();
    if (!dur || e <= s || e > dur) { ctx.toast(ctx.t('msg.invalid-range')); return; }
    if (!name) { ctx.toast(ctx.t('msg.enterOutputName')); return; }
    splitSegments.push({ start: s, end: e, name });
    renderSplitList();
  });
  if (exportBtn) exportBtn.addEventListener('click', async () => {
    if (ctx.isExportInProgress()) { ctx.toast(ctx.t('msg.export-busy')); return; }
    if (!ctx.getCurrentFile() || splitSegments.length === 0) { ctx.toast(ctx.t('msg.no-delete-ranges')); return; }
    const dir = String(ctx.getCurrentFile()).replace(/\\/g, '/').replace(/[^\/]*$/, '');
    const segs = splitSegments.map(sp => ({ start: sp.start, end: sp.end, output_path: dir + ctx.sanitizeSegmentName(sp.name) }));
    ctx.setExportBusy(true, 'split');
    try {
      await ctx.invoke('split_video', { sourcePath: ctx.getCurrentFile(), segments: segs });
      ctx.toast(ctx.t('msg.splitExportComplete'));
    } catch (err) {
      ctx.toast(ctx.t('msg.export-failed', { error: err }) + ' — ' + ctx.t('msg.export-retry'));
    } finally {
      ctx.setExportBusy(false);
    }
  });
}
