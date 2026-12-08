// 正则脚本 HTML 渲染辅助工具（从 render.ts 拆出以保持单文件体量 < 1000 行）：
// 1. restoreCapturesSmart：严格遵守 F-P0-4 安全隔离边界（标签属性内永只走 escapeHtml），
//    但允许非脚本 HTML 包装器（如 <content> / <decree> / <choice>）正文插槽内的 LLM 文本
//    走 html:false 的安全 Markdown 渲染，修复裸 *斜体* 与段落未拆 <p> 的缺陷；
// 2. enhanceProseScrollAnchors：当角色卡正则显式产出 .ag-prose-start / .ag-prose-end
//    卷轴正文起止锚点时，自动将其包裹进 .ag-scroll-frame 并高亮段内「对话」与（内心独白），
//    无需跨源沙箱直接操纵宿主 DOM 树即可与宿主注入的多风格卷轴 CSS 完美对接。
import { renderInlineMarkdown, renderMarkdown } from '../markdown';
import { applyTrimStrings } from './regexReplace';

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
 * 先对纯静态模板提取 <script>/<style> 与降级 onclick,最后再把安全转义后的捕获值还原回 HTML。
 * 这样 LLM 输出中的 `<script>`/`onclick`/`data-kd-onclick` 永远不可能被提权为作者脚本或事件!
 */
export function isolateReplaceRefs(
  replaceString: string,
  args: unknown[],
  nonce: string,
  trimStrings?: string[],
  macros?: Parameters<typeof applyTrimStrings>[2],
): { template: string; captures: IsolatedCapture[] } {
  const withMatch = replaceString.replace(/{{match}}/gi, '$0');
  const match = args[0] as string;
  const maybeGroups = args[args.length - 1];
  const namedGroups =
    maybeGroups !== null && typeof maybeGroups === 'object'
      ? (maybeGroups as Record<string, string | undefined>)
      : undefined;
  const offsetIndex = namedGroups ? args.length - 3 : args.length - 2;
  const groupCount = offsetIndex - 1;
  const captures: IsolatedCapture[] = [];
  const template = withMatch.replaceAll(
    /\$(\d+)|\$<([^>]+)>/g,
    (_m, num: string | undefined, name: string | undefined) => {
      let raw: string;
      if (name !== undefined) {
        raw = namedGroups?.[name] ?? '';
      } else {
        const i = Number(num);
        raw = i === 0 ? match : i <= groupCount ? ((args[i] as string | undefined) ?? '') : '';
      }
      raw = applyTrimStrings(raw, trimStrings, macros);
      if (!raw) return '';
      const token = `\uE002KDAI_CAP_${captures.length}_${nonce}\uE003`;
      captures.push({ token, raw });
      return token;
    },
  );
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

const INNER_PH_ONLY_RE = /\uE000[^\uE001]*\uE001/g;
const INLINE_MD_HINT_RE = /[*_`~[\]]/;
const BLOCK_MD_HINT_RE = /(?:^|\n)\s*(?:#{1,6}\s|[-*+]\s|\d+\.\s|>\s|```|---)/;

/** 检测占位 token 在 HTML 中是否处于起始标签属性内部（`<... attr="...TOKEN...">`） */
function isTokenInsideHtmlTag(html: string, token: string): boolean {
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
 * - allowMarkdown=true 且位于标签正文内：
 *   - 仅含嵌套正则占位符（如 <choices> 里的多个 <choice> 占位符）：直接透传（保留嵌套块结构）；
 *   - 多行/块级正文（如 <content>$1</content>）：走 html:false 的安全 renderMarkdown，保留内层占位符；
 *   - 单行含行内标记（如 *斜体* / **粗体**）：走 html:false 的安全 renderInlineMarkdown。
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
      // 纯内层正则占位符（如 <choices> 内全为 <choice> 占位符）：不套 <p>，直接还原占位符
      replacement = escapeFn(raw);
    } else if (/\r?\n/.test(raw) || BLOCK_MD_HINT_RE.test(raw)) {
      // 多行正文：走安全 html:false Markdown（LLM 原生 HTML 仍全部转义，但段落与 *斜体* 正常解析）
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

/** 高亮段落纯文本节点内的「对话」(.ag-dlg) 与（内心独白）(.ag-mind)，严格跳过 HTML 标签内部 */
function highlightScrollParagraphs(inner: string): string {
  return inner.replace(/<p\b[^>]*>[\s\S]*?<\/p>/gi, (pBlock) =>
    pBlock.replace(/(<[^>]+>)|([^<]+)/g, (_whole, tag: string | undefined, text: string | undefined) => {
      if (tag !== undefined) return tag;
      if (!text || !/[「」（）]/.test(text)) return text ?? '';
      return text.replace(
        /(「[^「」\n]+」|（[^（）\n]+）)/g,
        (seg) => (seg.startsWith('「') ? `<span class="ag-dlg">${seg}</span>` : `<span class="ag-mind">${seg}</span>`),
      );
    }),
  );
}

/**
 * 识别并包装卷轴正文起止锚点（.ag-prose-start .. .ag-prose-end → .ag-scroll-frame + .ag-seal-stamp）。
 * 仅在角色卡正则显式输出起止锚点时生效，对普通角色卡零影响。
 */
export function enhanceProseScrollAnchors(html: string): string {
  if (!html.includes('ag-prose-start') || !html.includes('ag-prose-end')) return html;
  return html.replace(
    PROSE_ANCHOR_PAIR_RE,
    (_whole, inner: string) =>
      `<div class="ag-scroll-frame"><span class="ag-seal-stamp"></span>${highlightScrollParagraphs(inner)}</div>`,
  );
}
