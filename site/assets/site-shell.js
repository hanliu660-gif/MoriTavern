/* ==========================================================================
   MoriTavern（森屿酒馆）全站共享交互外壳 + 零重载软路由（Soft SPA Router）
   - 5 套皮肤 + 浅色/黑夜/跟随系统两态切换（事件委托，跨标签页同步）
   - 响应式顶栏（宽屏首帧零闪烁 + 窄屏原生 Popover + 兼容降级）
   - 全站无刷新软路由：顶栏与文档侧边栏常驻不动，悬停预取 + 内存缓存 + CSS 零闪切换
   - 无障碍标签页（箭头键切换 + hidden="until-found" beforematch 联动）
   ========================================================================== */
(function () {
  'use strict';

  const VALID_PALETTES = ['mori', 'synth', 'clay', 'aqua', 'glass'];
  const KEY_PALETTE = 'mori_site_palette';
  const KEY_SCHEME = 'mori_site_color_scheme';
  const KEY_LEGACY_DARK = 'mori_site_dark';
  const KEY_CHANNEL = 'mori_site_channel';

  const NON_HTML_RE = /\.(zip|apk|hap|ipa|dmg|deb|rpm|exe|msi|appimage|md|json|png|jpe?g|webp|svg|ico|pdf|txt|xml|css|js|7z|tar|gz)$/i;

  const root = document.documentElement;
  const darkMql = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;

  let siteBase = '/';
  let currentCleanup = null;
  let navSeq = 0;
  const pageCache = new Map();
  const cssLoaded = new Map();

  function computeSiteBase() {
    try {
      const brand = document.querySelector('.site-brand');
      const refHref = brand ? brand.getAttribute('href') : './index.html';
      const resolved = new URL(refHref || './index.html', location.href);
      return resolved.href.replace(/[^/]*$/, '');
    } catch (_) {
      return location.origin + '/';
    }
  }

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
        localStorage.removeItem(KEY_SCHEME);
      } else {
        localStorage.setItem(KEY_SCHEME, targetLiteral);
      }
    } catch (_) {}
    syncThemeUI();
  }

  // 将常驻顶栏中的所有相对链接和图片固定为绝对路径，避免根路径 ↔ /docs/ 切页后相对路径漂移
  function normalizeHeaderUrls(header) {
    if (!header) return;
    header.querySelectorAll('a[href]').forEach(function (a) {
      const raw = a.getAttribute('href');
      if (!raw || raw.startsWith('#') || /^https?:\/\//i.test(raw)) return;
      try {
        a.setAttribute('href', new URL(raw, location.href).pathname);
      } catch (_) {}
    });
    header.querySelectorAll('img[src]').forEach(function (img) {
      const raw = img.getAttribute('src');
      if (!raw || /^https?:\/\//i.test(raw)) return;
      try {
        img.setAttribute('src', new URL(raw, location.href).pathname);
      } catch (_) {}
    });
  }

  function closeMobileMenu() {
    const menu = document.querySelector('.site-menu');
    const btn = document.querySelector('.site-menu-btn');
    if (!menu) return;
    if (Object.hasOwn(HTMLElement.prototype, 'popover')) {
      try {
        if (menu.matches(':popover-open')) menu.hidePopover();
      } catch (_) {}
    }
    if (menu.classList.contains('is-open')) {
      menu.classList.remove('is-open');
      if (btn) btn.setAttribute('aria-expanded', 'false');
    }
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
        header.classList.remove('is-compact');
        header.classList.add('is-wide');
        menu.removeAttribute('popover');
        menu.classList.remove('is-open');

        const fits = inner.scrollWidth <= inner.clientWidth + 1;
        isWide = fits;

        if (!fits) {
          header.classList.remove('is-wide');
          header.classList.add('is-compact');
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

  // 无障碍标签页组初始化（幂等：通过 data-tabs-bound 防重复绑定）
  function initTabGroups(scope) {
    const container = scope || document;
    container.querySelectorAll('[data-mori-tabs]').forEach(function (rootEl) {
      if (rootEl.getAttribute('data-tabs-bound') === '1') return;
      rootEl.setAttribute('data-tabs-bound', '1');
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
            if (active) panel.removeAttribute('hidden');
            else panel.hidden = 'until-found';
          }
        });
        const activeTab = tabs[index];
        if (activeTab) {
          if (moveFocus) activeTab.focus();
          if (activeTab.scrollIntoView) {
            try { activeTab.scrollIntoView({ block: 'nearest', inline: 'nearest' }); } catch (_) {}
          }
        }
      }

      tabs.forEach(function (tab, idx) {
        tab.addEventListener('click', function () { selectTab(idx, false); });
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
          panel.addEventListener('beforematch', function () { selectTab(idx, false); });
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

  function flashCopied(btn, label) {
    if (!btn) return;
    const prev = btn.getAttribute('data-prev-label') || btn.textContent;
    btn.setAttribute('data-prev-label', prev);
    btn.textContent = label || '已复制 ✓';
    clearTimeout(btn.__copyTimer);
    btn.__copyTimer = setTimeout(function () {
      btn.textContent = prev;
    }, 1500);
  }

  // 全局事件委托：切皮肤、切深浅色、复制 SHA/目标/代码块，无刷新切页零重复绑定
  function initDelegatedControls() {
    document.addEventListener('click', function (e) {
      const target = e.target;
      if (!target || !target.closest) return;

      const paletteBtn = target.closest('[data-set-palette]');
      if (paletteBtn) {
        setPalette(paletteBtn.getAttribute('data-set-palette') || 'mori');
        return;
      }

      const themeBtn = target.closest('[data-theme-toggle]');
      if (themeBtn) {
        toggleColorScheme();
        return;
      }

      const shaBtn = target.closest('[data-sha]');
      if (shaBtn) {
        const sha = (shaBtn.getAttribute('data-sha') || '').trim();
        if (sha) copyText(sha).then(function () { flashCopied(shaBtn, '已复制 ✓'); }).catch(function () {});
        return;
      }

      const copyTargetBtn = target.closest('[data-copy-target]');
      if (copyTargetBtn) {
        const node = document.getElementById(copyTargetBtn.getAttribute('data-copy-target'));
        const text = node ? (node.textContent || '').trim() : '';
        if (text) copyText(text).then(function () { flashCopied(copyTargetBtn, '已复制 ✓'); }).catch(function () {});
        return;
      }

      const copyCodeBtn = target.closest('.copy-code');
      if (copyCodeBtn) {
        const wrap = copyCodeBtn.closest('.code-wrap');
        const code = wrap && wrap.querySelector('pre code');
        if (code) copyText(code.textContent || '').then(function () { flashCopied(copyCodeBtn, '已复制 ✓'); }).catch(function () {});
      }
    });
  }

  // -------------------- 零重载软路由（Soft SPA Router） --------------------
  function canonicalPathname(pathname) {
    if (pathname.endsWith('/')) return pathname + 'index.html';
    return pathname;
  }

  function isSoftNavEligible(url) {
    if (location.protocol === 'file:') return false;
    if (url.origin !== location.origin) return false;
    if (!url.href.startsWith(siteBase)) return false;
    if (NON_HTML_RE.test(url.pathname)) return false;
    return url.pathname.endsWith('/') || url.pathname.endsWith('.html');
  }

  function cacheKeyFor(url) {
    return url.origin + canonicalPathname(url.pathname);
  }

  function prefetchUrl(url) {
    if (!isSoftNavEligible(url)) return null;
    const key = cacheKeyFor(url);
    if (!pageCache.has(key)) {
      const p = fetch(url.origin + url.pathname, { credentials: 'same-origin' })
        .then(function (r) {
          if (!r.ok) throw new Error('HTTP ' + r.status);
          return r.text();
        })
        .catch(function (err) {
          pageCache.delete(key);
          throw err;
        });
      pageCache.set(key, p);
    }
    return pageCache.get(key);
  }

  function ensurePageCss(cssKey, href) {
    if (!cssKey || !href) return Promise.resolve();
    const existing = document.querySelector('link[data-page-css="' + cssKey + '"]');
    if (existing) return cssLoaded.get(cssKey) || Promise.resolve();

    const p = new Promise(function (resolve) {
      const link = document.createElement('link');
      link.rel = 'stylesheet';
      link.href = href;
      link.setAttribute('data-page-css', cssKey);
      link.onload = resolve;
      link.onerror = resolve;
      document.head.appendChild(link);
    });
    cssLoaded.set(cssKey, p);
    return p;
  }

  function activatePageCss(activeKey) {
    document.querySelectorAll('link[data-page-css]').forEach(function (link) {
      link.disabled = link.getAttribute('data-page-css') !== activeKey;
    });
  }

  function syncTopNavActive(targetUrl) {
    const targetPath = canonicalPathname(targetUrl.pathname);
    const links = Array.from(document.querySelectorAll('.site-header .site-menu a[href]'));
    let matched = false;
    links.forEach(function (a) {
      let aPath = '';
      try { aPath = canonicalPathname(new URL(a.href, location.href).pathname); } catch (_) {}
      const isDirect = aPath === targetPath;
      if (isDirect) {
        a.setAttribute('aria-current', 'page');
        matched = true;
      } else {
        a.removeAttribute('aria-current');
      }
    });
    if (!matched) {
      // 子页归属高亮：platforms.html 归属「下载」，其余 docs/*.html 归属「文档」
      let fallbackSuffix = '';
      if (targetPath.endsWith('/platforms.html')) fallbackSuffix = '/downloads.html';
      else if (targetPath.includes('/docs/')) fallbackSuffix = '/docs/index.html';
      if (fallbackSuffix) {
        links.forEach(function (a) {
          try {
            if (canonicalPathname(new URL(a.href, location.href).pathname).endsWith(fallbackSuffix)) {
              a.setAttribute('aria-current', 'page');
            }
          } catch (_) {}
        });
      }
    }
  }

  function syncDocsSidebarActive(targetUrl) {
    const targetPath = canonicalPathname(targetUrl.pathname);
    document.querySelectorAll('.sidebar .nav-link[href]').forEach(function (a) {
      try {
        const aPath = canonicalPathname(new URL(a.getAttribute('href'), targetUrl.href).pathname);
        a.classList.toggle('active', aPath === targetPath);
      } catch (_) {}
    });
    const searchPanel = document.getElementById('search-results');
    if (searchPanel) searchPanel.classList.remove('open');
  }

  function mountCurrentPage() {
    if (typeof currentCleanup === 'function') {
      try { currentCleanup(); } catch (_) {}
      currentCleanup = null;
    }
    initTabGroups(document);
    syncThemeUI();
    const pageType = document.body.getAttribute('data-mori-page') || '';
    if (window.MoriPages && typeof window.MoriPages[pageType] === 'function') {
      currentCleanup = window.MoriPages[pageType]({ siteBase: siteBase }) || null;
    }
  }

  function runWithTransition(shouldAnimate, fn) {
    const reduced = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (shouldAnimate && !reduced && typeof document.startViewTransition === 'function') {
      try {
        return document.startViewTransition(fn).finished.catch(function () {});
      } catch (_) {}
    }
    fn();
    return Promise.resolve();
  }

  function scrollAfterNav(targetUrl) {
    if (targetUrl.hash) {
      const id = decodeURIComponent(targetUrl.hash.slice(1));
      const el = document.getElementById(id);
      if (el) {
        el.scrollIntoView({ behavior: 'instant', block: 'start' });
        return;
      }
    }
    window.scrollTo({ top: 0, left: 0, behavior: 'instant' });
  }

  async function softNavigate(targetUrl, pushHistory) {
    const mySeq = ++navSeq;
    try {
      const htmlText = await prefetchUrl(targetUrl);
      if (mySeq !== navSeq) return;

      const parsed = new DOMParser().parseFromString(htmlText, 'text/html');
      const nextBody = parsed.body;
      const nextPageType = nextBody ? (nextBody.getAttribute('data-mori-page') || '') : '';
      const curPageType = document.body.getAttribute('data-mori-page') || '';
      if (!nextBody || !nextPageType) {
        location.href = targetUrl.href;
        return;
      }

      const nextCssLink = parsed.head.querySelector('link[data-page-css]');
      const nextCssKey = nextCssLink ? nextCssLink.getAttribute('data-page-css') : '';
      const nextCssHref = nextCssLink ? new URL(nextCssLink.getAttribute('href'), targetUrl.href).href : '';

      // 先确保目标页 CSS 加载完成，再切换 DOM，彻底杜绝样式闪烁
      await ensurePageCss(nextCssKey, nextCssHref);
      if (mySeq !== navSeq) return;

      const isDocToDoc = curPageType === 'docs' && nextPageType === 'docs'
        && document.querySelector('.docs-layout .sidebar')
        && nextBody.querySelector('.docs-layout .article');

      if (pushHistory) {
        history.pushState({ moriSoftNav: true }, '', targetUrl.href);
      }

      await runWithTransition(!isDocToDoc, function () {
        document.title = parsed.title || document.title;
        activatePageCss(nextCssKey);
        syncTopNavActive(targetUrl);

        if (isDocToDoc) {
          // 文档 ↔ 文档：顶栏与左侧导航栏完全不动，只瞬切正文与本页目录
          const curArticle = document.querySelector('.docs-layout main.article');
          const nextArticle = nextBody.querySelector('.docs-layout main.article');
          if (curArticle && nextArticle) curArticle.replaceWith(document.importNode(nextArticle, true));

          const curToc = document.querySelector('.docs-layout aside.toc');
          const nextToc = nextBody.querySelector('.docs-layout aside.toc');
          if (curToc && nextToc) curToc.replaceWith(document.importNode(nextToc, true));

          const curRaw = document.getElementById('raw-md');
          const nextRaw = parsed.getElementById('raw-md');
          if (curRaw && nextRaw) curRaw.textContent = nextRaw.textContent;

          syncDocsSidebarActive(targetUrl);
        } else {
          // 跨布局切换（首页 ↔ 下载 ↔ 其他平台 ↔ 文档）：保留常驻顶栏节点，整体替换正文
          document.body.className = nextBody.className;
          document.body.setAttribute('data-mori-page', nextPageType);

          const curHeader = document.body.querySelector(':scope > header.site-header');
          Array.from(document.body.children).forEach(function (child) {
            if (child !== curHeader) child.remove();
          });

          Array.from(nextBody.children).forEach(function (child) {
            if (child.matches('header.site-header')) return;
            if (child.tagName === 'SCRIPT' && child.id !== 'raw-md') return;
            document.body.appendChild(document.importNode(child, true));
          });
        }

        mountCurrentPage();
      });

      scrollAfterNav(targetUrl);
    } catch (_) {
      location.href = targetUrl.href;
    }
  }

  function initSoftRouter() {
    if (location.protocol === 'file:') return;

    // 悬停或键盘聚焦内部链接时提前预取，点击瞬间 0 等待
    const onWarm = function (e) {
      const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
      if (!a || a.target || a.hasAttribute('download')) return;
      try {
        const u = new URL(a.href, location.href);
        if (isSoftNavEligible(u)) prefetchUrl(u);
      } catch (_) {}
    };
    document.addEventListener('pointerenter', onWarm, true);
    document.addEventListener('focusin', onWarm, true);

    document.addEventListener('click', function (e) {
      if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
      if (!a || a.target || a.hasAttribute('download') || a.getAttribute('rel') === 'external') return;

      let targetUrl;
      try {
        targetUrl = new URL(a.href, location.href);
      } catch (_) {
        return;
      }
      if (!isSoftNavEligible(targetUrl)) return;

      const sameDoc = canonicalPathname(targetUrl.pathname) === canonicalPathname(location.pathname)
        && targetUrl.search === location.search;
      if (sameDoc) {
        closeMobileMenu();
        if (!targetUrl.hash) {
          e.preventDefault();
          window.scrollTo({ top: 0, behavior: 'smooth' });
        }
        return;
      }

      e.preventDefault();
      closeMobileMenu();
      softNavigate(targetUrl, true);
    });

    window.addEventListener('popstate', function () {
      const targetUrl = new URL(location.href);
      if (isSoftNavEligible(targetUrl)) {
        softNavigate(targetUrl, false);
      }
    });

    // 把当前页也预存入缓存（若用户稍后按返回键或再点回来直接 0ms 命中）
    try {
      const curUrl = new URL(location.href);
      if (isSoftNavEligible(curUrl)) {
        // 仅在空闲时预热当前文档，避免影响首屏加载
        const warmNav = function () {
          document.querySelectorAll('.site-header .site-menu a[href]').forEach(function (a) {
            try {
              const u = new URL(a.href, location.href);
              if (isSoftNavEligible(u) && canonicalPathname(u.pathname) !== canonicalPathname(curUrl.pathname)) {
                prefetchUrl(u);
              }
            } catch (_) {}
          });
        };
        if (typeof requestIdleCallback === 'function') {
          requestIdleCallback(warmNav, { timeout: 2500 });
        } else {
          setTimeout(warmNav, 1200);
        }
      }
    } catch (_) {}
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
    mountCurrentPage: mountCurrentPage,
    detectOS: function () {
      const ua = navigator.userAgent || '';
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
      if (!m) return fallback || 'v0.4.14';
      return m[2] ? ('v' + m[1] + '-' + m[2]) : ('v' + m[1]);
    }
  };

  function boot() {
    siteBase = computeSiteBase();
    normalizeHeaderUrls(document.querySelector('.site-header'));
    // 记录首屏已挂载的专属 CSS
    document.querySelectorAll('link[data-page-css]').forEach(function (link) {
      cssLoaded.set(link.getAttribute('data-page-css'), Promise.resolve());
    });
    syncThemeUI();
    initDelegatedControls();
    if (darkMql && darkMql.addEventListener) {
      darkMql.addEventListener('change', syncThemeUI);
    }
    window.addEventListener('storage', function (e) {
      if (e.key === KEY_PALETTE || e.key === KEY_SCHEME || e.key === KEY_LEGACY_DARK) {
        syncThemeUI();
      }
    });
    initResponsiveHeaders();
    initSoftRouter();
    mountCurrentPage();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
