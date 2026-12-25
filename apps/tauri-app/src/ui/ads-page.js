// Ads page navigation + tab switching (extracted from main.js)
export function showAdsPage() {
  const app = document.getElementById('app');
  const adsPage = document.getElementById('ads-page');
  if (app) app.style.display = 'none';
  if (adsPage) adsPage.style.display = 'block';
}

export function hideAdsPage(scheduleSync) {
  const app = document.getElementById('app');
  const adsPage = document.getElementById('ads-page');
  if (adsPage) adsPage.style.display = 'none';
  if (app) app.style.display = '';
  if (typeof scheduleSync === 'function') scheduleSync();
}

export function initAdsTabs() {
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
  document.querySelectorAll('#ads-page .ads-tab-panel').forEach(sec => {
    sec.classList.toggle('active', sec.getAttribute('data-tab-panel') === 'ad-detect');
  });
}

export function initAdsPageNavigation(scheduleSync) {
  const btnAdManager = document.getElementById('btn-ad-manager');
  const btnBackAds = document.getElementById('btn-back-ads');
  if (btnAdManager) btnAdManager.addEventListener('click', () => showAdsPage());
  if (btnBackAds) btnBackAds.addEventListener('click', () => hideAdsPage(scheduleSync));
  initAdsTabs();
}
