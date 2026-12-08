/* ==========================================================================
   MoriTavern（森屿酒馆）全站共享交互外壳
   - 5 套皮肤 + 浅色/黑夜/跟随系统两态切换（兼容旧 mori_site_dark 键、跨标签页同步）
   - ResizeObserver 驱动响应式顶栏（宽屏行内 / 窄屏原生 Popover + 兼容降级）
   - 无障碍标签页（箭头键切换 + hidden="until-found" beforematch 联动）
   - 通用剪贴板复制辅助
   ========================================================================== */
(function () {
  'use strict';

  const VALID_PALETTES = ['mori', 'synth', 'clay', 'aqua', 'glass'];
  const KEY_PALETTE = 'mori_site_palette';
  const KEY_SCHEME = 'mori_site_color_scheme';
  const KEY_LEGACY_DARK = 'mori_site_dark';
  const KEY_CHANNEL = 'mori_site_channel';

  const root = document.documentElement;
  const darkMql = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;

  function getStoredScheme() {
    try {
      const explicit = localStorage.getItem(KEY_SCHEME);
      if (explicit === 'dark' || explicit === 'light') return explicit;
      const legacy = localStorage.getItem(KEY_LEGACY_DARK);
      if (legacy === '1') return 'dark';
      if (legacy === '0') return 'light';
    } catch (_) {}
    return null;
  }

  function isSystemDark() {
    return Boolean(darkMql && darkMql.matches);
  }

  function resolveIsDark(stored) {
    if (stored === 'dark') return true;
    if (stored === 'light') return false;
    return isSystemDark();
  }

  function getStoredPalette() {
    try {
      const saved = localStorage.getItem(KEY_PALETTE);
      if (saved && VALID_PALETTES.includes(saved)) return saved;
    } catch (_) {}
    return 'mori';
  }

  function syncThemeUI() {
    const palette = getStoredPalette();
    const storedScheme = getStoredScheme();
    const isDark = resolveIsDark(storedScheme);

    root.setAttribute('data-palette', palette);
    if (isDark) root.setAttribute('data-theme', 'dark');
    else root.removeAttribute('data-theme');

    const meta = document.querySelector('meta[name="color-scheme"]');
    if (meta) {
      meta.setAttribute('content', storedScheme || 'light dark');
    }

    document.querySelectorAll('[data-set-palette]').forEach(function (el) {
      const active = el.getAttribute('data-set-palette') === palette;
      el.classList.toggle('active', active);
      el.setAttribute('aria-pressed', String(active));
    });

    document.querySelectorAll('[data-theme-toggle]').forEach(function (btn) {
      btn.classList.toggle('active', isDark);
      btn.setAttribute('aria-pressed', String(isDark));
      btn.textContent = isDark ? '☀️ 浅色' : '🌙 黑夜';
      btn.title = storedScheme
        ? (isDark ? '当前已锁定黑夜，点击切回浅色' : '当前已锁定浅色，点击切回黑夜')
        : '当前跟随系统配色，点击切换深浅模式';
    });
  }

  function setPalette(palette) {
    if (!VALID_PALETTES.includes(palette)) return;
    try {
      localStorage.setItem(KEY_PALETTE, palette);
    } catch (_) {}
    syncThemeUI();
  }

  function toggleColorScheme() {
    const currentDark = resolveIsDark(getStoredScheme());
    const targetDark = !currentDark;
    const targetLiteral = targetDark ? 'dark' : 'light';
    const matchesSystem = targetDark === isSystemDark();
    try {
      localStorage.removeItem(KEY_LEGACY_DARK);
      if (matchesSystem) {
        // 切回与系统一致时移除显式覆盖，恢复跟随系统
        localStorage.removeItem(KEY_SCHEME);
      } else {
        localStorage.setItem(KEY_SCHEME, targetLiteral);
      }
    } catch (_) {}
    syncThemeUI();
  }

  // 响应式顶栏测量（宽屏 inline / 窄屏 popover）
  function initResponsiveHeaders() {
    const hasNativePopover = Object.hasOwn(HTMLElement.prototype, 'popover');

    document.querySelectorAll('.site-header').forEach(function (header) {
      const inner = header.querySelector('.site-header-inner');
      const menu = header.querySelector('.site-menu');
      const btn = header.querySelector('.site-menu-btn');
      if (!inner || !menu || !btn) return;

      if (!hasNativePopover) {
        btn.addEventListener('click', function () {
          const open = !menu.classList.contains('is-open');
          menu.classList.toggle('is-open', open);
          btn.setAttribute('aria-expanded', String(open));
        });
        document.addEventListener('click', function (e) {
          if (!header.contains(e.target) && menu.classList.contains('is-open')) {
            menu.classList.remove('is-open');
            btn.setAttribute('aria-expanded', 'false');
          }
        });
      }

      let lastWidth = 0;
      let isWide = false;

      function measure(force) {
        const curWidth = header.clientWidth;
        if (!force && !isWide && curWidth <= lastWidth) {
          lastWidth = curWidth;
          return;
        }
        lastWidth = curWidth;

        const wasOpen = hasNativePopover
          ? menu.matches(':popover-open')
          : menu.classList.contains('is-open');

        header.classList.add('is-measuring');
        header.classList.add('is-wide');
        menu.removeAttribute('popover');
        menu.classList.remove('is-open');

        const fits = inner.scrollWidth <= inner.clientWidth + 1;
        isWide = fits;

        if (!fits) {
          header.classList.remove('is-wide');
          menu.setAttribute('popover', 'auto');
          if (wasOpen) {
            if (hasNativePopover) {
              try { menu.showPopover(); } catch (_) {}
            } else {
              menu.classList.add('is-open');
            }
          }
        }

        requestAnimationFrame(function () {
          header.classList.remove('is-measuring');
        });
      }

      measure(true);
      let rafId = 0;
      if (typeof ResizeObserver !== 'undefined') {
        const ro = new ResizeObserver(function () {
          if (rafId) cancelAnimationFrame(rafId);
          rafId = requestAnimationFrame(function () {
            rafId = 0;
            measure(false);
          });
        });
        ro.observe(header);
      } else {
        window.addEventListener('resize', function () {
          measure(true);
        });
      }
      if (document.fonts && document.fonts.ready) {
        document.fonts.ready.then(function () { measure(true); }).catch(function () {});
      }
    });
  }

  // 无障碍标签页组初始化（支持箭头键、Home/End 与 Ctrl+F beforematch）
  function initTabGroups() {
    document.querySelectorAll('[data-mori-tabs]').forEach(function (rootEl) {
      const tablist = rootEl.querySelector('[role="tablist"]');
      if (!tablist) return;
      const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
      const panels = tabs.map(function (tab) {
        return rootEl.querySelector('[role="tabpanel"][aria-labelledby="' + tab.id + '"]');
      });

      function selectTab(index, moveFocus) {
        tabs.forEach(function (tab, i) {
          const active = i === index;
          tab.setAttribute('aria-selected', String(active));
          tab.tabIndex = active ? 0 : -1;
          const panel = panels[i];
          if (panel) {
            if (active) {
              panel.removeAttribute('hidden');
            } else {
              panel.hidden = 'until-found';
            }
          }
        });
        const activeTab = tabs[index];
        if (activeTab) {
          if (moveFocus) activeTab.focus();
          if (activeTab.scrollIntoView) {
            try {
              activeTab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
            } catch (_) {}
          }
        }
      }

      tabs.forEach(function (tab, idx) {
        tab.addEventListener('click', function () {
          selectTab(idx, false);
        });
        tab.addEventListener('keydown', function (e) {
          let next = null;
          if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
          else if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
          else if (e.key === 'Home') next = 0;
          else if (e.key === 'End') next = tabs.length - 1;
          if (next !== null) {
            e.preventDefault();
            selectTab(next, true);
          }
        });
        const panel = panels[idx];
        if (panel) {
          panel.addEventListener('beforematch', function () {
            selectTab(idx, false);
          });
        }
      });
    });
  }

  // 复制文本辅助（支持现代 Clipboard API + 回退）
  function copyText(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      return navigator.clipboard.writeText(text);
    }
    return new Promise(function (resolve, reject) {
      try {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
        resolve();
      } catch (err) {
        reject(err);
      }
    });
  }

  function initCopyButtons() {
    document.querySelectorAll('[data-copy-target]').forEach(function (btn) {
      btn.addEventListener('click', function () {
        const target = document.getElementById(btn.getAttribute('data-copy-target'));
        if (!target) return;
        const text = (target.textContent || '').trim();
        if (!text) return;
        copyText(text).then(function () {
          const old = btn.textContent;
          btn.textContent = '已复制 ✓';
          setTimeout(function () { btn.textContent = old; }, 1500);
        }).catch(function () {});
      });
    });
  }

  // 渠道读写（稳定版 / 金丝雀在首页与下载页之间保持一致）
  function getChannel() {
    try {
      const qs = new URLSearchParams(location.search).get('channel');
      if (qs === 'canary' || qs === 'stable') return qs;
      const saved = localStorage.getItem(KEY_CHANNEL);
      if (saved === 'canary' || saved === 'stable') return saved;
    } catch (_) {}
    return 'stable';
  }

  function setChannel(ch) {
    const val = ch === 'canary' ? 'canary' : 'stable';
    try { localStorage.setItem(KEY_CHANNEL, val); } catch (_) {}
    return val;
  }

  // 暴露全局助手供各页使用
  window.MoriSite = {
    syncThemeUI: syncThemeUI,
    setPalette: setPalette,
    toggleColorScheme: toggleColorScheme,
    copyText: copyText,
    getChannel: getChannel,
    setChannel: setChannel,
    detectOS: function () {
      const ua = navigator.userAgent || '';
      // 纯血鸿蒙（HarmonyOS NEXT 5.0+）的浏览器/ArkWeb 含 OpenHarmony 或 ArkWeb，可能同时带 Android 兼容字段，必须优先于 Android 判定；
      // 鸿蒙 4.x（兼容安卓）不含 OpenHarmony/ArkWeb，仍归入 android 以推荐 APK。
      if (/OpenHarmony|ArkWeb/i.test(ua)) return 'ohos';
      if (/iPhone|iPad|iPod/i.test(ua)) return 'ios';
      if (/Android/i.test(ua)) return 'android';
      if (/Windows/i.test(ua)) return 'windows';
      if (/Macintosh|Mac OS X/i.test(ua)) return 'macos';
      if (/Linux/i.test(ua)) return 'linux';
      return 'windows';
    },
    fmtBytes: function (n) {
      if (!Number.isFinite(n) || n <= 0) return '';
      return (n / (1024 * 1024)).toFixed(2) + ' MB';
    },
    parseVersion: function (name, fallback) {
      const m = String(name || '').match(/v?(\d+\.\d+\.\d+(?:\.\d+)?)(?:-(st\.\d+|beta\.\d+|rc\.\d+|canary[.\w-]*))?/i);
      if (!m) return fallback || 'v0.4.13';
      return m[2] ? ('v' + m[1] + '-' + m[2]) : ('v' + m[1]);
    }
  };

  function boot() {
    syncThemeUI();
    document.querySelectorAll('[data-set-palette]').forEach(function (el) {
      el.addEventListener('click', function () {
        setPalette(el.getAttribute('data-set-palette') || 'mori');
      });
    });
    document.querySelectorAll('[data-theme-toggle]').forEach(function (btn) {
      btn.addEventListener('click', toggleColorScheme);
    });
    if (darkMql && darkMql.addEventListener) {
      darkMql.addEventListener('change', syncThemeUI);
    }
    window.addEventListener('storage', function (e) {
      if (e.key === KEY_PALETTE || e.key === KEY_SCHEME || e.key === KEY_LEGACY_DARK) {
        syncThemeUI();
      }
    });
    initResponsiveHeaders();
    initTabGroups();
    initCopyButtons();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
