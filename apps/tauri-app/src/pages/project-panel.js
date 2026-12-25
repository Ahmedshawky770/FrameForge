// Project panel tabs wiring (extracted from main.js)
export function initProjectPanelPage() {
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
  document.querySelectorAll('.panel-section').forEach(sec => {
    sec.classList.toggle('active', sec.getAttribute('data-tab-panel') === 'clips');
  });
}
