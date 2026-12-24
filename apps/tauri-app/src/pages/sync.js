// A/V sync panel wiring (extracted from main.js). Core state/logic stays in main.js.
export function initSyncPage(ctx) {
  const elsAvEarlier = document.getElementById('btn-audio-earlier');
  const elsAvLater = document.getElementById('btn-audio-later');
  const elsAvReset = document.getElementById('btn-avsync-reset');
  const elsAvInput = document.getElementById('avsync-input');
  const elsExportWithSync = document.getElementById('btn-export-with-sync');
  const elsSyncAdd = document.getElementById('btn-sync-add-range');

  if (elsAvEarlier) elsAvEarlier.addEventListener('click', (e) => ctx.nudgeAudioDelay(-1, e.shiftKey));
  if (elsAvLater) elsAvLater.addEventListener('click', (e) => ctx.nudgeAudioDelay(1, e.shiftKey));
  if (elsAvReset) elsAvReset.addEventListener('click', async () => {
    ctx.resetSync();
    if (ctx.getCurrentFile()) await ctx.persistSync();
    await ctx.applyEffectiveDelay(ctx.getMpvTime(), true);
  });
  if (elsAvInput) elsAvInput.addEventListener('change', () => {
    const ms = parseFloat(elsAvInput.value);
    if (Number.isFinite(ms)) ctx.applyGlobal(ms / 1000);
    else ctx.updateAvsyncLabel();
  });
  if (elsExportWithSync) elsExportWithSync.addEventListener('click', () => {
    ctx.doExportWithSync();
  });
  if (elsSyncAdd) elsSyncAdd.addEventListener('click', () => ctx.addSyncRange());
}
