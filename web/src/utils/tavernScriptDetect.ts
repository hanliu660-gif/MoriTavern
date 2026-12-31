// 酒馆助手独立脚本 JSON 探测与能力分析（L1 纯函数，零副作用）。
// 用于：
//  1) 在「导入预设」入口自动识别玩家拖入的独立酒馆助手脚本（如卢克之光 V11.1 `type: "script"`），
//     避免静默报格式错误，并引导一键转入「全局酒馆脚本」；
//  2) 诚实识别脚本是否包含 ST 浏览器 `fetch` 劫持（拦截 `/api/backends/chat-completions`）或悬浮面板 UI，
//     在前端与独立控制面板顶栏给出清晰能力边界说明。

import { stripEsmSyntax } from './htmlCompat';
import { SCRIPT_BUTTONS_JS } from './scriptButtonRegistry';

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

// 该函数序列化后在隔离帧中运行，只依赖帧内 DOM。仅接受明确标为控制台的独立悬浮入口。
export function findPanelLauncher(doc: Document): HTMLButtonElement | null {
  const roots: Array<Document | ShadowRoot> = [doc];
  let found: HTMLButtonElement | null = null;
  for (const root of roots) {
    for (const el of root.querySelectorAll<HTMLElement>('*')) {
      if (el.shadowRoot && !el.closest('[hidden], [inert], [aria-hidden="true"]')) roots.push(el.shadowRoot);
      if (!el.matches('button, a[href], [role="button"], [role="link"], input, textarea, select, [tabindex], [onclick]')) continue;
      if (el.closest('#send_form, [hidden], [inert], [aria-hidden="true"]')) continue;
      const rect = el.getBoundingClientRect();
      if (!rect.width || !rect.height) continue;
      if (el.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) === false) continue;
      const style = getComputedStyle(el);
      if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse' || style.opacity === '0') continue;
      if (found || el.localName !== 'button') return null;
      const button = el as HTMLButtonElement;
      if (button.type !== 'button' || button.form || button.disabled || button.matches('[aria-disabled="true"], [aria-expanded="true"], [aria-pressed="true"]')) return null;
      if (style.position !== 'fixed' || style.pointerEvents === 'none' || Math.max(rect.width, rect.height) > 128) return null;
      if (!/(?:ball|float|launcher|toggle)/i.test(el.className + ' ' + el.id)) return null;
      const label = (el.getAttribute('aria-label') || el.title || '').trim();
      if (!/(?:控制台|设置面板|控制面板|^打开(?:设置)?菜单$|\b(?:console|settings panel|control panel)\b)/i.test(label)) return null;
      const action = [label, el.title, el.innerText, el.id, el.className].join(' ');
      if (/提交|发送|删除|关闭|清空|移除|重置|购买|生成|执行|保存|确认|发布|外链|send|submit|delete|remove|clear|reset|confirm|save|close|publish|execute|generate/i.test(action)) return null;
      found = button;
    }
  }
  return found;
}

// 通过 toString 放进隔离文档。只报告界面状态，不向宿主传递作者的 DOM 或内容。
function observePanel(shortcut: boolean, autoOpen: boolean, findLauncher: typeof findPanelLauncher): void {
  const post = (type: string) => {
    if (shortcut) (window as Window & { __kdPost?: (message: { type: string }) => void }).__kdPost?.({ type });
  };
  const hint = document.getElementById('kd-script-panel-hint');
  let probe = autoOpen;
  let candidate: HTMLButtonElement | null = null;
  let opened = false;
  let checkTimer = 0;
  let closeTimer = 0;
  const stop = () => { probe = false; };
  const schedule = () => {
    if (!checkTimer) checkTimer = window.setTimeout(check, 40);
  };
  const observer = new MutationObserver(schedule);
  const watched = new WeakSet<Node>();
  // 悬浮球和菜单常挂在零尺寸的 Shadow DOM 宿主上，body 的观察器看不到内部的开合。
  function hasMenu(root: Element | ShadowRoot): boolean {
    if (!watched.has(root)) {
      observer.observe(root, {
        childList: true, subtree: true, attributes: true,
        attributeFilter: ['style', 'class', 'hidden', 'open', 'aria-hidden', 'aria-expanded', 'data-min', 'data-state'],
      });
      watched.add(root);
    }
    for (const el of root.querySelectorAll<HTMLElement>('*')) {
      if (el === hint || el.matches('style, script, link, template, meta') ||
          el.closest('#send_form, [hidden], [inert], [aria-hidden="true"]')) continue;
      if (el.shadowRoot && hasMenu(el.shadowRoot)) return true;
      const rect = el.getBoundingClientRect();
      if (rect.width < 144 || rect.height < 72 || rect.right <= 0 || rect.bottom <= 0 ||
          rect.left >= innerWidth || rect.top >= innerHeight) continue;
      if (el.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) === false) continue;
      const css = getComputedStyle(el);
      if (css.visibility !== 'visible' || css.opacity === '0') continue;
      // 不把空的全屏挂载节点、背景蒙层或只有悬浮球的容器当成菜单。
      if (el.matches('dialog[open], [role="dialog"], [role="menu"], iframe, canvas') ||
          (css.pointerEvents !== 'none' && (el.innerText?.trim() || el.matches('form, textarea, img')))) return true;
    }
    return false;
  }
  function check() {
    checkTimer = 0;
    const visible = hasMenu(document.body);
    if (hint && hint.hidden !== visible) hint.hidden = visible;
    if (visible) {
      stop();
      window.clearTimeout(closeTimer);
      closeTimer = 0;
      if (!opened) post('panel-open');
      opened = true;
    } else if (opened && shortcut && !closeTimer) {
      // 换页时允许脚本短暂卸载内容。收回悬浮球或移除菜单后直接回到聊天。
      closeTimer = window.setTimeout(() => {
        closeTimer = 0;
        if (!hasMenu(document.body)) post('panel-close');
      }, 180);
    } else if (probe) {
      const next = findLauncher(document);
      if (next && next === candidate) {
        stop();
        next.click();
      }
      candidate = next;
    }
  }
  if (shortcut) {
    for (const type of ['pointerdown', 'keydown', 'click']) document.addEventListener(type, stop, true);
    window.addEventListener('keydown', e => {
      if (e.key === 'Escape' && !e.defaultPrevented && !e.isComposing) post('panel-close');
    });
    window.addEventListener('click', e => {
      if (opened && e.isTrusted && !e.defaultPrevented &&
          (e.target === document.body || e.target === document.documentElement)) post('panel-close');
    });
    // 作者脚本已执行，给 DOMContentLoaded 和 ready 回调留出一个任务。
    setTimeout(() => post('panel-mounted'), 0);
    setTimeout(stop, 1200);
  }
  schedule();
  // 延迟挂载、CSS 过渡以及后来 attachShadow 的宿主不一定产生可观察的属性变化。
  for (const ms of [120, 300, 600, 1000, 1800]) setTimeout(schedule, ms);
  document.addEventListener('transitionend', schedule, true);
  document.addEventListener('animationend', schedule, true);
}

// 资源框架按文档顺序执行普通脚本。模块复用后台的本地导入桥，等作者初始化成功再通知宿主。
function panelScripts(source: string, observer: string): string {
  const info = { module: false, unsupportedImport: false };
  const code = /\b(?:import|export|await)\b/.test(source) ? stripEsmSyntax(source, info) : source;
  if (!info.module) {
    return `<script>\n${escapeInlineScriptTag(source)}\n</script>\n<script>\n${observer}\n</script>`;
  }
  if (info.unsupportedImport) {
    return `<script>window.__kdPost({type:'kd-error',kind:'panel-module',message:'此面板依赖未内置的脚本，无法在本地加载。'});</script>`;
  }
  return `<script>
(async function () {
  "use strict";
${escapeInlineScriptTag(code)}
})().then(function () {
${observer}
}, function () {
  window.__kdPost({type:'kd-error',kind:'panel-module',message:'面板模块初始化失败，请检查脚本依赖。'});
});
</script>`;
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
  shortcut?: boolean;
  actionButton?: string;
  buttons?: Array<{ name: string; visible?: boolean }>;
  autoOpen?: boolean;
}): string {
  const safeTitle = String(script.name || '酒馆脚本面板')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
  const shortcut = script.shortcut === true;
  const observer = `(${observePanel.toString()})(${shortcut}, ${script.autoOpen === true}, ${findPanelLauncher.toString()});`;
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
${shortcut ? '' : '<div id="kd-script-panel-hint">点击脚本的悬浮入口或上方按钮展开菜单。</div>'}
<script>
(function () {
  // 复用卡片沙箱的按钮注册表，每个面板只拥有自己的按钮和回调。
  const sid = typeof window.getScriptId === 'function' ? window.getScriptId() : 'kedai-script';
  const send = () => window.__kdPost?.({type:'script-buttons', buttons:__kdGetBtnsFor(sid)});
  ${SCRIPT_BUTTONS_JS}
  __kdScriptBtnMap.set(sid, ${JSON.stringify(script.buttons ?? []).replace(/</g, '\\u003c')});
  const api = {
    getScriptButtons: id => __kdGetBtnsFor(id || sid),
    appendInexistentScriptButtons: (a,b) => __kdAppendBtnsFor(sid,a,b),
    replaceScriptButtons: (a,b) => __kdReplaceBtnsFor(sid,a,b)
  };
  Object.assign(window, api);
  if (window.TavernHelper) Object.assign(window.TavernHelper, api);
  const action = ${JSON.stringify(script.actionButton || '').replace(/</g, '\\u003c')};
  if (action && typeof window.__kdOnHostCrossEvent === 'function') {
    const dispatch = window.__kdOnHostCrossEvent;
    window.__kdOnHostCrossEvent = function(name, args) {
      const result = dispatch(name, args);
      if (name === 'script_button_' + action) {
        Promise.resolve(result).then(() => window.__kdPost({type:'panel-action-done'}));
      }
      return result;
    };
  }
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

})();
</script>
${panelScripts(script.content, observer)}
</body>
</html>`;
}
