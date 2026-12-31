(() => {
  'use strict';
  const siteBase = new URL('../', document.currentScript.src).href;
  const themeKey = 'mori_site_color_scheme';
  const read = key => { try { return localStorage.getItem(key); } catch { return null; } };
  const save = (key, val) => { try { localStorage.setItem(key, val); } catch {} };
  const system = matchMedia('(prefers-color-scheme: dark)');
  const theme = document.querySelector('[data-theme-toggle]');
  function applyTheme(mode) {
    const dark = mode === 'dark' || (mode !== 'light' && system.matches);
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    theme.setAttribute('aria-label', dark ? '切换到浅色' : '切换到深色');
    theme.title = theme.getAttribute('aria-label');
  }
  applyTheme(read(themeKey));
  theme.addEventListener('click', () => {
    const mode = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
    save(themeKey, mode);
    applyTheme(mode);
  });
  system.addEventListener?.('change', () => applyTheme(read(themeKey)));
  window.addEventListener('storage', event => {
    if (!event.key || event.key === themeKey) applyTheme(read(themeKey));
  });

  const menu = document.getElementById('site-menu');
  const toggle = document.querySelector('.menu-toggle');
  function showMenu(open) {
    menu.classList.toggle('is-open', open);
    toggle.setAttribute('aria-expanded', String(open));
    toggle.setAttribute('aria-label', open ? '关闭导航' : '打开导航');
  }
  toggle.addEventListener('click', () => showMenu(!menu.classList.contains('is-open')));
  document.addEventListener('click', e => {
    if (!toggle.contains(e.target)) showMenu(false);
  });
  document.addEventListener('keydown', e => {
    if (e.key === 'Escape' && menu.classList.contains('is-open')) {
      showMenu(false);
      toggle.focus();
    }
  });
  matchMedia('(max-width: 830px)').addEventListener?.('change', () => showMenu(false));
  const directory = document.getElementById('guide-directory');
  if (directory) {
    const compact = matchMedia('(max-width: 840px)');
    directory.open = !compact.matches;
    compact.addEventListener?.('change', () => { directory.open = !compact.matches; });
  }

  async function copyText(text) {
    if (navigator.clipboard?.writeText) return navigator.clipboard.writeText(text);
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.cssText = 'position:fixed;opacity:0';
    const previous = document.activeElement;
    document.body.append(ta);
    try {
      ta.select();
      if (!document.execCommand('copy')) throw Error('无法访问剪贴板');
    } finally {
      ta.remove();
      previous?.focus();
    }
  }
  document.addEventListener('click', async e => {
    const button = e.target.closest('.copy-code, [data-copy-target], [data-sha]');
    if (!button || button.disabled) return;
    const node = button.closest('.code-wrap')?.querySelector('pre code')
      || document.getElementById(button.dataset.copyTarget);
    const text = button.dataset.sha || node?.textContent;
    if (!text) return;
    const old = button.textContent;
    button.disabled = true;
    try {
      await copyText(text);
      button.textContent = '已复制';
    } catch {
      button.textContent = '请手动复制';
    }
    setTimeout(() => { button.textContent = old; button.disabled = false; }, 1600);
  });
  function detectOS() {
    const ua = navigator.userAgent;
    if (/OpenHarmony|ArkWeb/i.test(ua)) return 'ohos';
    if (/iPhone|iPad|iPod/i.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return 'ios';
    if (/Android/i.test(ua)) return 'android';
    if (/Windows/i.test(ua)) return 'windows';
    if (/Macintosh|Mac OS X/i.test(ua)) return 'macos';
    if (/Linux/i.test(ua)) return 'linux';
    return 'windows';
  }
  function parseVersion(name, fallback) {
    const m = String(name || '').match(/v?(\d+\.\d+\.\d+(?:\.\d+)?)(?:-(st\.\d+|beta\.\d+|rc\.\d+|canary[.\w-]*))?/i);
    return m ? 'v' + m[1] + (m[2] ? '-' + m[2] : '') : fallback || 'v0.5.3';
  }
  const fmtBytes = n => Number.isFinite(n) && n > 0 ? (n / 1048576).toFixed(2) + ' MB' : '';
  window.MoriSite = { copyText, detectOS, fmtBytes, parseVersion };
  const page = document.body.dataset.moriPage;
  window.MoriPages?.[page]?.({ siteBase, page, root: document });
})();
