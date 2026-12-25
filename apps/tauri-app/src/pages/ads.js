let ctx = null;
let adReviewCandidates = [];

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
      const startTime = ctx.formatTime(c.start_sec);
      const endTime = ctx.formatTime(c.end_sec);
      const duration = ctx.formatTime(c.end_sec - c.start_sec);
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
            <button class="ad-review-preview" data-index="${idx}" data-i18n="btn.preview" title="${ctx.t('btn.preview')}">▶</button>
            ${!isConfirmed ? `
              <button class="ad-review-confirm" data-index="${idx}" data-i18n="btn.confirm" title="${ctx.t('btn.confirm')}">✓ Confirm</button>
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
        try { await ctx.invoke('player_seek', { seconds: c.start_sec }); await ctx.refreshState(); } catch (err) { ctx.reportInvokeError('player_seek', err); }
      }
    });
  });

  adReviewList.querySelectorAll('.ad-review-confirm').forEach(btn => {
    btn.addEventListener('click', async (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      const c = toShow[idx];
      if (!c) return;
      try {
        await ctx.invoke('project_add_delete_ranges', { input: { ranges: [[c.start_sec, c.end_sec]] } });
        await ctx.invoke('fingerprint_add', {
          startSec: c.start_sec,
          endSec: c.end_sec,
          durationSec: c.end_sec - c.start_sec,
          sourcePath: ctx.getCurrentFile(),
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
        ctx.toast(ctx.t('msg.rangeAdded'));
      } catch (err) { ctx.reportInvokeError('fingerprint_add', err); }
    });
  });

  adReviewList.querySelectorAll('.ad-review-reject').forEach(btn => {
    btn.addEventListener('click', (e) => {
      const idx = parseInt(e.currentTarget.dataset.index);
      adReviewCandidates = adReviewCandidates.filter((_, i) => i !== idx);
      renderAdReview(adReviewCandidates);
      ctx.toast(ctx.t('msg.cleared'));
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
      const newStart = prompt(ctx.t('msg.adjustStart', { default: c.start_sec }), String(c.start_sec));
      const newEnd = prompt(ctx.t('msg.adjustEnd', { default: c.end_sec }), String(c.end_sec));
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
        await ctx.listen('ad-detect-progress', (event) => {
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
        if (!ctx.getCurrentFile()) {
          ctx.toast(ctx.t('msg.noFileLoaded'));
          return;
        }
        
        // Show progress
        adDetectProgress.style.display = 'block';
        adDetectResults.style.display = 'none';
        adDetectProgressBar.value = 0;
        adDetectStatus.textContent = ctx.t('status.detecting');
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
            weight_black: 0.20,
            weight_scene: 0.15,
            weight_silence: 0.20,
            weight_loudness: 0.20,
            weight_logo: 0.35,
            weight_cc: 0.10,
            weight_fingerprint: 0.40,
            logo_change_threshold: 25,
            weight_aspect: 0.05,
          };
          
            const result = await ctx.invoke('detect_ads', {
              sourcePath: ctx.getCurrentFile(),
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
          ctx.toast(ctx.t('msg.adDetectionComplete', { count: currentCandidates.length }));
        } catch (err) {
          ctx.reportInvokeError('detect_ads', err);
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
          await ctx.invoke('project_add_delete_ranges', { input: { ranges: newRanges.map(r => [r.start, r.end]) } });
          ctx.getDeleteRanges().push(...newRanges);
          ctx.getDeleteRanges().sort((a, b) => a.start - b.start);
          ctx.toast(ctx.t('msg.rangesAdded', { count: newRanges.length }));
          ctx.renderDeleteRangesMod();
          renderAdCandidates(currentCandidates); // Refresh to show confirmed state
        } catch (err) {
          ctx.reportInvokeError('project_add_delete_ranges', err);
        }
      });

      btnClear?.addEventListener('click', () => {
        currentCandidates = [];
        renderAdCandidates([]);
        adDetectResults.style.display = 'none';
        ctx.toast(ctx.t('msg.cleared'));
      });

      function renderAdCandidates(candidates) {
        if (!adCandidatesList) return;
        
        if (candidates.length === 0) {
          adCandidatesList.innerHTML = `<div class="empty-state"><p data-i18n="label.noAdsDetected">No ads detected</p></div>`;
          return;
        }
        
        adCandidatesList.innerHTML = candidates.map((c, idx) => {
          const startTime = ctx.formatTime(c.start_sec);
          const endTime = ctx.formatTime(c.end_sec);
          const duration = ctx.formatDuration(c.end_sec - c.start_sec);
          const signals = c.signals ? c.signals.join(', ') : '';
          
          return `
            <div class="ad-candidate" data-index="${idx}">
              <div class="ad-candidate-info">
                <span class="ad-candidate-time">${startTime} - ${endTime} (${duration})</span>
                <span class="ad-candidate-signals">${signals}</span>
                <span class="ad-candidate-confidence">Confidence: ${Math.round(c.confidence * 100)}%</span>
              </div>
              <div class="ad-candidate-actions">
                <button class="ad-candidate-preview" data-index="${idx}" data-i18n="btn.preview" title="${ctx.t('btn.preview')}">▶</button>
                <button class="ad-candidate-confirm" data-index="${idx}" data-i18n="btn.confirm" title="${ctx.t('btn.confirm')}">✓</button>
                <button class="ad-candidate-remove" data-index="${idx}" data-i18n="btn.remove" title="${ctx.t('btn.remove')}">✕</button>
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
                await ctx.invoke('player_seek', { seconds: c.start_sec });
                await ctx.refreshState();
              } catch (err) { ctx.reportInvokeError('player_seek', err); }
            }
          });
        });
        
        adCandidatesList.querySelectorAll('.ad-candidate-confirm').forEach(btn => {
          btn.addEventListener('click', async (e) => {
            const idx = parseInt(e.currentTarget.dataset.index);
            const c = currentCandidates[idx];
            if (c) {
              try {
                await ctx.invoke('project_add_delete_ranges', { input: { ranges: [[c.start_sec, c.end_sec]] } });
                ctx.toast(ctx.t('msg.rangeAdded'));
                ctx.renderDeleteRangesMod();
              } catch (err) { ctx.reportInvokeError('project_add_delete_ranges', err); }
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
            await ctx.invoke('project_add_delete_ranges', { input: { ranges: [[c.start_sec, c.end_sec]] } });
            await ctx.invoke('fingerprint_add', {
              startSec: c.start_sec,
              endSec: c.end_sec,
              durationSec: c.end_sec - c.start_sec,
              sourcePath: ctx.getCurrentFile(),
              videoHash: '0000000000000000',
              audioHash: '0000000000000000',
              channelId: null,
              programId: null,
              confidence: c.confidence,
              dbPath: 'ad_fingerprints.db',
            });
            c.signals.push('UserConfirmed');
            c.status = 'confirmed';
          } catch (err) { ctx.reportInvokeError('fingerprint_add', err); }
        }
        renderAdReview(adReviewCandidates);
        ctx.toast(ctx.t('msg.rangesAdded', { count: pending.length }));
      });

      btnReviewClearAll?.addEventListener('click', () => {
        adReviewCandidates = [];
        renderAdReview([]);
        ctx.toast(ctx.t('msg.cleared'));
      });

      btnReviewSaveFingerprints?.addEventListener('click', async () => {
        const confirmed = adReviewCandidates.filter(c => c.signals.includes('UserConfirmed'));
        if (confirmed.length === 0) { ctx.toast(ctx.t('msg.noConfirmedAds')); return; }
        try {
          // Fingerprints are already saved on individual confirm; this is a bulk save placeholder
          ctx.toast(ctx.t('msg.fingerprintsSaved', { count: confirmed.length }));
        } catch (err) { ctx.reportInvokeError('fingerprint_save', err); }
      });

      chkShowConfirmed?.addEventListener('change', () => renderAdReview(adReviewCandidates));
      chkShowPending?.addEventListener('change', () => renderAdReview(adReviewCandidates));

      // Initial render
      renderAdReview(adReviewCandidates);
      }


      async function initAdEval() {
      // Ad Evaluation tab
      const btnLoadTruth = document.getElementById('btn-ad-eval-load-truth');
      const btnRunEval = document.getElementById('btn-ad-eval-run');
      const adEvalProgress = document.getElementById('ad-eval-progress');
      const adEvalStatus = document.getElementById('ad-eval-status');
      const adEvalResults = document.getElementById('ad-eval-results');
      const adEvalMetrics = document.getElementById('ad-eval-metrics');
      const adEvalMatches = document.getElementById('ad-eval-matches');
      const inputIouThreshold = document.getElementById('ad-eval-iou-threshold');
      const inputDuration = document.getElementById('ad-eval-duration');

      let loadedTruth = null;

      btnLoadTruth?.addEventListener('click', async () => {
        // In a real app this would open a file dialog. For now, prompt for path.
        const path = prompt(ctx.t('msg.evalNoTruth') + '\nEnter ground truth file path:');
        if (!path) return;
        try {
          const result = await ctx.invoke('ad_detect_load_truth', { truthPath: path });
          loadedTruth = result.ads;
          ctx.toast(ctx.t('msg.evalComplete') + ': ' + result.total_ads + ' ads loaded');
        } catch (err) {
          ctx.reportInvokeError('ad_detect_load_truth', err);
        }
      });

      btnRunEval?.addEventListener('click', async () => {
        if (adReviewCandidates.length === 0) {
          ctx.toast(ctx.t('msg.evalNoTruth'));
          return;
        }
        const iouThreshold = parseFloat(inputIouThreshold?.value || '0.5');
        const durationSec = parseFloat(inputDuration?.value || '0');

        adEvalProgress.style.display = 'block';
        adEvalResults.style.display = 'none';
        adEvalStatus.textContent = ctx.t('status.evaluating');
        btnRunEval.disabled = true;

        try {
          const result = await ctx.invoke('ad_detect_evaluate', {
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
            <div class="eval-metric"><strong>${ctx.t('label.hits')}:</strong> ${result.hits}/${result.total_gt}</div>
            <div class="eval-metric"><strong>${ctx.t('label.precision')}:</strong> ${(result.precision * 100).toFixed(2)}%</div>
            <div class="eval-metric"><strong>${ctx.t('label.recall')}:</strong> ${(result.recall * 100).toFixed(2)}%</div>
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
          ctx.toast(ctx.t('msg.evalComplete'));
        } catch (err) {
          ctx.reportInvokeError('ad_detect_evaluate', err);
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
          ctx.toast(ctx.t('msg.evalNoTruth'));
          return;
        }
        const format = selectFormat?.value || 'ranges-json';
        const outputPath = inputPath?.value || 'ad_ranges.json';

        try {
          const result = await ctx.invoke('ad_detect_export', {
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
          ctx.toast(ctx.t('msg.exportComplete'));
        } catch (err) {
          adExportMessage.textContent = ctx.t('msg.exportFailed', { error: err });
          adExportResults.style.display = 'block';
        }
      });
      }



export async function initAdsPage(c) {
  ctx = c;
  await initAdDetection();
  await initAdReview();
  await initAdEval();
  await initAdExport();
}

export function getAdReviewCandidates() { return adReviewCandidates; }
export function setAdReviewCandidates(v) { adReviewCandidates = Array.isArray(v) ? v : []; }
