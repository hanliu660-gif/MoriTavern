/* ==========================================================================
   MoriTavern（森屿酒馆）下载数据与实时水合引擎
   - 供 downloads.html（推荐下载首屏）与 platforms.html（其他平台版本）共享
   - 双源策略：优先 Huyasi OTA 国内直链 JSON + 单次 GitHub Releases 多平台水合
   - 断网或 GitHub API 限流（403）时静默降级至内嵌最新校验快照，零控制台报错
   ========================================================================== */
(function () {
  'use strict';

  var REPO = 'hanliu660-gif/MoriTavern';
  var RELEASES_PAGE = 'https://github.com/' + REPO + '/releases';
  var META_ORIGIN = (location.hostname === 'ota.huyasi.top') ? '' : 'https://ota.huyasi.top';

  var LATEST_VER = 'v0.5.3';
  var LATEST_DATE = '2026-12-13';
  var MULTI_VER = 'v0.4.12';
  var MULTI_DATE = '2026-12-08';

  function fmtDateDot(s) {
    return String(s || LATEST_DATE).slice(0, 10).replace(/-/g, '.');
  }

  function fmtBytes(n) {
    if (window.MoriSite && typeof window.MoriSite.fmtBytes === 'function') {
      return window.MoriSite.fmtBytes(n);
    }
    if (!Number.isFinite(n) || n <= 0) return '';
    return (n / (1024 * 1024)).toFixed(2) + ' MB';
  }

  function parseVer(name, fb) {
    if (window.MoriSite && typeof window.MoriSite.parseVersion === 'function') {
      return window.MoriSite.parseVersion(name, fb || LATEST_VER);
    }
    var m = String(name || '').match(/v?(\d+\.\d+\.\d+(?:\.\d+)?)(?:-(st\.\d+|beta\.\d+|rc\.\d+|canary[.\w-]*))?/i);
    if (!m) return fb || LATEST_VER;
    return m[2] ? ('v' + m[1] + '-' + m[2]) : ('v' + m[1]);
  }

  function isHexSha(s) {
    return /^[0-9a-f]{64}$/i.test(String(s || '').trim());
  }

  function detectPlatform() {
    var ua = navigator.userAgent || '';
    var uadPlatform = (navigator.userAgentData && navigator.userAgentData.platform) ? String(navigator.userAgentData.platform) : '';
    // 纯血鸿蒙（HarmonyOS NEXT 5.0+）浏览器/微信/ArkWeb 会携带 OpenHarmony 或 ArkWeb（有时同时带 Android 兼容串），优先识别为 ohos
    if (/OpenHarmony|ArkWeb/i.test(ua) || /OpenHarmony/i.test(uadPlatform)) return 'ohos';
    if (/iPhone|iPad|iPod/i.test(ua)) return 'ios';
    if (/Android/i.test(ua)) return 'android';
    if (/Macintosh|Mac OS X/i.test(ua)) return 'macos';
    if (/Linux/i.test(ua)) return 'linux';
    if (/Windows/i.test(ua)) return 'windows';
    return 'windows';
  }

  function getChannelFromUrlOrStorage() {
    try {
      var q = new URLSearchParams(location.search).get('channel');
      if (q === 'canary' || q === 'stable') return q;
    } catch (_) {}
    if (window.MoriSite && typeof window.MoriSite.getChannel === 'function') {
      return window.MoriSite.getChannel();
    }
    return 'stable';
  }

  function setChannelState(ch) {
    var next = ch === 'canary' ? 'canary' : 'stable';
    if (window.MoriSite && typeof window.MoriSite.setChannel === 'function') {
      window.MoriSite.setChannel(next);
    }
    try {
      var u = new URL(location.href);
      if (next === 'canary') u.searchParams.set('channel', 'canary');
      else u.searchParams.delete('channel');
      history.replaceState(null, '', u.toString());
    } catch (_) {}
    return next;
  }

  function createEmptyBundle() {
    return {
      releaseUrl: RELEASES_PAGE,
      publishedAt: '',
      winPortable: null,
      winSetup: null,
      winMsi: null,
      macArm: null,
      macX64: null,
      linuxAppImage: null,
      linuxDeb: null,
      linuxRpm: null,
      apk: null,
      ios: null,
      ohos: null
    };
  }

  function createInitialState() {
    var stable = createEmptyBundle();
    var multiRelUrl = RELEASES_PAGE + '/tag/' + MULTI_VER;
    var relDlBase = 'https://github.com/' + REPO + '/releases/download/' + MULTI_VER + '/';
    stable.releaseUrl = RELEASES_PAGE + '/tag/' + LATEST_VER;
    stable.publishedAt = LATEST_DATE;
    stable.winPortable = {
      ver: LATEST_VER,
      name: 'MoriTavern-v0.5.3-win64-portable.zip',
      size: '12.57 MB',
      time: LATEST_DATE,
      sha: '6c3cb2e295155d38fb46f90687322b9092f2b3dc176da721e39a8fa075647dfe',
      url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-Windows/MoriTavern-v0.5.3-win64-portable.zip',
      ghUrl: stable.releaseUrl,
      source: 'Huyasi OTA'
    };
    stable.macArm = {
      ver: MULTI_VER,
      name: 'MoriTavern-v0.4.12-macos-arm64.dmg',
      size: '26.99 MB',
      time: MULTI_DATE,
      sha: '6365de931ec9ba37cac4d32ee0d788a62625437c1a5be3ff41a9bae5097807bb',
      url: relDlBase + 'MoriTavern-v0.4.12-macos-arm64.dmg',
      ghUrl: multiRelUrl,
      source: 'GitHub Releases'
    };
    stable.macX64 = {
      ver: MULTI_VER,
      name: 'MoriTavern-v0.4.12-macos-x64.dmg',
      size: '28.30 MB',
      time: MULTI_DATE,
      sha: '346adc8d6d7149870899f8deff0970d062569678ac9a88d888016a74bdf891b6',
      url: relDlBase + 'MoriTavern-v0.4.12-macos-x64.dmg',
      ghUrl: multiRelUrl,
      source: 'GitHub Releases'
    };
    stable.linuxAppImage = {
      ver: MULTI_VER,
      name: 'MoriTavern-v0.4.12-linux-x64.AppImage',
      size: '99.43 MB',
      time: MULTI_DATE,
      sha: 'ee73ebb93563154927046ebbfc074e74c4981f7ad42a662820dfe63e50b31d0d',
      url: relDlBase + 'MoriTavern-v0.4.12-linux-x64.AppImage',
      ghUrl: multiRelUrl,
      source: 'GitHub Releases'
    };
    stable.linuxDeb = {
      ver: MULTI_VER,
      name: 'MoriTavern-v0.4.12-linux-x64.deb',
      size: '27.05 MB',
      time: MULTI_DATE,
      sha: 'e614c469dbff558b4f21024957152a990b8bf14bbcbacf13740f87c986ffe124',
      url: relDlBase + 'MoriTavern-v0.4.12-linux-x64.deb',
      ghUrl: multiRelUrl,
      source: 'GitHub Releases'
    };
    stable.linuxRpm = {
      ver: MULTI_VER,
      name: 'MoriTavern-v0.4.12-linux-x64.rpm',
      size: '27.05 MB',
      time: MULTI_DATE,
      sha: 'ae1facd4e4b41aa4918c935cc7ed68f2ece305abc35acb6fc9e7ac297e9ad531',
      url: relDlBase + 'MoriTavern-v0.4.12-linux-x64.rpm',
      ghUrl: multiRelUrl,
      source: 'GitHub Releases'
    };
    stable.apk = {
      ver: LATEST_VER,
      name: 'MoriTavern-v0.5.3-android-arm64.apk',
      size: '20.39 MB',
      time: LATEST_DATE,
      sha: 'e45e637cd40bf01ce256faa1a08a488bf82c4110607b96ca478aa87b85381c5b',
      url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-Android/MoriTavern-v0.5.3-android-arm64.apk',
      ghUrl: stable.releaseUrl,
      source: 'Huyasi OTA'
    };
    stable.ohos = {
      ver: LATEST_VER,
      name: 'MoriTavern-v0.5.3-ohos-arm64-v8a.hap',
      size: '12.82 MB',
      time: LATEST_DATE,
      sha: '4adf8877958f0c9dfe4e013011ec734fc60b668f8d166a6ea22d97267a28791a',
      url: 'https://ota.huyasi.top/dl/Apps/MoriTavern-HarmonyOS/MoriTavern-v0.5.3-ohos-arm64-v8a.hap',
      ghUrl: stable.releaseUrl,
      source: 'Huyasi OTA'
    };

    var canary = createEmptyBundle();
    canary.available = false;
    canary.checked = false;

    return {
      repo: REPO,
      releasesPage: RELEASES_PAGE,
      channel: getChannelFromUrlOrStorage(),
      os: detectPlatform(),
      otaSynced: 0,
      ghChecked: false,
      stable: stable,
      canary: canary
    };
  }

  function makeAssetInfo(rel, asset) {
    if (!asset || !asset.browser_download_url) return null;
    var dateStr = (rel.published_at || rel.created_at || '').slice(0, 10);
    var sha = '';
    if (typeof asset.digest === 'string' && asset.digest.indexOf('sha256:') === 0) {
      sha = asset.digest.slice(7);
    }
    return {
      ver: parseVer(rel.tag_name || asset.name, rel.tag_name || LATEST_VER),
      name: asset.name,
      size: fmtBytes(asset.size) || '在线获取',
      time: dateStr || LATEST_DATE,
      sha: sha,
      url: asset.browser_download_url,
      ghUrl: rel.html_url || RELEASES_PAGE,
      source: 'GitHub Releases'
    };
  }

  function extractReleaseAssets(rel) {
    if (!rel || !Array.isArray(rel.assets) || !rel.assets.length) return null;
    var assets = rel.assets;
    var find = function (re) {
      return assets.find(function (a) { return a && typeof a.name === 'string' && re.test(a.name); });
    };

    var winPortable = find(/win.*portable.*\.zip$/i) || find(/win.*\.zip$/i) || find(/win.*portable.*\.exe$/i);
    var winSetup = find(/(?:setup|nsis|installer).*\.exe$/i) || find(/win.*x64\.exe$/i);
    var winMsi = find(/\.msi$/i);
    var macArm = find(/(?:macos|darwin|osx).*(?:arm64|aarch64).*\.dmg$/i) || find(/(?:arm64|aarch64).*\.dmg$/i);
    var macX64 = find(/(?:macos|darwin|osx).*(?:x64|x86_64|intel).*\.dmg$/i) || find(/(?:x64|x86_64|intel).*\.dmg$/i);
    var linuxAppImage = find(/linux.*\.AppImage$/i) || find(/\.AppImage$/i);
    var linuxDeb = find(/linux.*\.deb$/i) || find(/\.deb$/i);
    var linuxRpm = find(/linux.*\.rpm$/i) || find(/\.rpm$/i);
    var apk = assets.find(function (a) {
      return a && typeof a.name === 'string' && /\.apk$/i.test(a.name) && !/unsigned/i.test(a.name);
    }) || find(/\.apk$/i);
    var ios = find(/ios.*arm64.*\.ipa$/i) || find(/\.ipa$/i);
    var ohos = find(/ohos.*arm64.*\.hap$/i) || find(/\.hap$/i);

    return {
      releaseUrl: rel.html_url || RELEASES_PAGE,
      publishedAt: (rel.published_at || rel.created_at || '').slice(0, 10),
      winPortable: makeAssetInfo(rel, winPortable),
      winSetup: makeAssetInfo(rel, winSetup),
      winMsi: makeAssetInfo(rel, winMsi),
      macArm: makeAssetInfo(rel, macArm),
      macX64: makeAssetInfo(rel, macX64),
      linuxAppImage: makeAssetInfo(rel, linuxAppImage),
      linuxDeb: makeAssetInfo(rel, linuxDeb),
      linuxRpm: makeAssetInfo(rel, linuxRpm),
      apk: makeAssetInfo(rel, apk),
      ios: makeAssetInfo(rel, ios),
      ohos: makeAssetInfo(rel, ohos)
    };
  }

  function hasAnyAsset(bundle) {
    if (!bundle) return false;
    return Boolean(
      bundle.winPortable || bundle.winSetup || bundle.winMsi ||
      bundle.macArm || bundle.macX64 ||
      bundle.linuxAppImage || bundle.linuxDeb || bundle.linuxRpm ||
      bundle.apk || bundle.ios || bundle.ohos
    );
  }

  var sharedState = null;
  var hydrateSubscribers = [];
  var hydrateStarted = false;

  function getSharedState() {
    if (!sharedState) sharedState = createInitialState();
    return sharedState;
  }

  function hydrate(state, onUpdate) {
    var notify = function () {
      if (typeof onUpdate === 'function') onUpdate(state);
    };
    if (state === sharedState) {
      if (typeof onUpdate === 'function' && hydrateSubscribers.indexOf(onUpdate) === -1) {
        hydrateSubscribers.push(onUpdate);
      }
      if (hydrateStarted) {
        notify();
        return;
      }
      hydrateStarted = true;
      notify = function () {
        hydrateSubscribers.slice().forEach(function (fn) {
          try { fn(state); } catch (_) {}
        });
      };
    }

    // 1. Huyasi OTA（Windows / Android / 鸿蒙 国内高速直链 + SHA256，免限流）
    Promise.all([
      fetch(META_ORIGIN + '/meta/apps/MoriTavern-Windows.json', { cache: 'no-cache' })
        .then(function (r) { return r.ok ? r.json() : null; })
        .catch(function () { return null; }),
      fetch(META_ORIGIN + '/meta/apps/MoriTavern-Android.json', { cache: 'no-cache' })
        .then(function (r) { return r.ok ? r.json() : null; })
        .catch(function () { return null; }),
      fetch(META_ORIGIN + '/meta/apps/MoriTavern-HarmonyOS.json', { cache: 'no-cache' })
        .then(function (r) { return r.ok ? r.json() : null; })
        .catch(function () { return null; })
    ]).then(function (res) {
      var synced = 0;
      if (res[0] && res[0].latest) {
        var w = res[0].latest;
        state.stable.winPortable = {
          ver: parseVer(w.name, state.stable.winPortable.ver),
          name: w.name || state.stable.winPortable.name,
          size: fmtBytes(w.size) || state.stable.winPortable.size,
          time: (w.updated_at || state.stable.winPortable.time).slice(0, 10),
          sha: w.sha256 || state.stable.winPortable.sha,
          url: w.url || state.stable.winPortable.url,
          ghUrl: state.stable.releaseUrl,
          source: 'Huyasi OTA'
        };
        synced++;
      }
      if (res[1] && res[1].latest) {
        var a = res[1].latest;
        state.stable.apk = {
          ver: parseVer(a.name, state.stable.apk.ver),
          name: a.name || state.stable.apk.name,
          size: fmtBytes(a.size) || state.stable.apk.size,
          time: (a.updated_at || state.stable.apk.time).slice(0, 10),
          sha: a.sha256 || state.stable.apk.sha,
          url: a.url || state.stable.apk.url,
          ghUrl: state.stable.releaseUrl,
          source: 'Huyasi OTA'
        };
        synced++;
      }
      if (res[2] && res[2].latest) {
        var h = res[2].latest;
        state.stable.ohos = {
          ver: parseVer(h.name, state.stable.ohos ? state.stable.ohos.ver : LATEST_VER),
          name: h.name || (state.stable.ohos && state.stable.ohos.name) || 'MoriTavern-v0.4.12-ohos-arm64-v8a.hap',
          size: fmtBytes(h.size) || (state.stable.ohos && state.stable.ohos.size) || '12.41 MB',
          time: (h.updated_at || LATEST_DATE).slice(0, 10),
          sha: h.sha256 || (state.stable.ohos && state.stable.ohos.sha) || '',
          url: h.url || (state.stable.ohos && state.stable.ohos.url) || '',
          ghUrl: state.stable.releaseUrl,
          source: 'Huyasi OTA'
        };
      }
      state.otaSynced = synced;
      notify();
    });

    // 2. 单次 GitHub Releases API 请求水合全 6 平台 + 金丝雀通道（仅用非空产物覆盖，不冲掉 OTA 直链）
    fetch('https://api.github.com/repos/' + REPO + '/releases?per_page=10', {
      headers: { Accept: 'application/vnd.github+json' }
    })
      .then(function (r) { return r.ok ? r.json() : null; })
      .catch(function () { return null; })
      .then(function (releases) {
        if (Array.isArray(releases)) {
          var stableRels = releases.filter(function (rel) {
            return rel && !rel.draft && !rel.prerelease && !/canary/i.test(rel.tag_name || '');
          });
          if (stableRels.length) {
            var latestRel = stableRels[0];
            var latestRelUrl = latestRel.html_url || RELEASES_PAGE;
            var latestRelDate = (latestRel.published_at || latestRel.created_at || '').slice(0, 10);
            state.stable.releaseUrl = latestRelUrl;
            state.stable.publishedAt = latestRelDate || state.stable.publishedAt;
            if (state.stable.winPortable) state.stable.winPortable.ghUrl = latestRelUrl;
            if (state.stable.apk) state.stable.apk.ghUrl = latestRelUrl;
            if (state.stable.ohos) state.stable.ohos.ghUrl = latestRelUrl;

            // 从最新正式版向前逐项回填各端产物：当新版本仅构建 Windows + Android 时，
            // macOS / Linux / iOS / 鸿蒙 自动沿用最近一次包含该端产物的正式版，不出现断链或空白
            var picked = {};
            var ghSlots = ['winSetup', 'winMsi', 'macArm', 'macX64', 'linuxAppImage', 'linuxDeb', 'linuxRpm', 'ios'];
            stableRels.forEach(function (rel) {
              var a = extractReleaseAssets(rel);
              if (!a) return;
              ghSlots.forEach(function (slot) {
                if (!picked[slot] && a[slot]) {
                  state.stable[slot] = a[slot];
                  picked[slot] = true;
                }
              });
              if (!picked.ohos && a.ohos && (!state.stable.ohos || state.stable.ohos.source !== 'Huyasi OTA')) {
                state.stable.ohos = a.ohos;
                picked.ohos = true;
              }
            });
          }

          var canaryRel = releases.find(function (rel) {
            return rel && !rel.draft && (rel.prerelease || /canary/i.test(rel.tag_name || ''));
          });
          var canaryAssets = extractReleaseAssets(canaryRel);
          if (canaryAssets && hasAnyAsset(canaryAssets)) {
            state.canary = Object.assign(createEmptyBundle(), canaryAssets, {
              available: true,
              checked: true
            });
          } else {
            state.canary.checked = true;
          }
        } else {
          state.canary.checked = true;
        }
        state.ghChecked = true;
        notify();
      });
  }

  function getRecommendedForOS(state) {
    var isCanary = state.channel === 'canary';
    var os = state.os;
    var bundle = isCanary ? state.canary : state.stable;

    var osLabelMap = {
      windows: 'Windows',
      macos: 'macOS',
      linux: 'Linux',
      android: 'Android',
      ios: 'iOS',
      ohos: '鸿蒙'
    };
    var osLabel = osLabelMap[os] || 'Windows';

    if (isCanary && !state.canary.available) {
      return {
        ready: false,
        canaryEmpty: true,
        osLabel: osLabel,
        formatLabel: '待发布',
        asset: null,
        ver: state.stable.winPortable.ver,
        date: state.stable.winPortable.time
      };
    }

    if (os === 'android') {
      return {
        ready: Boolean(bundle.apk),
        osLabel: 'Android',
        formatLabel: 'ARM64 APK',
        asset: bundle.apk,
        fallbackFormat: 'ARM64 签名版',
        ver: (bundle.apk && bundle.apk.ver) || LATEST_VER,
        date: (bundle.apk && bundle.apk.time) || LATEST_DATE
      };
    }
    if (os === 'macos') {
      var macAsset = bundle.macArm || bundle.macX64;
      return {
        ready: Boolean(macAsset),
        osLabel: 'macOS',
        formatLabel: bundle.macArm ? 'Apple Silicon' : (bundle.macX64 ? 'Intel DMG' : 'DMG'),
        asset: macAsset,
        fallbackFormat: 'Apple Silicon / Intel',
        ver: (macAsset && macAsset.ver) || state.stable.winPortable.ver,
        date: (macAsset && macAsset.time) || state.stable.winPortable.time
      };
    }
    if (os === 'linux') {
      var linAsset = bundle.linuxAppImage || bundle.linuxDeb || bundle.linuxRpm;
      return {
        ready: Boolean(linAsset),
        osLabel: 'Linux',
        formatLabel: bundle.linuxAppImage ? 'AppImage' : (bundle.linuxDeb ? 'DEB' : (bundle.linuxRpm ? 'RPM' : 'AppImage')),
        asset: linAsset,
        fallbackFormat: 'AppImage / .deb / .rpm',
        ver: (linAsset && linAsset.ver) || state.stable.winPortable.ver,
        date: (linAsset && linAsset.time) || state.stable.winPortable.time
      };
    }
    if (os === 'ios') {
      return {
        ready: Boolean(bundle.ios),
        osLabel: 'iOS',
        formatLabel: '侧载 IPA',
        asset: bundle.ios,
        fallbackFormat: 'Beta 侧载 IPA',
        ver: (bundle.ios && bundle.ios.ver) || state.stable.winPortable.ver,
        date: (bundle.ios && bundle.ios.time) || state.stable.winPortable.time
      };
    }
    if (os === 'ohos') {
      return {
        ready: Boolean(bundle.ohos),
        osLabel: '鸿蒙',
        formatLabel: '原生 HAP',
        asset: bundle.ohos,
        fallbackFormat: 'HarmonyOS NEXT',
        ver: (bundle.ohos && bundle.ohos.ver) || state.stable.winPortable.ver,
        date: (bundle.ohos && bundle.ohos.time) || state.stable.winPortable.time
      };
    }

    // Windows 默认：优先便携版（当前主力 12.51 MB），如仅存在安装版则自动切换
    var winAsset = bundle.winPortable || bundle.winSetup || bundle.winMsi;
    var winFmt = bundle.winPortable ? '便携版' : (bundle.winSetup ? '安装版' : '便携版');
    return {
      ready: Boolean(winAsset),
      osLabel: 'Windows',
      formatLabel: winFmt,
      asset: winAsset,
      fallbackFormat: '便携版',
      ver: (winAsset && winAsset.ver) || LATEST_VER,
      date: (winAsset && winAsset.time) || LATEST_DATE
    };
  }

  window.MoriDownloads = {
    REPO: REPO,
    RELEASES_PAGE: RELEASES_PAGE,
    LATEST_VER: LATEST_VER,
    LATEST_DATE: LATEST_DATE,
    fmtDateDot: fmtDateDot,
    fmtBytes: fmtBytes,
    parseVer: parseVer,
    isHexSha: isHexSha,
    detectPlatform: detectPlatform,
    getChannel: getChannelFromUrlOrStorage,
    setChannel: setChannelState,
    createInitialState: createInitialState,
    getSharedState: getSharedState,
    hydrate: hydrate,
    getRecommendedForOS: getRecommendedForOS
  };
})();
