/*
 * 夜间模式、世界观主题与动效首帧引导。
 *
 * 与 web/src/theme.ts 的契约:**存储键、默认值、白名单与旧 ID 映射逐字一致**。
 * 这里只用 ES5(window.localStorage / matchMedia / setAttribute),不依赖构建工具。
 */
(function () {
  /* 恢复原生 window.confirm 与 window.alert:清除 Tauri dialog 插件预注入的异步覆写 */
  try {
    if (typeof window !== 'undefined') {
      if (Object.prototype.hasOwnProperty.call(window, 'confirm')) delete window.confirm;
      if (Object.prototype.hasOwnProperty.call(window, 'alert')) delete window.alert;
    }
  } catch (e) {
    /* 忽略只读环境异常 */
  }

  var STORAGE_KEY = 'kedai.theme-mode.v1';
  var REGISTRY_STORAGE_KEY = 'kedai.theme.v1';
  var DEFAULT_MODE = 'system';
  var PALETTE_IDS = ['dusk', 'lagoon', 'lodge', 'celadon-matte'];
  // 划掉进程时 WebView 的写盘可能滞后。首帧和阅读页都以同一对原生偏好为准。
  var launch = null;
  try {
    var bridge = window.KedaiSystemBars;
    if (bridge && typeof bridge.getLaunchTheme === 'function') {
      var pair = bridge.getLaunchTheme().split('|');
      if (pair.length === 2 && PALETTE_IDS.indexOf(pair[0]) >= 0 &&
          (pair[1] === 'light' || pair[1] === 'dark' || pair[1] === 'system')) launch = pair;
    }
  } catch (e) { /* 旧壳或桥接尚不可用，沿用本地偏好。 */ }
  var mode = DEFAULT_MODE;
  try {
    var raw = launch ? launch[1] : window.localStorage.getItem(STORAGE_KEY);
    if (raw === 'light' || raw === 'dark' || raw === 'system') {
      mode = raw;
    } else {
      var rawReg = window.localStorage.getItem(REGISTRY_STORAGE_KEY);
      if (rawReg === 'dark') mode = 'dark';
      else if (rawReg === 'default') mode = 'light';
    }
  } catch (e) {
    /* 隐私模式 / 存储被禁:按默认值走 */
  }
  var dark = mode === 'dark';
  if (mode === 'system') {
    try {
      dark = !!(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
    } catch (e) {
      dark = false;
    }
  }
  if (dark) document.documentElement.setAttribute('data-theme', 'dark');

  /* Android 真全面屏首帧安全区与状态栏明暗同步（零竞态直读原生桥） */
  try {
    var bars = window.KedaiSystemBars;
    if (bars) {
      // 避免静态标识和系统启动图标重复；引导脚本兼容尚未加载应用包的 WebView。
      if (document.querySelector && document.querySelector('meta[name="mori-reader"][content="volume"]')) {
        document.documentElement.setAttribute('data-mori-boot', 'icons');
      }
      if (typeof bars.setDarkTheme === 'function') bars.setDarkTheme(!!dark);
      if (typeof bars.getInsetsJson === 'function') {
        var ins = JSON.parse(bars.getInsetsJson());
        if (ins && typeof ins.top === 'number' && typeof ins.bottom === 'number') {
          ['top', 'right', 'bottom', 'left'].forEach(function (side) {
            if (typeof ins[side] === 'number') document.documentElement.style.setProperty('--kd-safe-' + side, ins[side] + 'px');
          });
          document.documentElement.classList.toggle('kd-ime-open', !!ins.imeOpen);
        }
      }
    }
  } catch (e) {
    /* 非 Android 或旧壳静默跳过 */
  }

  /* 与 palettes.ts 的旧偏好迁移保持同步。无法读取本机存储时同样从暮海开始。 */
  var PALETTE_KEY = 'kedai.palette.v1';
  var LEGACY_MAP = {
    mori: 'lodge',
    synth: 'dusk',
    clay: 'celadon-matte',
    aqua: 'lagoon',
    glass: 'lagoon',
    default: 'lodge',
    book: 'lodge',
    cathedral: 'lodge',
    sage: 'celadon-matte',
    celadon: 'celadon-matte',
    amber: 'lodge',
    oat: 'lodge',
    proun: 'dusk',
    zen: 'dusk',
    oled: 'dusk',
    iris: 'celadon-matte',
    mauve: 'celadon-matte',
    aurora: 'lagoon',
    mist: 'lagoon',
  };
  var palette = 'dusk';
  try {
    var rawPalette = launch ? launch[0] : window.localStorage.getItem(PALETTE_KEY);
    var mapped = LEGACY_MAP[rawPalette] || rawPalette;
    if (PALETTE_IDS.indexOf(mapped) >= 0) palette = mapped;
  } catch (e) {
    /* 使用默认配色 */
  }
  document.documentElement.setAttribute('data-palette', palette);

  /* 对话阅读排版首帧引导(默认 theater 剧场书卷去气泡;bubble 为经典气泡) */
  try {
    var chatStyle = window.localStorage.getItem('kedai.chat-layout-style.v1');
    if (chatStyle === 'bubble') {
      document.documentElement.setAttribute('data-chat-style', 'bubble');
    } else {
      document.documentElement.setAttribute('data-chat-style', 'theater');
    }
  } catch (e) {
    document.documentElement.setAttribute('data-chat-style', 'theater');
  }

  /* 正文文字大小首帧引导(与 stores/uiPrefs.ts 的 CHAT_FONT_SIZE_KEY 逐字一致) */
  try {
    var rawChatFont = window.localStorage.getItem('kedai.chat-font-size.v1');
    if (rawChatFont !== null && rawChatFont !== '') {
      var parsedFont = Math.round(Number(rawChatFont));
      if (isFinite(parsedFont) && parsedFont >= 12 && parsedFont <= 24) {
        var remVal = Number((parsedFont / 16).toFixed(4)) + 'rem';
        document.documentElement.style.setProperty('--chat-font-size', remVal);
      }
    }
  } catch (e) {
    /* 隐私模式 / 存储被禁:走默认字号 */
  }

  /* 动效偏好首帧引导(与 theme.ts 的 MOTION_STORAGE_KEY 一致) */
  var MOTION_KEY = 'kedai.motion.v1';
  try {
    var rawMotion = window.localStorage.getItem(MOTION_KEY);
    if (rawMotion === 'reduced') {
      document.documentElement.setAttribute('data-motion', 'reduced');
    }
  } catch (e) {
    /* 忽略 */
  }
})();
