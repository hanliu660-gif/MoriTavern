// 酒馆助手独立脚本 JSON 探测与能力分析（L1 纯函数，零副作用）。
// 用于：
//  1) 在「导入预设」入口自动识别玩家拖入的独立酒馆助手脚本（如卢克之光 V11.1 `type: "script"`），
//     避免静默报格式错误，并引导一键转入「全局酒馆脚本」；
//  2) 诚实识别脚本是否包含 ST 浏览器 `fetch` 劫持（拦截 `/api/backends/chat-completions`）或悬浮面板 UI，
//     在前端与独立控制面板顶栏给出清晰能力边界说明。

export interface TavernScriptCapabilityReport {
  /** 是否包含对 ST 浏览器 fetch / XHR 的劫持（Rust 后端直连上游，该部分不生效） */
  hasFetchHook: boolean;
  /** 是否构建了可见控制面板 / 悬浮球 / 按钮 UI */
  hasPanelUi: boolean;
  /** 是否调用了预设读写接口（getPreset / updatePresetWith / getPresetManager） */
  hasPresetApi: boolean;
  /** 简洁中文能力标签 */
  tags: string[];
}

export interface DetectedScriptSummary {
  /** 首个或汇总脚本名称 */
  name: string;
  /** 识别到的脚本条数 */
  scriptCount: number;
  /** 汇总后的能力报告 */
  capabilities: TavernScriptCapabilityReport;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return Boolean(v) && typeof v === 'object' && !Array.isArray(v);
}

function collectNodes(raw: unknown, out: Array<Record<string, unknown>>, depth = 0): void {
  if (depth > 4 || !raw) return;
  if (Array.isArray(raw)) {
    for (const item of raw) collectNodes(item, out, depth + 1);
    return;
  }
  if (!isRecord(raw)) return;
  if (raw.type === 'script' && typeof raw.content === 'string') {
    out.push(raw);
    return;
  }
  if (raw.type === 'folder' && Array.isArray(raw.scripts)) {
    for (const sub of raw.scripts) collectNodes(sub, out, depth + 1);
    return;
  }
  if (Array.isArray(raw.scripts)) {
    for (const sub of raw.scripts) collectNodes(sub, out, depth + 1);
  }
}

/**
 * 判断一份已解析 JSON 是否为独立「酒馆助手脚本/脚本树」而非标准 ST 聊天预设。
 * 标准 ST 预设必含 `prompts` 或 `prompt_order`，两者共存时按标准预设处理（其内嵌脚本随预设自动加载）。
 */
export function isStandaloneTavernScriptJson(parsed: unknown): boolean {
  if (isRecord(parsed) && (Array.isArray(parsed.prompts) || Array.isArray(parsed.prompt_order))) {
    return false;
  }
  const nodes: Array<Record<string, unknown>> = [];
  collectNodes(parsed, nodes);
  return nodes.length > 0;
}

/** 分析单段或多段酒馆助手脚本代码的能力特征 */
export function analyzeTavernScriptCapabilities(
  code: string,
  declaredButtonCount = 0,
): TavernScriptCapabilityReport {
  const src = String(code || '');
  const hasFetchHook =
    /\/api\/backends\/(?:chat-completions|text-completions)/i.test(src) &&
    /(?:\.fetch\s*=|installFetchHook|origFetch|XMLHttpRequest\.prototype)/i.test(src);
  const hasPanelUi =
    declaredButtonCount > 0 ||
    /attachShadow\s*\(/i.test(src) ||
    (/(?:createElement\s*\(|insertAdjacentHTML\s*\()/i.test(src) &&
      /(?:body\.appendChild|documentElement\.appendChild)/i.test(src)) ||
    /\b(?:eventOnButton|getButtonEvent)\s*\(/i.test(src);
  const hasPresetApi = /\b(?:getPreset|updatePresetWith|replacePreset|setPreset|getPresetManager)\s*\(/i.test(src);

  const tags: string[] = [];
  if (hasPanelUi) tags.push('含控制面板');
  if (hasPresetApi) tags.push('可读写预设');
  if (hasFetchHook) tags.push('含 ST 浏览器发包劫持');
  return { hasFetchHook, hasPanelUi, hasPresetApi, tags };
}

/** 提取独立脚本 JSON 的名称、数量与合并能力报告 */
export function summarizeStandaloneTavernScript(parsed: unknown): DetectedScriptSummary | null {
  if (!isStandaloneTavernScriptJson(parsed)) return null;
  const nodes: Array<Record<string, unknown>> = [];
  collectNodes(parsed, nodes);
  if (nodes.length === 0) return null;

  const firstName = String(nodes[0].name ?? '').trim() || '未命名酒馆脚本';
  let hasFetchHook = false;
  let hasPanelUi = false;
  let hasPresetApi = false;

  for (const n of nodes) {
    const btnObj = isRecord(n.button) ? n.button : null;
    const btnCount = Array.isArray(btnObj?.buttons) ? btnObj.buttons.length : 0;
    const cap = analyzeTavernScriptCapabilities(String(n.content ?? ''), btnCount);
    if (cap.hasFetchHook) hasFetchHook = true;
    if (cap.hasPanelUi) hasPanelUi = true;
    if (cap.hasPresetApi) hasPresetApi = true;
  }

  const tags: string[] = [];
  if (hasPanelUi) tags.push('含控制面板');
  if (hasPresetApi) tags.push('可读写预设');
  if (hasFetchHook) tags.push('含 ST 浏览器发包劫持');

  return {
    name: firstName,
    scriptCount: nodes.length,
    capabilities: { hasFetchHook, hasPanelUi, hasPresetApi, tags },
  };
}

/** 将脚本文本安全转义用于内联 <script>（防止源码字面含 `</script>` 提前截断标签） */
export function escapeInlineScriptTag(code: string): string {
  return String(code || '').replace(/<\/(script)/gi, '<\\/$1');
}

/**
 * 为独立隔离控制面板（/resource-frame.html 弹窗）构建可执行宿主 HTML 文档。
 * 面板脚本运行在可见的独立沙箱视口内：
 * - window.localStorage / sessionStorage 经受控内存桥持久化；
 * - document.body 为真实可见视口，attachShadow / 悬浮球 / 控制面板全部原生渲染于弹窗内部；
 * - 若脚本未自动铺开内容仅挂了悬浮球，底部保留轻提示引导用户交互。
 */
export function buildScriptPanelDocument(script: {
  name: string;
  content: string;
  info?: string;
  dark?: boolean;
}): string {
  const safeTitle = String(script.name || '酒馆脚本面板')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
  const safeCode = escapeInlineScriptTag(script.content);
  const isDark = script.dark !== false;
  const fgColor = isDark ? '#e2e8f0' : '#1e293b';
  const hintColor = isDark ? '#cbd5e1' : '#334155';
  return `<!DOCTYPE html>
<html lang="zh-CN" data-theme="${isDark ? 'dark' : 'light'}">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<meta name="color-scheme" content="${isDark ? 'dark' : 'light'}" />
<title>${safeTitle}</title>
<style>
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    height: 100%;
    min-height: 100%;
    box-sizing: border-box;
    font-family: system-ui, -apple-system, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
    background: transparent;
    color: ${fgColor};
    overflow-x: hidden;
  }
  #kd-script-panel-hint {
    padding: 14px 16px;
    font-size: 13px;
    line-height: 1.6;
    color: ${hintColor};
    opacity: 0.92;
  }
</style>
</head>
<body>
<div id="kd-script-panel-hint">脚本「${safeTitle}」已在独立沙箱视口中启动。若脚本提供悬浮球或面板按钮，请直接点击视口内悬浮入口或上方工具栏按钮展开控制界面。</div>
<script>
(function () {
  // 独立脚本控制面板弹窗本身即脚本的可见宿主视口：
  // 覆盖 resource-frame 与 th-runtime/dom-viewport 面向聊天消息卡设计的离屏虚拟 __kdParentProxy 与只读 window.parent getter，
  // 让习惯挂到 window.top.document.body / window.parent.document.body 的酒馆面板脚本
  // （如双马尾、卢克之光、各类悬浮设置面板）直接把样式与 UI 挂载到本弹窗的可见 document 中。
  // 注：本 iframe 无 allow-same-origin，仍与宿主主页面 DOM / token 彻底隔离，
  // 且 REAL_PARENT 已在框架顶层闭包保存，不影响与宿主的 postMessage 通信。
  try { window.__kdParentProxy = window; } catch (e) {}
  try {
    Object.defineProperty(window, 'parent', { configurable: true, enumerable: true, writable: true, value: window });
  } catch (e) {
    try { window.parent = window; } catch (e2) {}
  }

  var hint = document.getElementById('kd-script-panel-hint');
  var checkTimer = 0;
  var hasExpandedPanel = function () {
    if (!document.body) return false;
    var kids = document.body.children;
    for (var i = 0; i < kids.length; i += 1) {
      var el = kids[i];
      if (!el || el === hint || el.id === 'send_form') continue;
      var tag = (el.tagName || '').toUpperCase();
      if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'LINK') continue;
      var st = '';
      try { st = getComputedStyle(el).display; } catch (e) {}
      if (st === 'none') continue;
      var r = el.getBoundingClientRect();
      if (r.width >= 200 && r.height >= 120) return true;
    }
    return false;
  };
  var checkUi = function () {
    if (!hint || !document.body) return;
    hint.style.display = hasExpandedPanel() ? 'none' : '';
  };
  var scheduleCheck = function () {
    if (checkTimer) return;
    checkTimer = setTimeout(function () {
      checkTimer = 0;
      checkUi();
    }, 120);
  };
  try {
    var mo = new MutationObserver(scheduleCheck);
    mo.observe(document.body, { childList: true, attributes: true, subtree: true, attributeFilter: ['style', 'class', 'data-min'] });
    setTimeout(checkUi, 600);
    setTimeout(checkUi, 1800);
  } catch (e) {}
})();
</script>
<script>
${safeCode}
</script>
</body>
</html>`;
}
