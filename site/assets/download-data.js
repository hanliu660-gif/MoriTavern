/* 下载中心与平台页的公开安装包记录。
   优先使用各来源的实时数据，连接失败时保留已核对的随站快照。 */
(function () {
  'use strict';

  var REPO = 'hanliu660-gif/MoriTavern';
  var RELEASES_PAGE = 'https://github.com/' + REPO + '/releases';
  var META_ORIGIN = (location.hostname === 'ota.huyasi.top') ? '' : 'https://ota.huyasi.top';

  var LATEST_VER = 'v0.5.3';
  var LATEST_DATE = '2026-12-13';

  // v0.5.3 公开发布记录。各渠道独立保存摘要，联网失败时也能校验同一份文件。
  var RELEASE_ASSETS = [
    {"name": "MoriTavern-v0.5.3-android-arm64.apk", "size": 16755723, "digest": "sha256:0fe15d579eca8ced6451fd476aa9a9b679148b536aea9ae173fd1fa1d1562d05"},
    {"name": "MoriTavern-v0.5.3-linux-x64.AppImage", "size": 105060856, "digest": "sha256:46f67b8599828a414649508b72ff6525e9a2fd9f96ddb01a66b194c3c55b4c00"},
    {"name": "MoriTavern-v0.5.3-linux-x64.deb", "size": 29238664, "digest": "sha256:09dfc4b4e00c97b68bbc70cccf82c0d66ff4731c41c0882359e8aade34365a85"},
    {"name": "MoriTavern-v0.5.3-linux-x64.rpm", "size": 29237988, "digest": "sha256:ea8bf431c45e8426ef077c0dfe66ad18422f62eb38ecd13bf2a16cc4e8f5e18f"},
    {"name": "MoriTavern-v0.5.3-macos-arm64.dmg", "size": 29124935, "digest": "sha256:26dc0fa88816843ba1aec99b09263072db78fd7984ebe0267eef2e3746b081c3"},
    {"name": "MoriTavern-v0.5.3-macos-x64.dmg", "size": 30507160, "digest": "sha256:2d80dadbab9332304f791f4112e065f4a0e1ffe63337ece8ac0bc172057233be"},
    {"name": "MoriTavern-v0.5.3-ohos-arm64-v8a.hap", "size": 13440192, "digest": "sha256:5be0cd4a7bc2767bae0455d735629229e2f42973895c630465098a262f6f234e"},
    {"name": "MoriTavern-v0.5.3-win64-portable.zip", "size": 13488547, "digest": "sha256:a37a58cb6d239b393c012fb22a02aed0ea1afdf07a44538a1030cdaa7d495610"}
  ];
  var OTA_ASSETS = [
    {"name": "MoriTavern-v0.5.3-win64-portable.zip", "size": 13488547, "sha256": "a37a58cb6d239b393c012fb22a02aed0ea1afdf07a44538a1030cdaa7d495610", "url": "https://ota.huyasi.top/dl/Apps/MoriTavern-Windows/MoriTavern-v0.5.3-win64-portable.zip"},
    {"name": "MoriTavern-v0.5.3-android-arm64.apk", "size": 16755723, "sha256": "0fe15d579eca8ced6451fd476aa9a9b679148b536aea9ae173fd1fa1d1562d05", "url": "https://ota.huyasi.top/dl/Apps/MoriTavern-Android/MoriTavern-v0.5.3-android-arm64.apk"},
    {"name": "MoriTavern-v0.5.3-ohos-arm64-v8a.hap", "size": 13441006, "sha256": "4adf8877958f0c9dfe4e013011ec734fc60b668f8d166a6ea22d97267a28791a", "url": "https://ota.huyasi.top/dl/Apps/MoriTavern-HarmonyOS/MoriTavern-v0.5.3-ohos-arm64-v8a.hap"}
  ];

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
    if (window.MoriSite?.detectOS) return window.MoriSite.detectOS();
    var ua = navigator.userAgent || '';
    var uadPlatform = (navigator.userAgentData && navigator.userAgentData.platform) ? String(navigator.userAgentData.platform) : '';
    // 纯血鸿蒙（HarmonyOS NEXT 5.0+）浏览器/微信/ArkWeb 会携带 OpenHarmony 或 ArkWeb（有时同时带 Android 兼容串），优先识别为 ohos
    if (/OpenHarmony|ArkWeb/i.test(ua) || /OpenHarmony/i.test(uadPlatform)) return 'ohos';
    if (/iPhone|iPad|iPod/i.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return 'ios';
    if (/Android/i.test(ua)) return 'android';
    if (/Macintosh|Mac OS X/i.test(ua)) return 'macos';
    if (/Linux/i.test(ua)) return 'linux';
    if (/Windows/i.test(ua)) return 'windows';
    return 'windows';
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
    var release = RELEASES_PAGE + '/tag/' + LATEST_VER;
    var stable = extractReleaseAssets({
      html_url: release, tag_name: LATEST_VER, published_at: LATEST_DATE,
      assets: RELEASE_ASSETS.map(function (item) {
        return Object.assign({ browser_download_url: RELEASES_PAGE + '/download/' + LATEST_VER + '/' + item.name }, item);
      })
    });
    ['winPortable', 'apk', 'ohos'].forEach(function (slot, i) {
      stable[slot] = withMirror(OTA_ASSETS[i], stable[slot]);
    });

    return {
      repo: REPO,
      releasesPage: RELEASES_PAGE,
      os: detectPlatform(),
      otaSynced: 0,
      stable: stable
    };
  }

  // 同一文件名在各渠道可能对应不同的构建，不能跨来源借用校验值或大小。
  function withMirror(item, github) {
    if (!item || typeof item.name !== 'string' || !/^MoriTavern-v[0-9]+[.][0-9]+[.][0-9]+(?:[.]\d+)?-(?:win64-|android-|ohos-)[a-zA-Z0-9_.-]+$/.test(item.name) || !isHexSha(item.sha256) || !(item.size > 0) ||
        !/^https:\/\/ota\.huyasi\.top\/dl\/Apps\/MoriTavern-(Windows|Android|HarmonyOS)\//.test(item.url) ||
        !item.url.endsWith('/' + item.name)) return github;
    var ver = parseVer(item.name);
    return {
      ver: ver, name: item.name, size: fmtBytes(item.size),
      time: String(item.updated_at || (github && github.time) || LATEST_DATE).slice(0, 10),
      sha: item.sha256, url: item.url, source: 'Huyasi OTA',
      ghUrl: RELEASES_PAGE + '/tag/' + ver,
      backup: github && github.name === item.name ? github : null
    };
  }

  function makeAssetInfo(rel, asset) {
    if (!asset || typeof asset.browser_download_url !== 'string' ||
        !asset.browser_download_url.startsWith(RELEASES_PAGE + '/download/')) return null;
    var dateStr = (rel.published_at || rel.created_at || '').slice(0, 10);
    var sha = '';
    if (typeof asset.digest === 'string' && asset.digest.indexOf('sha256:') === 0) {
      sha = asset.digest.slice(7);
    }
    return {
      ver: parseVer(asset.name, rel.tag_name || LATEST_VER),
      name: asset.name,
      size: fmtBytes(asset.size) || '在线获取',
      time: dateStr || LATEST_DATE,
      sha: sha,
      url: asset.browser_download_url,
      ghUrl: rel.html_url?.startsWith(RELEASES_PAGE + '/tag/') ? rel.html_url : RELEASES_PAGE,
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
    });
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

  function hydrate(state, notify) {
    // 同时加载两个来源，始终按来源与文件名匹配备用包。
    var slots = ['winPortable', 'apk', 'ohos'];
    var mirrors = slots.map(function (slot) { return state.stable[slot]; });
    var github = slots.map(function (slot) { return state.stable[slot].backup; });
    function updatePackages() {
      slots.forEach(function (slot, i) {
        var primary = mirrors[i];
        var second = github[i];
        primary.backup = second && primary.name === second.name ? second : null;
        state.stable[slot] = primary;
      });
      notify();
    }
    function request(url) {
      var controller = new AbortController();
      var timer = setTimeout(function () { controller.abort(); }, 8000);
      return fetch(url, { cache: 'no-cache', signal: controller.signal })
        .then(function (r) { return r.ok ? r.json() : null; })
        .catch(function () { return null; })
        .finally(function () { clearTimeout(timer); });
    }
    ['Windows', 'Android', 'HarmonyOS'].forEach(function (os, i) {
      request(META_ORIGIN + '/meta/apps/MoriTavern-' + os + '.json').then(function (res) {
        var item = res && res.latest;
        if (!item || typeof item.url !== 'string' || !item.url.includes('/MoriTavern-' + os + '/')) return;
        var candidate = withMirror(item, null);
        if (!candidate) return;
        mirrors[i] = candidate;
        state.otaSynced++;
        updatePackages();
      });
    });

    request('https://api.github.com/repos/' + REPO + '/releases?per_page=10').then(function (releases) {
      if (!Array.isArray(releases)) { notify(); return; }
      var stable = releases.filter(function (r) {
        return r && !r.draft && !r.prerelease && /^v?\d+\.\d+\.\d+(?:\.\d+)?$/.test(r.tag_name || '');
      });
      var picked = {};
      stable.forEach(function (rel) {
        var bundle = extractReleaseAssets(rel);
        if (!bundle) return;
        Object.keys(createEmptyBundle()).forEach(function (slot) {
          if (picked[slot] || !bundle[slot]) return;
          var i = slots.indexOf(slot);
          if (i >= 0) github[i] = bundle[slot];
          else state.stable[slot] = bundle[slot];
          picked[slot] = true;
        });
      });
      updatePackages();
    });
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
    createInitialState: createInitialState,
    hydrate: hydrate
  };
})();
