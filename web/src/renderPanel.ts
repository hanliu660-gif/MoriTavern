// 消息渲染面板(阶段五 5b,TH-render 等价物)纯函数
// 约定式识别:消息内代码块文本含 `<html` 标记且含 `<head` 或 `<body` 时,
// 视为整页 HTML 面板,渲染为独立 iframe 宿主文档(见 server-rs render_frame_template.html)。

/** 代码块文本是否命中渲染面板判定(TH-render 约定:<html 必含,<head 与 <body 至少其一) */
export function isRenderCodeBlock(text: string): boolean {
  if (!text) return false;
  return text.includes('<html') && (text.includes('<head') || text.includes('<body'));
}

/** 从 `pre code` 容器提取未转义原文(面板 HTML 源码) */
export function extractCodeText(container: HTMLElement): string {
  return container.textContent ?? '';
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
 * `var(--TH-viewport-height)`（与酒馆助手 JS-Slash-Runner 同口径，避免自适应高度 iframe 内
 * `100vh` 触发无限增高循环或被默认帧高锁死）。无 vh 单位时原样返回。
 */
export function rewriteViewportHeightUnits(content: string): string {
  if (!content || !VH_UNIT_RE.test(content)) return content;

  let out = content;
  // 1) CSS 声明块中的 height / min-height / max-height（边界守卫避开 line-height / --custom-height）
  out = out.replace(
    /(^|[{;\s])((?:min-|max-)?height\s*:\s*)([^;{}]*?\d+(?:\.\d+)?(?:[dsl])?vh[^;{}]*)(?=\s*[;}])/gi,
    (_m, boundary: string, prop: string, val: string) => `${boundary}${prop}${convertVhToVariable(val)}`,
  );

  // 2) 行内 style="..." / style='...'（兼容末尾无分号的声明）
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

  // 3) JS: element.style.minHeight / height / maxHeight = "...vh"
  out = out.replace(
    /(\.style\.(?:minHeight|maxHeight|height)\s*=\s*(["']))([\s\S]*?)(\2)/gi,
    (match, prefix: string, _q: string, val: string, suffix: string) => {
      if (!VH_UNIT_RE.test(val)) return match;
      return `${prefix}${convertVhToVariable(val)}${suffix}`;
    },
  );

  // 4) JS: element.style.setProperty('min-height' | 'max-height' | 'height', "...vh")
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
 * 拼装完整面板 HTML 文档。
 * - 代码块可能是半截文档(只有 <body> 片段),自动补齐 <!doctype>/<html>/<head>/<body>;
 * - 已含 <html> 时原样保留(头部标签缺失由浏览器容错);
 * - 含 vh 高度单位或 `--TH-viewport-height` 时改写为 CSS 变量并注入宿主 viewport 监听桥;
 * - 所有父级通知消息统一带 channel/nonce(宿主按 nonce 认证,防伪造面板)。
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
