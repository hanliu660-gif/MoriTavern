// 整页脚本卡(酒馆「前端渲染」卡)的文档缓冲。
//
// 背景:这类角色卡的正则脚本把整段开场白替换成**一份完整 HTML 文档 + 它自己的
// `<script>`**,界面由脚本在运行时装配(`document.getElementById` 取节点、
// `classList` 切页、监听按钮)。它们在酒馆里能跑,是因为 HTML 与脚本处在同一个
// 真实文档里;kedai 早期把脚本抽到镜像沙箱执行,`getElementById` 只能拿到无事件的
// 门面对象,`addEventListener` 直接 TypeError,界面永远装配不出来。
//
// 处置:渲染侧只产出 iframe 壳(见 render.ts::buildInlineCardHtml),文档正文在这里
// 按 nonce 暂存;useResourceFrames.hydrate 扫描到该壳后取出正文,经 postMessage
// 投递给 /resource-frame.html(独立文档、真实 DOM、脚本照常执行)。
//
// 为什么不把文档塞进 DOM 属性:正文可达 700KB 级,属性化会让每次 v-html 替换都复制
// 一遍巨型字符串,且 HTML 转义成本翻倍;Map 里只存一份。
//
// 容量:每个条目最多几百 KB,故只保留最近 MAX_ENTRIES 条(按插入顺序淘汰),
// 消息滚出视口后对应的壳被卸载,再滚回来会重新渲染并重新登记,不会缺内容。

import { isFrontend } from './renderPanel';
import { escapeScriptCloseTag, restoreScriptCaptures } from './utils/regexRenderHelpers';

export interface InlineCardPayload {
  /** 完整 HTML 文档原文(已剥 markdown 代码围栏) 或 [RENDER:*] EJS 模板原文 */
  html: string;
  /** 为 true 时由隔离沙箱内真实 V8 EJS 编译器先渲染再挂载 DOM */
  isEjsTemplate?: boolean;
  /** 本楼层绑定快照（历史楼层回放用；缺省取会话实时 mvuVariables） */
  messageMvu?: { stat_data?: Record<string, unknown>; display_data?: Record<string, unknown> } | null;
  /** 当前消息原文（供 EJS chat_message / message 读取） */
  messageContent?: string;
  /** 是否最新楼层（供 EJS is_last 读取） */
  isLast?: boolean;
}

/** 保留条目上限(按最近使用淘汰;96 条避免长会话/多卡切换后命中渲染缓存却丢失载荷) */
const MAX_ENTRIES = 96;

const payloads = new Map<string, InlineCardPayload>();

/** 登记一份待投递的整页文档或 [RENDER:*] EJS 模板(nonce 与 iframe 壳的 data 属性同源) */
export function registerInlineCard(
  nonce: string,
  html: string,
  meta?: Omit<InlineCardPayload, 'html'>,
): void {
  if (!nonce || typeof html !== 'string' || !html) return;
  // 先删后插:命中的条目移到队尾,淘汰时优先丢弃未再被渲染的旧文档
  payloads.delete(nonce);
  payloads.set(nonce, meta ? { html, ...meta } : { html });
  while (payloads.size > MAX_ENTRIES) {
    const oldest = payloads.keys().next();
    if (oldest.done) break;
    payloads.delete(oldest.value);
  }
}

/** 取文档正文(投递后不删除:消息画布重渲染/iframe reload 自举都要再投一次) */
export function inlineCardPayload(nonce: string): InlineCardPayload | undefined {
  return payloads.get(nonce);
}

/** 清空缓冲(测试与切卡时使用) */
export function resetInlineCards(): void {
  payloads.clear();
}

export function escapeAttr(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

/** 判断 <script ...> 的 type 属性是否为可执行 JavaScript(缺省/空/JS MIME/module) */
export function isExecutableScriptType(attrs: string): boolean {
  const m = /\btype\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(attrs);
  if (!m) return true;
  const raw = (m[1] ?? m[2] ?? m[3] ?? '').split(';')[0].trim().toLowerCase();
  return !raw || raw === 'module' || /^(?:text|application)\/(?:x-)?(?:java|ecma)script$/.test(raw);
}

/**
 * 资源/面板 iframe nonce 稳定派生(FNV-1a 64bit):同一输入每次渲染得到同一 nonce,
 * 避免 v-html 重渲染导致 iframe 重建与脚本重跑。
 */
export function stableFrameNonce(input: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193;
  for (let i = 0; i < input.length; i++) {
    const c = input.charCodeAt(i);
    h1 = Math.imul(h1 ^ (c & 0xff), 0x01000193);
    h2 = Math.imul(h2 ^ (c >>> 8), 0x85ebca6b);
    h1 >>>= 0;
    h2 >>>= 0;
  }
  return `kd${h1.toString(36)}${h2.toString(36)}`;
}

/** 剥离 markdown 代码围栏,取出整页脚本文档正文 */
export function stripDocumentFence(replaceString: string): string {
  let s = replaceString;
  const opener = /```(?:html|html\.handlebars)?[ \t]*\r?\n/i;
  const m = opener.exec(s);
  if (m) {
    const rest = s.slice(m.index + m[0].length);
    if (/^\s*</.test(rest)) s = rest;
  }
  const fenceEnd = /\r?\n?```\s*$/;
  if (fenceEnd.test(s)) s = s.replace(fenceEnd, '');
  return s.trim();
}

/**
 * 惰性 `<template>` 数据容器内的捕获清洗（对齐酒馆前端面板 `<template id="raw-data">$1</template>`）：
 * 保留 `<options>`/`<option>`/`<summary>`/`<comment>` 等自定义数据标签供作者脚本读取 `rawData.innerHTML`，
 * 同时剥除可执行标签与内联事件、转义 `</template` 防止 LLM 文本逃逸出惰性模板块。
 */
export function sanitizeInertTemplateCapture(raw: string): string {
  return raw
    .replace(/<script\b[\s\S]*?<\/script\s*>/gi, '')
    .replace(/<\/?script\b[^>]*>/gi, '')
    .replace(/<(?:iframe|object|embed|base|meta|link)\b[\s\S]*?(?:<\/(?:iframe|object)\s*>|>)/gi, '')
    .replace(/\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '')
    .replace(/javascript\s*:/gi, '')
    .replace(/<\/template/gi, '&lt;/template');
}

export function restoreInlineCardCaptures(
  docHtml: string,
  captures: Array<{ token: string; raw: string }>,
  escapeFn: (s: string) => string,
): string {
  if (captures.length === 0) return docHtml;
  const map = new Map(captures.map((c) => [c.token, c.raw]));
  let out = docHtml.replace(/<template\b[^>]*>[\s\S]*?<\/template\s*>/gi, (block) => {
    let inner = block;
    for (const [token, raw] of map) {
      if (inner.includes(token)) inner = inner.split(token).join(sanitizeInertTemplateCapture(raw));
    }
    return inner;
  });
  out = out.replace(/<script(\b[^>]*)>([\s\S]*?)<\/script\s*>/gi, (_whole, attrs: string, body: string) => {
    if (isExecutableScriptType(attrs)) {
      return `<script${attrs}>${restoreScriptCaptures(body, captures)}</script>`;
    }
    let data = body;
    for (const [token, raw] of map) {
      if (data.includes(token)) data = data.split(token).join(escapeScriptCloseTag(raw));
    }
    return `<script${attrs}>${data}</script>`;
  });
  for (const { token, raw } of captures) {
    if (out.includes(token)) out = out.split(token).join(escapeFn(raw));
  }
  return out;
}

/** 检出「整页脚本卡」:替换串是前端 HTML 文档(html>/<head>/<body/<!DOCTYPE)或现代 Vue/Pinia 状态栏且自带 <script> */
export function isScriptedPageDocument(replaceString: string): boolean {
  if (!replaceString) return false;
  const s = stripDocumentFence(replaceString);
  if (!/<script\b/i.test(s)) return false;
  const head = s.slice(0, 4000);
  if (isFrontend(head) || /<html\b|<!doctype\s+html|<head\b/i.test(head)) {
    return true;
  }
  return /\b(?:Vue\.createApp|createPinia|async-wait-until)\b/.test(s);
}

/** 整页卡的稳定 nonce(壳的 src 与文档登记的键同源) */
export function inlineCardNonce(seed: string): string {
  return stableFrameNonce(`inline\u0001${seed}`);
}

/** 构建「整页脚本卡 / [RENDER:*] 模板界面」的 iframe 壳(文档正文另行登记,由 useResourceFrames 投递) */
export function buildInlineCardHtml(seed: string, title = '角色卡界面'): string {
  const nonce = inlineCardNonce(seed);
  const safeSeed = escapeAttr(seed);
  const safeTitle = escapeAttr(title || '角色卡界面');
  return (
    `<div class="sv-resource-card sv-inline-card" id="sv-inl-${safeSeed}" data-kd-resource="1" data-kd-inline-card="1" ` +
    `data-kd-resource-nonce="${escapeAttr(nonce)}" data-kd-inline-nonce="${escapeAttr(nonce)}">` +
    `<div class="sv-resource-card-head">` +
    `<span class="sv-resource-card-title">${safeTitle}</span>` +
    `<span class="sv-resource-card-side">` +
    `<button type="button" class="sv-resource-card-wide" data-kd-resource-collapse="1" aria-expanded="true">收起</button>` +
    `<button type="button" class="sv-resource-card-wide" data-kd-resource-wide="1">宽屏</button>` +
    `</span>` +
    `</div>` +
    `<iframe class="sv-resource-card-frame" data-kd-resource-frame="1" data-kd-inline-frame="1" ` +
    `sandbox="allow-scripts allow-popups allow-forms allow-modals" referrerpolicy="no-referrer" ` +
    `src="/resource-frame.html#${escapeAttr(nonce)}" title="${safeTitle}"></iframe>` +
    `<div class="sv-resource-card-note">${safeTitle}由角色卡模板在隔离文档中装配;若未显示,可关闭 HTML 渲染查看纯文本正文。</div>` +
    `</div>`
  );
}

/** 沙箱兼容执行器失败提示的样式类(便于整页卡接管后统一清理) */
export const SCRIPT_ERROR_CLASS = 'sv-script-error';

/** 该容器里的卡是否已由隔离文档接管(整页脚本卡走 B1 通道) */
export function isCardOwnedByFrame(container: ParentNode): boolean {
  const INLINE_FRAME = '[data-kd-inline-frame]';
  if (container.querySelector(INLINE_FRAME) !== null) return true;
  const start = container instanceof Element ? container : (container as Document | DocumentFragment)?.firstElementChild;
  let node: Element | null = start ?? null;
  for (let hop = 0; node && hop < 6; hop += 1) {
    if (node.querySelector(INLINE_FRAME) !== null) return true;
    const message = node.closest('.sv-msg');
    if (message && message !== node) {
      if (message.querySelector(INLINE_FRAME) !== null) return true;
      node = message.parentElement;
      continue;
    }
    node = node.parentElement;
  }
  return false;
}

/** 清掉容器内残留的脚本失败提示,返回清掉的节点数 */
export function clearScriptErrorNotices(root: ParentNode): number {
  const scope = root instanceof Element ? (root.closest('.sv-msg') ?? root) : root;
  const nodes = Array.from(scope.querySelectorAll(`.${SCRIPT_ERROR_CLASS}`));
  for (const node of nodes) node.remove();
  return nodes.length;
}

let remoteResSeq = 0;

/** 资源界面 URL 白名单:仅 https,拒绝本地/数据/脚本协议 */
export function isSafeResourceUrl(url: string): boolean {
  try {
    const u = new URL(url);
    return u.protocol === 'https:' && !u.username && !u.password;
  } catch {
    return false;
  }
}

/**
 * 从消息文本提取「远程资源界面」加载目标(`$('body').load('https://...')`),
 * 仅接受 https URL(拒绝 http/javascript:/data: 等)。未命中返回 null。
 */
export function extractBodyLoadUrl(text: string): string | null {
  if (!text) return null;
  const re = /\.load\s*\(\s*['"]([^'"]+)['"]\s*\)/i;
  const m = re.exec(text);
  if (!m) return null;
  const url = m[1].trim();
  return isSafeResourceUrl(url) ? url : null;
}

/** 正则替换仅在整页只做一次正文加载时才转交资源宿主，避免吞掉局部组件或作者的其他逻辑。 */
export function extractStandaloneBodyLoadUrl(template: string): string | null {
  if (!template.includes('.load')) return null;
  const page = template.trim().replace(/^```(?:html)?[ \t]*\r?\n([\s\S]*)\r?\n```$/i, '$1').trim();
  const match = /^<body>\s*<script>\s*\$\(\s*(['"])body\1\s*\)\s*\.load\s*\(\s*(['"])(https:\/\/[^'"<>\\\s{}]+)\2\s*\)\s*;?\s*<\/script>\s*<\/body>$/.exec(page);
  return match && isSafeResourceUrl(match[3]) ? match[3] : null;
}

/** 构建「远程资源界面」卡片 HTML(隔离沙箱 iframe 壳 + 宽屏切换 + 新窗口打开) */
export function buildRemoteResourceHtml(url: string, seed?: string): string {
  const id = seed ? `sv-res-${seed}` : `sv-res-${Date.now().toString(36)}${(remoteResSeq++).toString(36)}`;
  const escUrl = escapeAttr(url);
  const urlAttr = encodeURIComponent(url);
  const nonce = stableFrameNonce(`${url}${seed ?? ''}`);
  return (
    `<div class="sv-resource-card" id="${escapeAttr(id)}" data-kd-resource="1" data-kd-resource-url="${escapeAttr(urlAttr)}" data-kd-resource-nonce="${escapeAttr(nonce)}">` +
    `<div class="sv-resource-card-head">` +
    `<span class="sv-resource-card-title">角色卡资源界面</span>` +
    `<span class="sv-resource-card-side">` +
    `<button type="button" class="sv-resource-card-wide" data-kd-resource-collapse="1" aria-expanded="true">收起</button>` +
    `<button type="button" class="sv-resource-card-wide" data-kd-resource-wide="1">宽屏</button>` +
    `<a class="sv-resource-card-open" href="${escUrl}" target="_blank" rel="noopener noreferrer">在新窗口打开</a>` +
    `</span>` +
    `</div>` +
    `<iframe class="sv-resource-card-frame" data-kd-resource-frame="1" sandbox="allow-scripts allow-popups allow-forms allow-modals" ` +
    `referrerpolicy="no-referrer" src="/resource-frame.html#${escapeAttr(nonce)}" title="角色卡资源界面"></iframe>` +
    `<div class="sv-resource-card-note">资源页面由角色卡作者提供,已隔离加载;若未显示,请使用上方链接在新窗口打开。</div>` +
    `</div>`
  );
}
