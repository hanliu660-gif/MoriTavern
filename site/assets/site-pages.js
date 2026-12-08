/* ==========================================================================
   MoriTavern 各页面幂等挂载器（home / downloads / platforms / docs）
   - 配合 site-shell.js 软路由：无刷新切页时只重挂当前页逻辑并清理上一页监听器
   ========================================================================== */
(function () {
  'use strict';

  var homeOtaCache = null;
  var homeOtaPromise = null;
  var docsIndexCache = null;
  var docsIndexPromise = null;

  function loadDownloadData(siteBase) {
    if (window.MoriDownloads) return Promise.resolve(window.MoriDownloads);
    return new Promise(function (resolve, reject) {
      var existing = document.querySelector('script[data-mori-dl-data]');
      if (existing) {
        existing.addEventListener('load', function () { resolve(window.MoriDownloads); });
        existing.addEventListener('error', reject);
        return;
      }
      var s = document.createElement('script');
      s.src = siteBase + 'assets/download-data.js';
      s.setAttribute('data-mori-dl-data', '1');
      s.onload = function () { resolve(window.MoriDownloads); };
      s.onerror = reject;
      document.head.appendChild(s);
    });
  }

  function loadDocsIndex(siteBase) {
    if (docsIndexCache) return Promise.resolve(docsIndexCache);
    if (docsIndexPromise) return docsIndexPromise;
    docsIndexPromise = fetch(siteBase + 'docs/search-index.json')
      .then(function (r) { return r.ok ? r.json() : []; })
      .then(function (data) {
        docsIndexCache = Array.isArray(data) ? data : [];
        return docsIndexCache;
      })
      .catch(function () {
        docsIndexPromise = null;
        return [];
      });
    return docsIndexPromise;
  }

  function escHtml(str) {
    return String(str).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  // -------------------- 1. 首页 --------------------
  function mountHome() {
    var alive = true;
    var os = window.MoriSite ? window.MoriSite.detectOS() : 'windows';
    var dlBtn = document.getElementById('hero-dl-btn');
    var subEl = document.getElementById('hero-sub');

    if (dlBtn) {
      if (os === 'ohos') {
        dlBtn.textContent = '下载鸿蒙版';
        dlBtn.href = 'https://ota.huyasi.top/dl/Apps/MoriTavern-HarmonyOS/MoriTavern-v0.4.12-ohos-arm64-v8a.hap';
      } else if (os === 'android') {
        dlBtn.textContent = '下载 Android APK';
        dlBtn.href = 'https://ota.huyasi.top/dl/Apps/MoriTavern-Android/MoriTavern-v0.4.13-android-arm64.apk';
      } else if (os === 'macos') {
        dlBtn.textContent = '下载 macOS 版';
        dlBtn.href = './platforms.html?os=macos';
      } else if (os === 'linux') {
        dlBtn.textContent = '下载 Linux 版';
        dlBtn.href = './platforms.html?os=linux';
      } else if (os === 'ios') {
        dlBtn.textContent = '查看 iOS 侧载';
        dlBtn.href = './platforms.html?os=ios';
      } else {
        dlBtn.textContent = '下载 Windows 版';
      }
    }

    function applyOta(data) {
      if (!alive || !data) return;
      var win = data.win;
      var apk = data.apk;
      var ver = win ? window.MoriSite.parseVersion(win.name, 'v0.4.13') : 'v0.4.13';
      var winSize = win ? window.MoriSite.fmtBytes(win.size) : '12.51 MB';
      var apkSize = apk ? window.MoriSite.fmtBytes(apk.size) : '15.65 MB';
      var navVer = document.getElementById('nav-ver');
      if (navVer && win) navVer.textContent = ver;
      if (dlBtn && os === 'windows' && win && win.url) dlBtn.href = win.url;
      if (dlBtn && os === 'android' && apk && apk.url) dlBtn.href = apk.url;
      if (subEl) subEl.textContent = ver + ' · Windows ' + winSize + ' · Android ' + apkSize + ' · MIT';
    }

    if (homeOtaCache) {
      applyOta(homeOtaCache);
    } else {
      if (!homeOtaPromise) {
        var metaOrigin = (location.hostname === 'ota.huyasi.top') ? '' : 'https://ota.huyasi.top';
        homeOtaPromise = Promise.all([
          fetch(metaOrigin + '/meta/apps/MoriTavern-Windows.json', { cache: 'no-cache' }).then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; }),
          fetch(metaOrigin + '/meta/apps/MoriTavern-Android.json', { cache: 'no-cache' }).then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; })
        ]).then(function (res) {
          homeOtaCache = { win: res[0] && res[0].latest, apk: res[1] && res[1].latest };
          return homeOtaCache;
        });
      }
      homeOtaPromise.then(applyOta);
    }

    return function () { alive = false; };
  }

  // -------------------- 2. 下载中心 --------------------
  function mountDownloads(ctx) {
    var alive = true;
    var cleanups = [];

    loadDownloadData(ctx.siteBase).then(function (MD) {
      if (!alive || !MD) return;
      var state = MD.getSharedState ? MD.getSharedState() : MD.createInitialState();
      state.channel = MD.getChannel();
      var el = function (id) { return document.getElementById(id); };

      function setLinkAttrs(a, href, external) {
        if (!a) return;
        a.href = href;
        if (external) {
          a.setAttribute('target', '_blank');
          a.setAttribute('rel', 'noopener');
        } else {
          a.removeAttribute('target');
          a.removeAttribute('rel');
        }
      }

      function render() {
        if (!alive) return;
        var isCanary = state.channel === 'canary';
        var rec = MD.getRecommendedForOS(state);
        var mainBtn = el('dl-main-btn');
        var mainTitle = el('dl-main-title');
        var mainSub = el('dl-main-sub');
        var switchTarget = el('dl-switch-target');
        var pill = el('dl-channel-pill');
        var buildDate = el('dl-build-date');
        var ghLink = el('dl-gh-link');
        var shaBtn = el('dl-copy-sha');
        var shaVal = el('dl-sha-value');
        var canaryAlert = el('dl-canary-alert');
        var platformsLink = el('dl-platforms-link');
        if (!mainBtn) return;

        var navVer = el('nav-ver');
        if (navVer) navVer.textContent = state.stable.winPortable.ver;
        el('dl-os-tag').textContent = rec.osLabel;
        el('dl-fmt-tag').textContent = rec.ready ? rec.formatLabel : (rec.fallbackFormat || rec.formatLabel);
        el('dl-canary-stable-ver').textContent = state.stable.winPortable.ver;
        platformsLink.href = isCanary ? './platforms.html?channel=canary' : './platforms.html';

        if (!isCanary) {
          mainBtn.classList.remove('dl-main-btn--canary');
          switchTarget.textContent = 'Canary 版本';
          pill.className = 'dl-meta-pill dl-meta-pill--stable';
          pill.textContent = '正式版';
          canaryAlert.classList.remove('is-visible');

          if (rec.ready && rec.asset) {
            mainTitle.textContent = '下载 ' + rec.asset.ver;
            mainSub.textContent = rec.osLabel + ' ' + rec.formatLabel + ' · ' + rec.asset.size;
            setLinkAttrs(mainBtn, rec.asset.url, false);
            buildDate.textContent = '发布于 ' + MD.fmtDateDot(rec.asset.time);
            setLinkAttrs(ghLink, rec.asset.ghUrl || state.stable.releaseUrl, true);
            if (MD.isHexSha(rec.asset.sha)) {
              shaVal.textContent = rec.asset.sha;
              shaBtn.hidden = false;
            } else {
              shaBtn.hidden = true;
            }
          } else {
            mainTitle.textContent = '查看 ' + rec.osLabel + ' 版本';
            mainSub.textContent = (state.os === 'ios' || state.os === 'ohos') ? '前往查看自签与安装包' : '前往选择对应格式';
            setLinkAttrs(mainBtn, './platforms.html?os=' + encodeURIComponent(state.os), false);
            buildDate.textContent = '最新版本 ' + state.stable.winPortable.ver + ' · ' + MD.fmtDateDot(state.stable.winPortable.time);
            setLinkAttrs(ghLink, state.stable.releaseUrl, true);
            shaBtn.hidden = true;
          }
        } else {
          mainBtn.classList.add('dl-main-btn--canary');
          switchTarget.textContent = '正式版';
          pill.className = 'dl-meta-pill dl-meta-pill--canary';
          pill.textContent = '测试版';

          if (state.canary.available && rec.ready && rec.asset) {
            canaryAlert.classList.remove('is-visible');
            mainTitle.textContent = '下载 Canary';
            mainSub.textContent = rec.osLabel + ' ' + rec.formatLabel + ' · ' + rec.asset.size;
            setLinkAttrs(mainBtn, rec.asset.url, false);
            buildDate.textContent = '构建于 ' + MD.fmtDateDot(rec.asset.time) + ' · 可能不稳定';
            setLinkAttrs(ghLink, state.canary.releaseUrl, true);
            if (MD.isHexSha(rec.asset.sha)) {
              shaVal.textContent = rec.asset.sha;
              shaBtn.hidden = false;
            } else {
              shaBtn.hidden = true;
            }
          } else {
            canaryAlert.classList.add('is-visible');
            mainTitle.textContent = '查看 GitHub Releases';
            mainSub.textContent = '当前暂无更新的测试包';
            setLinkAttrs(mainBtn, MD.RELEASES_PAGE, true);
            buildDate.textContent = '最新正式版 ' + state.stable.winPortable.ver + ' · ' + MD.fmtDateDot(state.stable.winPortable.time);
            setLinkAttrs(ghLink, MD.RELEASES_PAGE, true);
            shaBtn.hidden = true;
          }
        }

        var syncEl = el('dl-sync-note');
        if (syncEl && state.otaSynced === 2) {
          syncEl.innerHTML = '<span class="dl-sync-dot" aria-hidden="true"></span>已同步 Huyasi OTA（' + MD.fmtDateDot(state.stable.winPortable.time) + '）· MIT 开源';
        }
      }

      var switchBtn = el('dl-switch-btn');
      if (switchBtn) {
        var onSwitch = function () {
          state.channel = MD.setChannel(state.channel === 'canary' ? 'stable' : 'canary');
          render();
        };
        switchBtn.addEventListener('click', onSwitch);
        cleanups.push(function () { switchBtn.removeEventListener('click', onSwitch); });
      }

      var copyShaBtn = el('dl-copy-sha');
      if (copyShaBtn) {
        var onCopySha = function () {
          var text = (el('dl-sha-value').textContent || '').trim();
          if (!text || !window.MoriSite) return;
          window.MoriSite.copyText(text).then(function () {
            var prev = copyShaBtn.textContent;
            copyShaBtn.textContent = '✔ 已复制 SHA-256';
            setTimeout(function () { if (alive) copyShaBtn.textContent = prev; }, 1600);
          }).catch(function () {});
        };
        copyShaBtn.addEventListener('click', onCopySha);
        cleanups.push(function () { copyShaBtn.removeEventListener('click', onCopySha); });
      }

      render();
      MD.hydrate(state, render);
    });

    return function () {
      alive = false;
      cleanups.forEach(function (fn) { fn(); });
    };
  }

  // -------------------- 3. 其他平台版本 --------------------
  function mountPlatforms(ctx) {
    var alive = true;
    var cleanups = [];

    loadDownloadData(ctx.siteBase).then(function (MD) {
      if (!alive || !MD) return;
      var state = MD.getSharedState ? MD.getSharedState() : MD.createInitialState();
      state.channel = MD.getChannel();
      var el = function (id) { return document.getElementById(id); };
      var tablist = document.querySelector('#pf-tabs-root [role="tablist"]');
      if (!tablist) return;

      var tabs = Array.prototype.slice.call(tablist.querySelectorAll('[role="tab"]'));
      var panels = Array.prototype.slice.call(document.querySelectorAll('#pf-tabs-root [role="tabpanel"]'));

      function activateTab(tab, focusTab, syncUrl) {
        if (!tab) return;
        tabs.forEach(function (t) {
          var on = t === tab;
          t.setAttribute('aria-selected', on ? 'true' : 'false');
          t.tabIndex = on ? 0 : -1;
        });
        panels.forEach(function (p) {
          var on = p.getAttribute('aria-labelledby') === tab.id;
          if (on) p.removeAttribute('hidden');
          else p.setAttribute('hidden', 'until-found');
        });
        if (typeof tab.scrollIntoView === 'function') {
          try { tab.scrollIntoView({ block: 'nearest', inline: 'nearest' }); } catch (_) {}
        }
        if (focusTab) tab.focus();
        if (syncUrl) {
          try {
            var u = new URL(location.href);
            var osVal = tab.getAttribute('data-os');
            if (osVal) u.searchParams.set('os', osVal);
            history.replaceState(null, '', u.toString());
          } catch (_) {}
        }
      }

      tabs.forEach(function (tab, idx) {
        var onClick = function () { activateTab(tab, false, true); };
        var onKey = function (e) {
          var next = -1;
          if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
          else if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
          else if (e.key === 'Home') next = 0;
          else if (e.key === 'End') next = tabs.length - 1;
          if (next >= 0) {
            e.preventDefault();
            activateTab(tabs[next], true, true);
          }
        };
        tab.addEventListener('click', onClick);
        tab.addEventListener('keydown', onKey);
        cleanups.push(function () {
          tab.removeEventListener('click', onClick);
          tab.removeEventListener('keydown', onKey);
        });
      });

      panels.forEach(function (p) {
        var onMatch = function () {
          var id = p.getAttribute('aria-labelledby');
          var t = id ? document.getElementById(id) : null;
          if (t) activateTab(t, false, false);
        };
        p.addEventListener('beforematch', onMatch);
        cleanups.push(function () { p.removeEventListener('beforematch', onMatch); });
      });

      function applyRow(prefix, asset, fallback) {
        var nameEl = el(prefix + '-name');
        var shaEl = el(prefix + '-sha');
        var sizeEl = el(prefix + '-size');
        var dlEl = el(prefix + '-dl');
        if (!nameEl || !sizeEl || !dlEl) return;

        if (asset && asset.url) {
          nameEl.textContent = asset.name;
          sizeEl.textContent = asset.size || '在线获取';
          dlEl.textContent = '下载';
          dlEl.className = 'pf-action';
          dlEl.href = asset.url;
          dlEl.removeAttribute('target');
          dlEl.removeAttribute('rel');
          if (shaEl) {
            if (MD.isHexSha(asset.sha)) {
              shaEl.setAttribute('data-sha', asset.sha);
              shaEl.hidden = false;
            } else {
              shaEl.hidden = true;
            }
          }
        } else {
          nameEl.textContent = fallback.name;
          sizeEl.textContent = fallback.size;
          dlEl.textContent = fallback.action || 'Releases ↗';
          dlEl.className = 'pf-action pf-action--muted';
          dlEl.href = fallback.href || MD.RELEASES_PAGE;
          dlEl.setAttribute('target', '_blank');
          dlEl.setAttribute('rel', 'noopener');
          if (shaEl) shaEl.hidden = true;
        }
      }

      function render() {
        if (!alive) return;
        var isCanary = state.channel === 'canary';
        var ver = state.stable.winPortable.ver;
        var src = (isCanary && state.canary.available) ? state.canary : state.stable;

        var navVer = el('nav-ver');
        if (navVer) navVer.textContent = ver;
        el('pf-back-link').href = isCanary ? './downloads.html?channel=canary' : './downloads.html';
        el('pf-canary-stable-ver').textContent = ver;

        var pill = el('pf-channel-pill');
        var switchTarget = el('pf-switch-target');
        var canaryAlert = el('pf-canary-alert');
        if (!isCanary) {
          switchTarget.textContent = 'Canary 版本';
          pill.className = 'dl-meta-pill dl-meta-pill--stable';
          pill.textContent = '正式版 · ' + ver;
          canaryAlert.classList.remove('is-visible');
        } else {
          switchTarget.textContent = '正式版';
          pill.className = 'dl-meta-pill dl-meta-pill--canary';
          if (state.canary.available) {
            pill.textContent = '测试版 · ' + MD.fmtDateDot(state.canary.publishedAt || ver);
            canaryAlert.classList.remove('is-visible');
          } else {
            pill.textContent = '测试版 · 暂无更新';
            canaryAlert.classList.add('is-visible');
          }
        }

        applyRow('row-win-portable', src.winPortable || state.stable.winPortable, { name: 'MoriTavern-' + ver + '-win64-portable.zip', size: '12.51 MB' });
        var setupRow = el('row-win-setup');
        if (setupRow) {
          setupRow.hidden = !src.winSetup;
          if (src.winSetup) applyRow('row-win-setup', src.winSetup, { name: 'MoriTavern-' + ver + '-win64-setup.exe', size: '—' });
        }
        var msiRow = el('row-win-msi');
        if (msiRow) {
          msiRow.hidden = !src.winMsi;
          if (src.winMsi) applyRow('row-win-msi', src.winMsi, { name: 'MoriTavern-' + ver + '-win64.msi', size: '—' });
        }
        applyRow('row-mac-arm', src.macArm, { name: 'MoriTavern-' + ver + '-macos-arm64.dmg', size: '云端构建中' });
        applyRow('row-mac-x64', src.macX64, { name: 'MoriTavern-' + ver + '-macos-x64.dmg', size: '云端构建中' });
        applyRow('row-lin-appimage', src.linuxAppImage, { name: 'MoriTavern-' + ver + '-linux-x64.AppImage', size: '云端构建中' });
        applyRow('row-lin-deb', src.linuxDeb, { name: 'MoriTavern-' + ver + '-linux-x64.deb', size: '云端构建中' });
        applyRow('row-lin-rpm', src.linuxRpm, { name: 'MoriTavern-' + ver + '-linux-x64.rpm', size: '云端构建中' });
        applyRow('row-apk', src.apk || state.stable.apk, { name: 'MoriTavern-' + ver + '-android-arm64.apk', size: '15.65 MB' });
        applyRow('row-ios', src.ios, { name: 'MoriTavern-' + ver + '-ios-arm64.ipa', size: 'Beta 流水线就绪' });
        applyRow('row-ohos', src.ohos, { name: 'MoriTavern-' + ver + '-ohos-arm64-v8a.hap', size: 'Beta 流水线就绪' });

        var syncEl = el('pf-sync-note');
        if (syncEl && state.otaSynced === 2) {
          syncEl.innerHTML = '<span class="dl-sync-dot" aria-hidden="true"></span>已同步 Huyasi OTA（' + MD.fmtDateDot(state.stable.winPortable.time) + '）· MIT 开源';
        }
      }

      var switchBtn = el('pf-switch-btn');
      if (switchBtn) {
        var onSwitch = function () {
          state.channel = MD.setChannel(state.channel === 'canary' ? 'stable' : 'canary');
          render();
        };
        switchBtn.addEventListener('click', onSwitch);
        cleanups.push(function () { switchBtn.removeEventListener('click', onSwitch); });
      }

      var jumpAndroid = el('pf-jump-android');
      if (jumpAndroid) {
        var onJump = function () { activateTab(el('pf-tab-android'), true, true); };
        jumpAndroid.addEventListener('click', onJump);
        cleanups.push(function () { jumpAndroid.removeEventListener('click', onJump); });
      }

      var requested = '';
      try {
        requested = (new URLSearchParams(location.search).get('os') || location.hash.replace(/^#/, '')).toLowerCase();
      } catch (_) {}
      var targetOs = ['windows', 'macos', 'linux', 'android', 'ios', 'ohos'].indexOf(requested) >= 0 ? requested : state.os;
      activateTab(el('pf-tab-' + targetOs) || tabs[0], false, false);
      render();
      MD.hydrate(state, render);
    });

    return function () {
      alive = false;
      cleanups.forEach(function (fn) { fn(); });
    };
  }

  // -------------------- 4. 文档站 --------------------
  function mountDocs(ctx) {
    var alive = true;
    var cleanups = [];

    // 一键复制整页 Markdown
    var copyMdBtn = document.getElementById('copy-page-md');
    var rawMdEl = document.getElementById('raw-md');
    if (copyMdBtn && rawMdEl) {
      var onCopyMd = function () {
        var text = rawMdEl.textContent || '';
        if (!window.MoriSite) return;
        window.MoriSite.copyText(text).then(function () {
          var old = copyMdBtn.textContent;
          copyMdBtn.textContent = '已复制 Markdown ✓';
          setTimeout(function () { if (alive) copyMdBtn.textContent = old; }, 1600);
        }).catch(function () {});
      };
      copyMdBtn.addEventListener('click', onCopyMd);
      cleanups.push(function () { copyMdBtn.removeEventListener('click', onCopyMd); });
    }

    // 全站全文即时搜索（懒加载共享 docs/search-index.json 并常驻内存）
    var input = document.getElementById('doc-search');
    var panel = document.getElementById('search-results');
    if (input && panel) {
      var renderHits = function (indexList) {
        if (!alive) return;
        var q = input.value.trim().toLowerCase();
        if (!q) {
          panel.classList.remove('open');
          panel.innerHTML = '';
          return;
        }
        var hits = indexList.filter(function (it) {
          return it.title.toLowerCase().includes(q)
            || it.description.toLowerCase().includes(q)
            || it.text.toLowerCase().includes(q);
        }).slice(0, 8);
        panel.innerHTML = hits.length
          ? hits.map(function (h) {
              var pos = h.text.toLowerCase().indexOf(q);
              var snippet = pos >= 0
                ? '…' + h.text.slice(Math.max(0, pos - 24), pos + 68).trim() + '…'
                : h.description;
              return '<a class="search-hit" href="' + ctx.siteBase + 'docs/' + h.slug + '.html">'
                + '<span class="search-hit-sec">' + escHtml(h.section) + '</span>'
                + '<strong>' + escHtml(h.title) + '</strong>'
                + '<small>' + escHtml(snippet) + '</small>'
                + '</a>';
            }).join('')
          : '<div class="search-hit"><small>未找到匹配内容，换个关键词试试</small></div>';
        panel.classList.add('open');
      };

      var onFocus = function () { loadDocsIndex(ctx.siteBase); };
      var onInput = function () { loadDocsIndex(ctx.siteBase).then(renderHits); };
      var onDocClick = function (e) {
        if (!e.target.closest('.search-box')) panel.classList.remove('open');
      };
      var onDocKey = function (e) {
        if (e.key === '/' && !/INPUT|TEXTAREA|SELECT/.test((document.activeElement || {}).tagName || '')) {
          e.preventDefault();
          loadDocsIndex(ctx.siteBase);
          input.focus();
          input.select();
        } else if (e.key === 'Escape' && document.activeElement === input) {
          input.value = '';
          panel.classList.remove('open');
          input.blur();
        }
      };

      input.addEventListener('focus', onFocus);
      input.addEventListener('input', onInput);
      document.addEventListener('click', onDocClick);
      document.addEventListener('keydown', onDocKey);
      cleanups.push(function () {
        input.removeEventListener('focus', onFocus);
        input.removeEventListener('input', onInput);
        document.removeEventListener('click', onDocClick);
        document.removeEventListener('keydown', onDocKey);
      });
    }

    // 右侧本页目录滚动联动高亮
    var tocLinks = Array.prototype.slice.call(document.querySelectorAll('[data-toc-target]'));
    if (tocLinks.length && typeof IntersectionObserver !== 'undefined') {
      var headings = [];
      tocLinks.forEach(function (link) {
        var el = document.getElementById(link.getAttribute('data-toc-target'));
        if (el) headings.push(el);
      });
      var setActive = function (id) {
        tocLinks.forEach(function (l) {
          l.classList.toggle('active', l.getAttribute('data-toc-target') === id);
        });
      };
      var io = new IntersectionObserver(function (entries) {
        var visible = entries.filter(function (en) { return en.isIntersecting; });
        if (visible.length) setActive(visible[0].target.id);
      }, { rootMargin: '-80px 0px -70% 0px', threshold: 0 });
      headings.forEach(function (h) { io.observe(h); });
      if (headings[0]) setActive(headings[0].id);
      cleanups.push(function () { io.disconnect(); });
    }

    return function () {
      alive = false;
      cleanups.forEach(function (fn) { fn(); });
    };
  }

  window.MoriPages = {
    home: mountHome,
    downloads: mountDownloads,
    platforms: mountPlatforms,
    docs: mountDocs
  };
})();
