// 正则脚本 HTML 渲染辅助工具（从 render.ts 拆出以保持单文件体量 < 1000 行）：
// 1. isolateReplaceRefs / restoreCapturesSmart / restoreScriptCaptures：
//    严格遵守 F-P0-4 安全隔离边界（HTML/属性严格走 escapeHtml，非脚本包装器正文可安全走 html:false Markdown），
//    同时对 <script> 内捕获组做 JS 引号上下文转义与 </script 防逃逸，避免 JSON.parse('$1') / `$1` 被 HTML 实体破坏；
// 2. enhanceProseScrollAnchors：卷轴正文起止锚点包装与「对话」/（独白）高亮（兼容 Markdown <q> 包裹）。
import { renderInlineMarkdown, renderMarkdown } from '../markdown';
import { resolveReplaceCapture, type RegexDisplayMacroCtx } from './regexReplace';

export interface IsolatedCapture {
  token: string;
  raw: string;
}

/** 生成每次渲染独立的不可预测占位符 nonce(消除 KDAI_PH_1/KDAI_PH_10 前缀碰撞与 LLM 字面伪造) */
export function makeRenderNonce(): string {
  return `${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 10)}`;
}

/**
 * F-P0-4 两阶段捕获组隔离:
 * 将静态模板中的 `{{match}}`/`$0`/`$1..$n`/`$<name>` 替换为不可伪造私有区占位符,
 * 先对纯静态模板提取 <script>/<style> 与降级 onclick,最后再按目标上下文安全还原。
 */
export function isolateReplaceRefs(
  replaceString: string,
  args: unknown[],
  nonce: string,
  trimStrings?: string[],
  macros?: RegexDisplayMacroCtx,
): { template: string; captures: IsolatedCapture[] } {
  const captures: IsolatedCapture[] = [];
  const template = replaceString
    .replace(/{{match}}/gi, '$0')
    .replaceAll(/\$(\d+)|\$<([^>]+)>/g, (_m, num?: string, name?: string) => {
      const raw = resolveReplaceCapture(args, num, name, trimStrings, macros);
      if (!raw) return '';
      const token = `\uE002KDAI_CAP_${captures.length}_${nonce}\uE003`;
      captures.push({ token, raw });
      return token;
    });
  return { template, captures };
}

/** 将隔离的捕获组占位符以 HTML 转义后的纯文本安全还原到已清洗 HTML 中 */
export function restoreIsolatedCaptures(
  html: string,
  captures: IsolatedCapture[],
  escapeFn: (s: string) => string,
): string {
  let out = html;
  for (const { token, raw } of captures) {
    if (out.includes(token)) out = out.split(token).join(escapeFn(raw));
  }
  return out;
}

/** 转义 </script 闭合序列，防止捕获内容提前闭合 <script> 标签 */
export function escapeScriptCloseTag(s: string): string {
  return s.replace(/<\/(script)/gi, '<\\/$1');
}

function jsQuoteContextAt(code: string, target: number): "'" | '"' | '`' | null {
  let q: "'" | '"' | '`' | null = null;
  for (let i = 0; i < target; i++) {
    const ch = code[i];
    if (q) {
      if (ch === '\\') { i++; continue; }
      if (ch === q) q = null;
      else if (ch === '\n' && q !== '`') q = null;
      continue;
    }
    if (ch === '/' && code[i + 1] === '/') {
      const nl = code.indexOf('\n', i + 2);
      if (nl < 0 || nl >= target) return null;
      i = nl;
      continue;
    }
    if (ch === '/' && code[i + 1] === '*') {
      const end = code.indexOf('*/', i + 2);
      if (end < 0 || end + 1 >= target) return null;
      i = end + 1;
      continue;
    }
    if (ch === "'" || ch === '"' || ch === '`') q = ch;
  }
  return q;
}

function encodeCaptureForJs(raw: string, quote: "'" | '"' | '`' | null): string {
  if (quote === '`') {
    return escapeScriptCloseTag(
      raw.replace(/\\/g, '\\\\').replace(/`/g, '\\`').replace(/\$\{/g, '\\${'),
    );
  }
  if (quote === "'" || quote === '"') {
    const esc = raw
      .replace(/\\/g, '\\\\')
      .replace(quote === "'" ? /'/g : /"/g, `\\${quote}`)
      .replace(/\n/g, '\\n')
      .replace(/\r/g, '\\r')
      .replace(/\u2028/g, '\\u2028')
      .replace(/\u2029/g, '\\u2029');
    return escapeScriptCloseTag(esc);
  }
  let serialized: string;
  try {
    serialized = JSON.stringify(JSON.parse(raw));
  } catch {
    serialized = JSON.stringify(raw);
  }
  return escapeScriptCloseTag(serialized).replace(/\u2028/g, '\\u2028').replace(/\u2029/g, '\\u2029');
}

/**
 * 上下文感知的 <script> 捕获还原：
 * 保留引号/JSON 语义（不做 &quot;/&#39; HTML 转义），同时转义闭合引号与 </script 防注入逃逸。
 */
export function restoreScriptCaptures(code: string, captures: IsolatedCapture[]): string {
  if (captures.length === 0) return code;
  let out = code;
  for (const { token, raw } of captures) {
    let from = 0;
    while (true) {
      const idx = out.indexOf(token, from);
      if (idx < 0) break;
      const rep = encodeCaptureForJs(raw, jsQuoteContextAt(out, idx));
      out = out.slice(0, idx) + rep + out.slice(idx + token.length);
      from = idx + rep.length;
    }
  }
  return out;
}

const INNER_PH_ONLY_RE = /\uE000[^\uE001]*\uE001/g;
const INLINE_MD_HINT_RE = /[*_`~[\]]/;
const BLOCK_MD_HINT_RE = /(?:^|\n)\s*(?:#{1,6}\s|[-*+]\s|\d+\.\s|>\s|```|---)/;

/** 检测占位 token 在 HTML 中是否处于起始标签属性内部（`<... attr="...TOKEN...">`） */
export function isTokenInsideHtmlTag(html: string, token: string): boolean {
  let pos = 0;
  while (true) {
    const idx = html.indexOf(token, pos);
    if (idx < 0) return false;
    const lastLt = html.lastIndexOf('<', idx);
    const lastGt = html.lastIndexOf('>', idx);
    if (lastLt > lastGt) return true;
    pos = idx + token.length;
  }
}

/**
 * 还原 F-P0-4 隔离捕获组：
 * - allowMarkdown=false 或 token 位于标签属性内：严格仅做 escapeHtml；
 * - allowMarkdown=true 且位于标签正文内：安全渲染 Markdown 或透传内层占位符。
 */
export function restoreCapturesSmart(
  html: string,
  captures: IsolatedCapture[],
  escapeFn: (s: string) => string,
  allowMarkdown: boolean,
): string {
  let out = html;
  for (const { token, raw } of captures) {
    if (!out.includes(token)) continue;
    let replacement: string;
    if (!allowMarkdown || isTokenInsideHtmlTag(out, token)) {
      replacement = escapeFn(raw);
    } else if (!raw.replace(INNER_PH_ONLY_RE, '').trim()) {
      replacement = escapeFn(raw);
    } else if (/\r?\n/.test(raw) || BLOCK_MD_HINT_RE.test(raw)) {
      replacement = renderMarkdown(raw)
        .replace(/<p>\s*(\uE000KDAI_PH_[^\uE001]+\uE001)\s*<\/p>/g, '$1')
        .trim();
    } else if (INLINE_MD_HINT_RE.test(raw)) {
      replacement = renderInlineMarkdown(raw);
    } else {
      replacement = escapeFn(raw);
    }
    out = out.split(token).join(replacement);
  }
  return out;
}

const PROSE_ANCHOR_PAIR_RE =
  /<div\b[^>]*class="[^"]*\b(?:custom-)?ag-prose-start\b[^"]*"[^>]*><\/div>([\s\S]*?)<div\b[^>]*class="[^"]*\b(?:custom-)?ag-prose-end\b[^"]*"[^>]*><\/div>/gi;

/** 高亮段落纯文本节点内的「对话」(.ag-dlg) 与（内心独白）(.ag-mind)，兼容 Markdown <q> 包裹且严格跳过标签内部 */
function highlightScrollParagraphs(inner: string): string {
  return inner.replace(/<p\b[^>]*>[\s\S]*?<\/p>/gi, (pBlock) =>
    pBlock
      .replace(/<q>(「[^「」\n]+」)<\/q>/gi, '$1')
      .replace(/(<[^>]+>)|([^<]+)/g, (_whole, tag: string | undefined, text: string | undefined) => {
        if (tag !== undefined) return tag;
        if (!text || !/[「」（）]/.test(text)) return text ?? '';
        return text.replace(
          /(「[^「」\n]+」|（[^（）\n]+）)/g,
          (seg) => (seg.startsWith('「') ? `<span class="ag-dlg">${seg}</span>` : `<span class="ag-mind">${seg}</span>`),
        );
      }),
  );
}

/** 识别并包装卷轴正文起止锚点（.ag-prose-start .. .ag-prose-end → .ag-scroll-frame + .ag-seal-stamp） */
export function enhanceProseScrollAnchors(html: string): string {
  if (!html.includes('ag-prose-start') || !html.includes('ag-prose-end')) return html;
  return html.replace(
    PROSE_ANCHOR_PAIR_RE,
    (_whole, inner: string) =>
      `<div class="ag-scroll-frame"><span class="ag-seal-stamp"></span>${highlightScrollParagraphs(inner)}</div>`,
  );
}
