/*
 * 夜间模式、世界观主题与动效首帧引导(NIGHT-1 / 2026-12-05 六大世界观升级)。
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
  var mode = DEFAULT_MODE;
  try {
    var raw = window.localStorage.getItem(STORAGE_KEY);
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
      if (typeof bars.setDarkTheme === 'function') bars.setDarkTheme(!!dark);
      if (typeof bars.getInsetsJson === 'function') {
        var ins = JSON.parse(bars.getInsetsJson());
        if (ins && typeof ins.top === 'number' && typeof ins.bottom === 'number') {
          document.documentElement.style.setProperty('--kd-safe-top', ins.top + 'px');
          document.documentElement.style.setProperty('--kd-safe-bottom', ins.bottom + 'px');
          document.documentElement.classList.toggle('kd-ime-open', !!ins.imeOpen);
        }
      }
    }
  } catch (e) {
    /* 非 Android 或旧壳静默跳过 */
  }

  /* 五大精选世界观首帧引导(默认 mori 森屿木屋不挂属性,走 tokens.css 基底):与 palettes.ts 逐字一致 */
  var PALETTE_KEY = 'kedai.palette.v1';
  var PALETTE_IDS = ['synth', 'clay', 'aqua', 'glass'];
  var LEGACY_MAP = {
    default: 'mori',
    book: 'mori',
    cathedral: 'mori',
    sage: 'mori',
    celadon: 'mori',
    amber: 'mori',
    oat: 'mori',
    proun: 'synth',
    zen: 'synth',
    oled: 'synth',
    iris: 'clay',
    mauve: 'clay',
    glass: 'glass',
    aurora: 'glass',
    mist: 'glass',
  };
  try {
    var rawPalette = window.localStorage.getItem(PALETTE_KEY);
    var palette = (rawPalette && LEGACY_MAP[rawPalette]) ? LEGACY_MAP[rawPalette] : rawPalette;
    if (palette && PALETTE_IDS.indexOf(palette) >= 0) {
      document.documentElement.setAttribute('data-palette', palette);
    }
  } catch (e) {
    /* 隐私模式 / 存储被禁:走默认森屿晨露 */
  }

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
