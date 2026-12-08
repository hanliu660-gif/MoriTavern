// 消息渲染面板(阶段五 5b / P1-6, TH-render 等价物)纯函数
// 统一对齐 JS-Slash-Runner `isFrontend` 判定与多 <pre> 交错渲染、视口 vh 改写及面板高度缓存。

const FRONTEND_TAGS = ['html>', '<head>', '<body'] as const;

/** JSR 统一前端代码判定：含 `html>` / `<head>` / `<body` 任一标记（大小写不敏感） */
export function isFrontend(text: string): boolean {
  if (!text) return false;
  const lower = text.toLowerCase();
  return FRONTEND_TAGS.some((t) => lower.includes(t));
}

/** 代码块文本是否命中渲染面板判定（与 JSR isFrontend 同口径） */
export function isRenderCodeBlock(text: string): boolean {
  return isFrontend(text);
}

/** 从 `pre code` 容器提取未转义原文(面板 HTML 源码) */
export function extractCodeText(container: HTMLElement): string {
  return container.textContent ?? '';
}

const MAX_HEIGHT_CACHE = 200;
const panelHeightCache = new Map<string, number>();

/** 缓存渲染面板视觉高度（供收起/展开与深度门控重挂零跳动恢复） */
export function cachePanelHeight(nonce: string, height: number): void {
  if (!nonce || !Number.isFinite(height) || height <= 0) return;
  const h = Math.min(Math.max(Math.round(height), 80), 3000);
  panelHeightCache.delete(nonce);
  panelHeightCache.set(nonce, h);
  while (panelHeightCache.size > MAX_HEIGHT_CACHE) {
    const oldest = panelHeightCache.keys().next();
    if (oldest.done) break;
    panelHeightCache.delete(oldest.value);
  }
}

/** 读取已缓存的渲染面板高度 */
export function getCachedPanelHeight(nonce: string): number | undefined {
  return panelHeightCache.get(nonce);
}

/** 清空面板高度缓存（测试用） */
export function resetPanelHeightCache(): void {
  panelHeightCache.clear();
}

function decodeHtmlEntities(s: string): string {
  return s
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#(?:39|x27);/gi, "'")
    .replace(/&amp;/g, '&');
}

/**
 * 扫描 HTML 中的所有 `<pre>` 代码块：仅将命中 `isFrontend` 的 `<pre>` 替换为独立渲染面板，
 * 非前端代码块与周围叙事正文原样保留（支持单消息多 `<pre>` 与正文交错排布）。
 */
export function replaceFrontendPreBlocks(
  html: string,
  buildPanel: (code: string, index: number) => string,
): string {
  if (!html || !/<pre\b/i.test(html)) return html;
  let idx = 0;
  return html.replace(
    /<pre\b[^>]*>(?:\s*<code\b[^>]*>)?([\s\S]*?)(?:<\/code\s*>\s*)?<\/pre\s*>/gi,
    (whole, inner: string) => {
      const code = decodeHtmlEntities(inner).trim();
      if (!isFrontend(code)) return whole;
      return buildPanel(code, idx++);
    },
  );
}

const VH_UNIT_RE = /\d(?:\.\d+)?(?:[dsl])?vh\b/i;

function convertVhToVariable(value: string): string {
  return value.replace(/(\d+(?:\.\d+)?)(?:[dsl])?vh\b/gi, (match, rawNum: string) => {
    const parsed = parseFloat(rawNum);
    if (!Number.isFinite(parsed)) return match;
    const varExpr = 'var(--TH-viewport-height)';
    if (parsed === 100) return varExpr;
    return `calc(${varExpr} * ${Number((parsed / 100).toPrecision(6))})`;
  });
}

/**
 * 将 CSS/行内样式/JS 动态样式中的 height/min-height/max-height vh 单位改写为
 * `var(--TH-viewport-height)`（与酒馆助手 JS-Slash-Runner 同口径）。
 */
export function rewriteViewportHeightUnits(content: string): string {
  if (!content || !VH_UNIT_RE.test(content)) return content;

  let out = content;
  out = out.replace(
    /(^|[{;\s])((?:min-|max-)?height\s*:\s*)([^;{}]*?\d+(?:\.\d+)?(?:[dsl])?vh[^;{}]*)(?=\s*[;}])/gi,
    (_m, boundary: string, prop: string, val: string) => `${boundary}${prop}${convertVhToVariable(val)}`,
  );

  out = out.replace(
    /(style\s*=\s*(["']))([\s\S]*?)(\2)/gi,
    (match, prefix: string, _q: string, styleContent: string, suffix: string) => {
      if (!/(?:^|[;\s])(?:min-|max-)?height\s*:\s*[^;]*?(?:[dsl])?vh\b/i.test(styleContent)) {
        return match;
      }
      const replaced = styleContent.replace(
        /(^|[;\s])((?:min-|max-)?height\s*:\s*)([^;]*?\d+(?:\.\d+)?(?:[dsl])?vh[^;]*)/gi,
        (_m, b: string, p: string, v: string) => `${b}${p}${convertVhToVariable(v)}`,
      );
      return `${prefix}${replaced}${suffix}`;
    },
  );

  out = out.replace(
    /(\.style\.(?:minHeight|maxHeight|height)\s*=\s*(["']))([\s\S]*?)(\2)/gi,
    (match, prefix: string, _q: string, val: string, suffix: string) => {
      if (!VH_UNIT_RE.test(val)) return match;
      return `${prefix}${convertVhToVariable(val)}${suffix}`;
    },
  );

  out = out.replace(
    /(setProperty\s*\(\s*(["'])(?:min-|max-)?height\2\s*,\s*(["']))([\s\S]*?)(\3\s*\))/gi,
    (match, prefix: string, _q1: string, _q2: string, val: string, suffix: string) => {
      if (!VH_UNIT_RE.test(val)) return match;
      return `${prefix}${convertVhToVariable(val)}${suffix}`;
    },
  );

  return out;
}

/** 注入到含 vh / --TH-viewport-height 渲染面板的视口高度桥（监听宿主 viewport 消息更新 CSS 变量） */
function buildViewportBridgeTag(channel: string, nonce: string): string {
  const ch = JSON.stringify(channel);
  const nn = JSON.stringify(nonce);
  return (
    `<style>:root{--TH-viewport-height:720px;}</style>` +
    `<script>(function(){var setH=function(h){var n=Number(h);if(Number.isFinite(n)&&n>0&&document.documentElement){document.documentElement.style.setProperty('--TH-viewport-height',Math.round(n)+'px');}};` +
    `window.addEventListener('message',function(e){var d=e&&e.data;if(d&&d.type==='viewport'&&typeof d.height==='number'&&(!d.channel||d.channel===${ch})&&(!d.nonce||d.nonce===${nn}))setH(d.height);});})();</script>`
  );
}

/**
 * 拼装完整面板 HTML 文档：
 * - 已含 <html> 原样保留（必要时注入 viewport 桥）；
 * - 裸 <body> / <head> 片段补齐 <!doctype html><html> 外壳（避免双层嵌套 <body>）；
 * - 其余半截片段自动补齐完整 HTML/head/body 骨架。
 */
export function buildRenderDocument(code: string, channel: string, nonce: string): string {
  const inner = code.replace(/<!doctype[^>]*>/gi, '').trim();
  const rewritten = rewriteViewportHeightUnits(inner);
  const needsViewportBridge = rewritten !== inner || rewritten.includes('--TH-viewport-height');
  const bridgeTag = needsViewportBridge ? buildViewportBridgeTag(channel, nonce) : '';
  if (/<html[\s>]/i.test(rewritten)) {
    if (!bridgeTag) return rewritten;
    if (/<\/head>/i.test(rewritten)) {
      return rewritten.replace(/<\/head>/i, `${bridgeTag}</head>`);
    }
    return rewritten.replace(/(<html\b[^>]*>)/i, `$1<head>${bridgeTag}</head>`);
  }
  if (/<(?:head|body)[\s>]/i.test(rewritten)) {
    let bodyDoc = rewritten;
    if (/<head[\s>]/i.test(bodyDoc)) {
      if (bridgeTag) {
        bodyDoc = /<\/head>/i.test(bodyDoc)
          ? bodyDoc.replace(/<\/head>/i, `${bridgeTag}</head>`)
          : bodyDoc.replace(/(<head\b[^>]*>)/i, `$1${bridgeTag}`);
      }
      return `<!doctype html>\n<html>\n${bodyDoc}\n</html>`;
    }
    return `<!doctype html>\n<html><head><meta charset="utf-8">${bridgeTag}</head>\n${bodyDoc}\n</html>`;
  }
  return [
    '<!doctype html>',
    `<html><head><meta charset="utf-8">${bridgeTag}`,
    `</head><body data-kd-render-panel="${channel}#${nonce}">`,
    rewritten,
    '</body></html>',
  ].join('\n');
}

/** 宿主文档 channel(与 server-rs render_frame_template.html 一致) */
export const RENDER_PANEL_CHANNEL = 'kedai-render-panel-v1';
