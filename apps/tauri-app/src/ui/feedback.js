export function setButtonLoading(button, isLoading) {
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

export function showSkeleton(container, count = 3) {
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

export function toast(msg, ms = 3000) {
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

export function setStatus(msg) {
  const el = document.getElementById('status');
  if (el) el.textContent = msg;
}

export function escHtml(s) {
  return String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

export function on(id, ev, fn) {
  const el = document.getElementById(id);
  if (!el) { console.warn(`main.js: element #${id} missing for ${ev} listener`); return; }
  el.addEventListener(ev, fn);
}

export function sanitizeSegmentName(name) {
  const base = String(name ?? '').trim().replace(/\\/g, '/').split('/').pop() || '';
  if (!base || base === '.' || base === '..') return '';
  return base;
}
