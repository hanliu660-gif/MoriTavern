// 消息 HTML 渲染工具
// 流程:单遍顺序执行显示层正则脚本(全局 → 预设 → 卡级)，捕获组走 F-P0-4 两阶段隔离；
// 样式作用域化，可执行脚本受控提取，<UpdateVariable> 块由 mvu 解析器剥离。
import type { RegexScript } from './api';
import { parseUpdateVariable } from './mvu/parser';
import { leadingGameRecap, renderMarkdownWithHtml, stripHtmlComments } from './markdown';
import {
  applyKeyframeRename,
  sanitizeScopedCss,
  scopeCss,
  stripStyleCloseTags,
} from './cssSanitize';
import {
  extractFallbackThinkBlocks,
  foldFallbackThinkTags,
  injectFontAwesomeFallbackIcons,
  isSingleThinkBlock,
  scriptTargetsPresentThinkTag,
  stripEsmSyntax,
} from './utils/htmlCompat';
import {
  registerInlineCard,
  isScriptedPageDocument,
  stripDocumentFence,
  restoreInlineCardCaptures,
  buildInlineCardHtml,
  buildRemoteResourceHtml,
  extractStandaloneBodyLoadUrl,
  inlineCardNonce,
  escapeAttr,
  isExecutableScriptType,
} from './inlineCardRegistry';
import {
  compileRegexScript,
  expandReplaceRefs,
  substituteReplaceMacros,
  type RegexDisplayMacroCtx,
} from './utils/regexReplace';
import {
  enhanceProseScrollAnchors,
  isolateReplaceRefs,
  isTokenInsideHtmlTag,
  makeRenderNonce,
  restoreCapturesSmart,
  restoreIsolatedCaptures,
  restoreScriptCaptures,
  type IsolatedCapture,
} from './utils/regexRenderHelpers';
import { sanitizeMessageHtml, sanitizeVisibleHtml } from './utils/htmlSanitizeRules';
import { applyHostMacroLikes } from './utils/tavernMacroLike';

export { stripEsmSyntax } from './utils/htmlCompat';
export {
  stableFrameNonce,
  isScriptedPageDocument,
  stripDocumentFence,
  buildInlineCardHtml,
  inlineCardNonce,
  SCRIPT_ERROR_CLASS,
  isCardOwnedByFrame,
  clearScriptErrorNotices,
  extractBodyLoadUrl,
  isSafeResourceUrl,
  buildRemoteResourceHtml,
} from './inlineCardRegistry';
export {
  applyKeyframeRename,
  cssUrlsSafe,
  sanitizeCssDeclarations,
  sanitizeScopedCss,
  sanitizeStyleAttribute,
  scopeCss,
  stripCssComments,
} from './cssSanitize';
export {
  compileRegexScript,
  expandReplaceRefs,
  splitJsRegex,
  substituteReplaceMacros,
} from './utils/regexReplace';
export { sanitizeMessageHtml, sanitizeVisibleHtml } from './utils/htmlSanitizeRules';

export type DisplayMacroCtx = RegexDisplayMacroCtx;
export const expandDisplayMacros = substituteReplaceMacros;

/** HTML 转义(防注入) */
export const escapeHtml = escapeAttr;

/** 从惰性数据 <script type="text/plain"|"application/json"> 提取安全标识属性(class/id/data-*) */
function extractInertScriptAttrs(attrs: string): string {
  const kept: string[] = [];
  const re = /\s([a-zA-Z][\w-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(attrs)) !== null) {
    const name = m[1].toLowerCase();
    const val = m[2] ?? m[3] ?? m[4] ?? '';
    if (name === 'class' || name === 'id' || name.startsWith('data-')) {
      kept.push(`${name}="${escapeHtml(val)}"`);
    }
  }
  return kept.length ? ' ' + kept.join(' ') : '';
}

/** 提取可执行 <script> 源码(跳过 text/plain、application/json 等非 JS 数据块,并剥掉 ESM import/export) */
export function extractScripts(s: string): string[] {
  const out: string[] = [];
  const re = /<script(\b[^>]*)>([\s\S]*?)<\/script\s*>/gi;
  let m: RegExpExecArray | null;
  while ((m = re.exec(s)) !== null) {
    if (!isExecutableScriptType(m[1])) continue;
    const raw = m[2].trim();
    if (!raw) continue;
    const code = stripEsmSyntax(raw).trim();
    if (code) out.push(code);
  }
  return out;
}

/** 提取并移除 <style> 内容 */
export function extractStyles(s: string): string[] {
  const out: string[] = [];
  const re = /<style\b[^>]*>([\s\S]*?)<\/style\s*>/gi;
  let m: RegExpExecArray | null;
  while ((m = re.exec(s)) !== null) {
    if (m[1].trim()) out.push(m[1].trim());
  }
  return out;
}

/** 内联事件处理器降级为数据属性(onclick="fn(this)" → data-kd-onclick="fn(this)") */
export function demoteInlineHandlers(html: string): string {
  return html.replace(
    /<([a-zA-Z][a-zA-Z0-9-]*)((?:"[^"]*"|'[^']*'|[^>"'])+)>/g,
    (_whole: string, tag: string, attrs: string): string => {
      const rewritten = attrs.replace(
        /\s(on[a-zA-Z]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g,
        (_m, name: string, dq?: string, sq?: string, bare?: string): string => {
          const value = dq ?? sq ?? bare ?? '';
          return ` data-kd-${name.toLowerCase()}="${value.replace(/"/g, '&quot;')}"`;
        },
      );
      return `<${tag}${rewritten}>`;
    },
  );
}

/** 移除 head/可执行 script/style 骨架,保留 body 可见内容与惰性数据 script */
function extractBody(s: string): string {
  let t = s;
  const headMatch = /<head\b[\s\S]*?<\/head>/i.exec(t);
  if (headMatch) {
    const bodyMatch = /<body\b[^>]*>([\s\S]*?)<\/body>/i.exec(t);
    t = bodyMatch ? bodyMatch[1] : t.slice(headMatch[0].length);
  }
  t = t.replace(/<script(\b[^>]*)>([\s\S]*?)<\/script\s*>/gi, (_whole, attrs: string, inner: string) => {
    if (isExecutableScriptType(attrs)) return '';
    return `<div${extractInertScriptAttrs(attrs)} data-kd-raw-script="1" style="display:none">${escapeHtml(inner)}</div>`;
  });
  return t.replace(/<style\b[\s\S]*?<\/style\s*>/gi, '').trim();
}

export interface ScopedScriptHtml {
  html: string;
  scripts: string[];
  scopeId: string;
}

let scopeSeq = 0;
const FENCE_OPEN_RE = /^```(?:html|html\.handlebars)?\s*\r?\n?/i;
const FENCE_CLOSE_RE = /\r?\n?```\s*$/;
const ONLY_PH_RE = /^\s*(\uE000KDAI_PH_\d+_[^\uE001]+\uE001)\s*$/;

/** 把脚本 replaceString 转成作用域化 HTML + 待执行脚本 */
export function buildScopedScriptHtml(replaceString: string, seed?: string): ScopedScriptHtml {
  let s = replaceString;
  if (FENCE_OPEN_RE.test(s)) s = s.replace(FENCE_OPEN_RE, '');
  if (FENCE_CLOSE_RE.test(s)) s = s.replace(FENCE_CLOSE_RE, '');

  const styles = extractStyles(s);
  const scripts = extractScripts(s);
  const body = injectFontAwesomeFallbackIcons(sanitizeVisibleHtml(demoteInlineHandlers(extractBody(s))));
  if (!body.trim() && scripts.length === 0) {
    return { html: '', scripts, scopeId: '' };
  }
  const scopeId = seed ? `k${seed}` : `k${Date.now().toString(36)}${(scopeSeq++).toString(36)}`;

  let cssText = '';
  for (const css of styles) {
    const scoped = scopeCss(sanitizeScopedCss(css), scopeId);
    cssText += stripStyleCloseTags(applyKeyframeRename(scoped.css, scoped.keyframes)) + '\n';
  }
  cssText = stripStyleCloseTags(cssText);

  const html = `<div data-kd-scope="${scopeId}">${cssText.trim() ? `<style>${cssText}</style>` : ''}${body}</div>`;
  return { html, scripts, scopeId };
}

/** 酒馆楼层深度过滤:depth 0 = 最新一条消息,向历史递增 */
export function scriptAppliesAtDepth(script: RegexScript, depth: number | undefined): boolean {
  if (depth === undefined) return true;
  if (script.min_depth != null && depth < script.min_depth) return false;
  if (script.max_depth != null && depth > script.max_depth) return false;
  return true;
}

/** 判断脚本是否仅作用于发往 LLM 的提示词(显示层仅跳过 prompt_only=true 且非 markdown_only) */
function isPromptOnlyDisplaySkip(script: RegexScript): boolean {
  return script.prompt_only === true && !script.markdown_only;
}

/** ST placement 过滤:缺省 placement 按旧数据默认 [1, 2];显式空数组 [] 永不自动触发 */
export function scriptAppliesAtPlacement(script: RegexScript, placement: number | undefined): boolean {
  if (placement === undefined) return true;
  if (!Array.isArray(script.placement)) return placement === 1 || placement === 2;
  if (script.placement.length === 0) return false;
  return script.placement.includes(placement);
}

function shouldRunDisplayScript(
  script: RegexScript,
  depth: number | undefined,
  macros?: DisplayMacroCtx,
): boolean {
  if (!script.enabled || isPromptOnlyDisplaySkip(script)) return false;
  if (macros?.isEdit && !(script.run_on_edit ?? script.runOnEdit)) return false;
  return scriptAppliesAtDepth(script, depth) && scriptAppliesAtPlacement(script, macros?.placement);
}

const BLOCK_HTML_RE =
  /<\/?(?:div|p|table|thead|tbody|tfoot|tr|td|th|ul|ol|li|dl|dt|dd|h[1-6]|details|summary|form|hr|blockquote|pre|section|header|footer|nav|article|aside|main|figure|figcaption|svg|iframe|br|head|body|html|style|script)\b/i;

function isInlineReplacement(value: string): boolean {
  if (/^\s*```/.test(value)) return false;
  return !BLOCK_HTML_RE.test(value);
}

const PH_SEGMENT_RE = /(\uE000KDAI_PH_\d+_[^\uE001]+\uE001)/g;

/** 判断替换模板是否纯文本（不含任何 HTML 标签或代码围栏，先剥除捕获引用避免 $<tag> 误判） */
function isPlainTextReplaceTemplate(replaceString: string, macros?: DisplayMacroCtx): boolean {
  const staticTpl = (macros ? substituteReplaceMacros(replaceString, macros) : replaceString)
    .replace(/{{match}}/gi, '')
    .replace(/\$<[^>]+>|\$\d+/g, '');
  return isInlineReplacement(staticTpl) && !/<[a-zA-Z!/]/.test(staticTpl);
}

/** 轻量单遍正则渲染(纯文本转义 + 脚本 HTML 占位还原;严格遵循原始 flags 与单遍顺序) */
export function renderScriptedHtml(
  text: string,
  scripts: RegexScript[],
  depth?: number,
  macros?: DisplayMacroCtx,
): string {
  const nonce = makeRenderNonce();
  const placeholders: Array<{ ph: string; value: string }> = [];
  const mlRole = macros?.placement === 1 ? 'user' : macros?.placement === 2 ? 'assistant' : 'system';
  let source = applyHostMacroLikes(text, { role: mlRole });
  for (const script of scripts) {
    if (!shouldRunDisplayScript(script, depth, macros)) continue;
    const re = compileRegexScript(script.find_regex, script.substitute_regex, macros);
    if (!re) continue;
    if (!script.replace_string || !script.replace_string.trim()) {
      source = source.replace(re, '');
      continue;
    }
    if (isPlainTextReplaceTemplate(script.replace_string, macros)) {
      let hit = false;
      const runPlain = (seg: string): string => {
        re.lastIndex = 0;
        return seg.replace(re, (...args: unknown[]) => {
          hit = true;
          const expanded = expandReplaceRefs(script.replace_string, args, script.trim_strings, macros);
          return macros ? substituteReplaceMacros(expanded, macros) : expanded;
        });
      };
      if (!source.includes('\uE000KDAI_PH_')) {
        source = runPlain(source);
      } else {
        const parts = source.split(PH_SEGMENT_RE);
        for (let i = 0; i < parts.length; i += 2) {
          if (!parts[i] || (!re.global && hit)) continue;
          parts[i] = runPlain(parts[i]);
        }
        source = parts.join('');
      }
      continue;
    }
    source = source.replace(re, (...args: unknown[]) => {
      const ph = `\uE000KDAI_PH_${placeholders.length}_${nonce}\uE001`;
      const { template, captures } = isolateReplaceRefs(
        script.replace_string,
        args,
        nonce,
        script.trim_strings,
        macros,
      );
      const tpl = macros ? substituteReplaceMacros(template, macros) : template;
      placeholders.push({
        ph,
        value: restoreIsolatedCaptures(cleanScriptHtml(tpl), captures, escapeHtml),
      });
      return ph;
    });
  }
  if (placeholders.length === 0) return escapeHtml(source);
  let html = escapeHtml(source);
  for (let i = placeholders.length - 1; i >= 0; i--) {
    const { ph, value } = placeholders[i];
    if (html.includes(ph)) html = html.split(ph).join(value);
  }
  return html;
}

export interface ScopedRenderResult {
  html: string;
  blocks: Array<{ scopeId: string; scripts: string[] }>;
}

interface PlaceholderEntry {
  ph: string;
  matched: string;
  template: string;
  originalTemplate?: string;
  captures: IsolatedCapture[];
  plainExpanded: string;
  isPlainTextTemplate: boolean;
  isNested: boolean;
  cancelled: boolean;
  preBuiltHtml?: string;
}

export function buildPassivePanel(code: string, seed: string): string {
  const id = `sv-rp-${seed}`;
  const escCode = escapeAttr(code);
  // 静态预览不注册运行时，也不使用允许脚本的渲染页。文档内部禁止外部加载与交互。
  const body = sanitizeMessageHtml(code, seed);
  const csp = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
  const tone = typeof document === 'undefined' ? 'auto' : document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light';
  const darkBody = '{color:#e9eeec;background:#1d2a28}';
  const preview = `<!doctype html><html data-kd-static-tone="${tone}"><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}">` +
    '<style>body{overflow-wrap:anywhere;font:16px/1.6 system-ui;color:#253e36;background:#f9faf6}img{max-width:100%}' +
    `html[data-kd-static-tone=dark] body${darkBody}@media(prefers-color-scheme:dark){html[data-kd-static-tone=auto] body${darkBody}}</style>` +
    `<main inert>${body || '这张卡需要执行脚本才能显示内容。'}</main>`;
  const note = /<script\b|\son\w+\s*=/i.test(code)
    ? '脚本尚未运行。信任此卡时，可在上方或更多操作中授权角色卡 JS。'
    : '静态预览未加载外部资源。';
  return (
    `<div class="TH-render sv-render-panel" id="${escapeAttr(id)}" data-kd-render-panel="1" data-kd-render-code="${escCode}">` +
    '<div class="sv-render-panel-head"><span class="sv-render-panel-title">静态预览</span>' +
    '<button type="button" class="sv-render-panel-toggle" aria-expanded="true" title="查看源码">收起 ▾</button></div>' +
    `<div class="sv-render-panel-note">${note}</div>` +
    `<iframe class="sv-render-panel-frame" data-kd-static-body="1" data-kd-static-tone="${tone}" sandbox="" referrerpolicy="no-referrer" ` +
    `style="height:clamp(140px,34vh,380px)" title="角色卡静态预览" srcdoc="${escapeAttr(preview)}"></iframe></div>`
  );
}

/**
 * 单遍顺序应用显示层正则脚本（全局 → 预设 → 卡级），返回作用域化 HTML + 待执行脚本块。
 * - 无损显示策略：执行 `markdown_only: true` 与 destructive (`!markdown_only && !prompt_only`) 脚本，仅跳过 `prompt_only: true`；
 * - 忠实保留作者原始正则 flags（缺省 `g` 仅替换首个匹配）；
 * - 严格保持 F-P0-4 两阶段隔离，同时对 `<script>` 块内捕获做 JS 上下文安全还原。
 */
export function renderScopedScripts(
  text: string,
  scripts: RegexScript[],
  seed?: string,
  depth?: number,
  macros?: DisplayMacroCtx,
  // false 与省略沿用内联解析。实际消息未授权时显式使用 passive，不返回可执行块。
  framePages?: boolean | 'passive',
): ScopedRenderResult | null {
  const { cleaned } = parseUpdateVariable(text);
  const mlRole = macros?.placement === 1 ? 'user' : macros?.placement === 2 ? 'assistant' : 'system';
  let source = applyHostMacroLikes(cleaned, { role: mlRole });
  const nonce = makeRenderNonce();
  const placeholders: PlaceholderEntry[] = [];
  let mutatedByRender = source !== cleaned;

  const storeFold = (rendered: string): string => {
    const ph = `\uE000KDAI_PH_${placeholders.length}_${nonce}\uE001`;
    placeholders.push({
      ph,
      matched: '',
      template: '',
      captures: [],
      plainExpanded: '',
      isPlainTextTemplate: false,
      isNested: false,
      cancelled: false,
      preBuiltHtml: rendered,
    });
    return ph;
  };

  const protectUnmatchedThinkBlocks = (): void => {
    source = extractFallbackThinkBlocks(source, (detailsMd) => {
      const rendered = sanitizeMessageHtml(renderMarkdownWithHtml(detailsMd), seed);
      return rendered.trim() ? storeFold(rendered) : '';
    });
  };

  let lastThinkScriptIdx = -1;
  for (let i = 0; i < scripts.length; i++) {
    if (shouldRunDisplayScript(scripts[i], depth, macros) && scriptTargetsPresentThinkTag(source, scripts[i].find_regex)) {
      lastThinkScriptIdx = i;
    }
  }
  let thinkProtected = false;
  if (lastThinkScriptIdx < 0) {
    protectUnmatchedThinkBlocks();
    thinkProtected = true;
  }

  for (let si = 0; si < scripts.length; si++) {
    if (!thinkProtected && si > lastThinkScriptIdx) {
      protectUnmatchedThinkBlocks();
      thinkProtected = true;
    }
    const script = scripts[si];
    if (!shouldRunDisplayScript(script, depth, macros)) continue;
    const re = compileRegexScript(script.find_regex, script.substitute_regex, macros);
    if (!re) continue;

    // 1) 空替换串（隐藏/清理类脚本）：在单遍顺序中的当前位置直接作用于 source 与前序模板/捕获
    if (!script.replace_string || !script.replace_string.trim()) {
      re.lastIndex = 0;
      let hit = false;
      source = source.replace(re, () => {
        hit = true;
        return '';
      });
      for (let pi = placeholders.length - 1; pi >= 0; pi--) {
        const p = placeholders[pi];
        if (p.cancelled || p.preBuiltHtml !== undefined || (!re.global && hit)) continue;
        re.lastIndex = 0;
        let tplHit = false;
        const nextTpl = p.template.replace(re, () => {
          tplHit = true;
          hit = true;
          return '';
        });
        if (tplHit) {
          p.template = nextTpl;
          const nowPlain = isInlineReplacement(nextTpl) && !/<[a-zA-Z!/]/.test(nextTpl);
          p.isPlainTextTemplate = nowPlain;
          if (nowPlain) {
            let restored = nextTpl;
            for (const { token, raw } of p.captures) {
              if (restored.includes(token)) restored = restored.split(token).join(raw);
            }
            p.plainExpanded = restored;
            if (source.includes(p.ph)) {
              source = source.split(p.ph).join(restored);
              p.cancelled = true;
              if (restored !== p.matched) mutatedByRender = true;
            }
          }
        }
        if (!p.cancelled && (re.global || !hit) && !/<script\b/i.test(p.template) && !isScriptedPageDocument(p.template)) {
          for (const cap of p.captures) {
            if (!cap.raw || (!re.global && hit)) continue;
            re.lastIndex = 0;
            cap.raw = cap.raw.replace(re, () => {
              hit = true;
              return '';
            });
          }
        }
      }
      continue;
    }

    // 1.5) 纯文本替换脚本（无 HTML 标签与代码围栏，如 OS分割 / 思维链标签转义 / 杀八股）：
    // 就地改写 source 与前序非脚本占位符捕获，避免把整段正文包成不透明占位符截断或覆盖后续 HTML/iframe 美化正则
    if (isPlainTextReplaceTemplate(script.replace_string, macros)) {
      let scriptHit = false;
      const applyPlain = (input: string): string => {
        if (!input.includes('\uE000KDAI_PH_')) {
          re.lastIndex = 0;
          return input.replace(re, (...args: unknown[]) => {
            scriptHit = true;
            const expanded = expandReplaceRefs(script.replace_string, args, script.trim_strings, macros);
            return macros ? substituteReplaceMacros(expanded, macros) : expanded;
          });
        }
        const parts = input.split(PH_SEGMENT_RE);
        for (let i = 0; i < parts.length; i += 2) {
          if (!parts[i] || (!re.global && scriptHit)) continue;
          re.lastIndex = 0;
          parts[i] = parts[i].replace(re, (...args: unknown[]) => {
            scriptHit = true;
            const expanded = expandReplaceRefs(script.replace_string, args, script.trim_strings, macros);
            return macros ? substituteReplaceMacros(expanded, macros) : expanded;
          });
        }
        return parts.join('');
      };

      const beforeSource = source;
      source = applyPlain(source);
      if (source !== beforeSource) mutatedByRender = true;
      if (!re.global && scriptHit) continue;

      for (let pi = 0; pi < placeholders.length; pi++) {
        const prev = placeholders[pi];
        if (prev.cancelled || prev.preBuiltHtml !== undefined || (!re.global && scriptHit)) continue;
        if (/<script\b/i.test(prev.template) || isScriptedPageDocument(prev.template)) continue;
        let capChanged = false;
        for (const cap of prev.captures) {
          if (!cap.raw || (!re.global && scriptHit)) continue;
          if (isTokenInsideHtmlTag(prev.template, cap.token)) continue;
          const beforeCap = cap.raw;
          cap.raw = applyPlain(cap.raw);
          if (cap.raw !== beforeCap) {
            capChanged = true;
            mutatedByRender = true;
          }
        }
        if (capChanged && prev.isPlainTextTemplate) {
          let expanded = prev.template;
          for (const { token, raw } of prev.captures) {
            if (expanded.includes(token)) expanded = expanded.split(token).join(raw);
          }
          prev.plainExpanded = expanded;
        }
      }
      continue;
    }

    // 2) HTML / 代码围栏替换串：按单遍顺序替换 source，并向未被本条吞并的前序非脚本占位符传播嵌套/串联匹配
    const prevCount = placeholders.length;
    let scriptHit = false;
    const replaceIntoPlaceholder = (input: string, isNested: boolean): string => {
      re.lastIndex = 0;
      return input.replace(re, (...args: unknown[]) => {
        // 无 JS 授权时，整页折叠卡的开关无法运行。将独立思考块留给内置折叠。
        const match = args[0] as string;
        if ((framePages === false || framePages === 'passive') && macros?.placement === 2 &&
            isSingleThinkBlock(match) && isScriptedPageDocument(script.replace_string)) {
          return match;
        }
        scriptHit = true;
        const ph = `\uE000KDAI_PH_${placeholders.length}_${nonce}\uE001`;
        const { template: rawTpl, captures } = isolateReplaceRefs(
          script.replace_string,
          args,
          nonce,
          script.trim_strings,
          macros,
        );
        const template = macros ? substituteReplaceMacros(rawTpl, macros) : rawTpl;
        const isPlainTextTemplate = isInlineReplacement(template) && !/<[a-zA-Z!/]/.test(template);
        let plainExpanded = '';
        if (isPlainTextTemplate) {
          plainExpanded = expandReplaceRefs(script.replace_string, args, script.trim_strings, macros);
          if (macros) plainExpanded = substituteReplaceMacros(plainExpanded, macros);
        }
        placeholders.push({
          ph,
          matched: args[0] as string,
          template,
          originalTemplate: script.replace_string,
          captures,
          plainExpanded,
          isPlainTextTemplate,
          isNested,
          cancelled: false,
        });
        return ph;
      });
    };

    source = replaceIntoPlaceholder(source, false);
    if (!re.global && scriptHit) continue;

    const capturedPhs = new Set<string>();
    for (let ni = prevCount; ni < placeholders.length; ni++) {
      for (const cap of placeholders[ni].captures) {
        for (let pi = 0; pi < prevCount; pi++) {
          if (cap.raw.includes(placeholders[pi].ph)) capturedPhs.add(placeholders[pi].ph);
        }
      }
    }

    for (let pi = 0; pi < prevCount; pi++) {
      const prev = placeholders[pi];
      if (prev.cancelled || prev.preBuiltHtml !== undefined || capturedPhs.has(prev.ph) || (!re.global && scriptHit)) continue;
      if (/<script\b/i.test(prev.template) || isScriptedPageDocument(prev.template)) continue;
      let capChanged = false;
      for (const cap of prev.captures) {
        if (!cap.raw || (!re.global && scriptHit)) continue;
        if (isTokenInsideHtmlTag(prev.template, cap.token)) continue;
        const beforeCap = cap.raw;
        cap.raw = replaceIntoPlaceholder(cap.raw, !prev.isPlainTextTemplate);
        if (cap.raw !== beforeCap) capChanged = true;
      }
      if (!re.global && scriptHit) {
        if (capChanged && prev.isPlainTextTemplate) {
          let expanded = prev.template;
          for (const { token, raw } of prev.captures) {
            if (expanded.includes(token)) expanded = expanded.split(token).join(raw);
          }
          prev.plainExpanded = expanded;
        }
        continue;
      }
      const beforeTpl = prev.template;
      const nextTpl = replaceIntoPlaceholder(beforeTpl, !prev.isPlainTextTemplate && !/^\s*```/.test(beforeTpl));
      if (nextTpl !== beforeTpl || (capChanged && prev.isPlainTextTemplate)) {
        prev.template = nextTpl;
        if (prev.isPlainTextTemplate) {
          let expanded = nextTpl;
          for (const { token, raw } of prev.captures) {
            if (expanded.includes(token)) expanded = expanded.split(token).join(raw);
          }
          prev.plainExpanded = expanded;
        } else {
          const unwrapped = nextTpl.replace(FENCE_OPEN_RE, '').replace(FENCE_CLOSE_RE, '');
          const onlyPh = ONLY_PH_RE.exec(unwrapped);
          if (onlyPh && source.includes(prev.ph)) {
            source = source.split(prev.ph).join(onlyPh[1]);
            prev.cancelled = true;
          }
        }
      }
    }
  }

  if (!thinkProtected) {
    protectUnmatchedThinkBlocks();
  }

  // 作者正则先行。只替换仍完整保留的原块，避免改写面板捕获，也不让面板正则吃掉新生成的 summary。
  if (macros?.placement === 2) {
    const recap = leadingGameRecap(cleaned);
    if (recap && source.includes(recap.raw)) source = source.replace(recap.raw, () => storeFold(recap.html));
  }

  const activeCount = placeholders.filter((p) => !p.cancelled).length;
  if (activeCount === 0) {
    if (!mutatedByRender) return null;
    return { html: renderMdSegment(source, seed), blocks: [] };
  }

  // 逆序先将纯文本占位符回填到 source 与所有外层捕获组
  for (let i = placeholders.length - 1; i >= 0; i--) {
    const p = placeholders[i];
    if (p.cancelled || !p.isPlainTextTemplate) continue;
    if (source.includes(p.ph)) source = source.split(p.ph).join(p.plainExpanded);
    for (let j = 0; j < placeholders.length; j++) {
      if (j === i) continue;
      const outer = placeholders[j];
      if (outer.cancelled) continue;
      for (const cap of outer.captures) {
        if (cap.raw.includes(p.ph)) cap.raw = cap.raw.split(p.ph).join(p.plainExpanded);
      }
    }
  }

  const inlineHtmlMap = new Map<string, string>();
  const resolvedHtmlByIndex = new Map<number, string>();
  const built: Array<{ index: number; pageFrame?: boolean; scoped: ScopedScriptHtml }> = [];

  for (let i = 0; i < placeholders.length; i++) {
    const p = placeholders[i];
    if (p.cancelled) continue;
    if (p.preBuiltHtml !== undefined) {
      resolvedHtmlByIndex.set(i, p.preBuiltHtml);
      built.push({ index: i, pageFrame: true, scoped: { html: p.preBuiltHtml, scripts: [], scopeId: '' } });
      continue;
    }
    if (framePages === 'passive' && isScriptedPageDocument(p.template)) {
      const code = restoreInlineCardCaptures(stripDocumentFence(p.template), p.captures, escapeHtml);
      const html = buildPassivePanel(code, (seed ?? nonce) + '-' + i);
      resolvedHtmlByIndex.set(i, html);
      built.push({ index: i, pageFrame: true, scoped: { html, scripts: [], scopeId: '' } });
      continue;
    }
    if (framePages === true && seed && isScriptedPageDocument(p.template)) {
      const shellSeed = `${seed}-${i}`;
      // 只认原始静态模板中的固定地址。捕获、宏或后续正则改写不能决定要加载的域名。
      const url = !p.isNested && p.template === p.originalTemplate && extractStandaloneBodyLoadUrl(p.template);
      if (!url) {
        registerInlineCard(
          inlineCardNonce(shellSeed),
          restoreInlineCardCaptures(stripDocumentFence(p.template), p.captures, escapeHtml),
        );
      }
      const frameHtml = url ? buildRemoteResourceHtml(url, shellSeed) : buildInlineCardHtml(shellSeed);
      resolvedHtmlByIndex.set(i, frameHtml);
      built.push({ index: i, pageFrame: true, scoped: { html: frameHtml, scripts: [], scopeId: '' } });
      continue;
    }
    if (p.isPlainTextTemplate) {
      resolvedHtmlByIndex.set(i, escapeHtml(p.plainExpanded));
      continue;
    }
    if (isInlineReplacement(p.template)) {
      const token = `\uE000KDAIINL_${i}_${nonce}\uE001`;
      const cleanInline = restoreCapturesSmart(
        sanitizeVisibleHtml(demoteInlineHandlers(p.template)),
        p.captures,
        escapeHtml,
        true,
      );
      inlineHtmlMap.set(token, cleanInline);
      resolvedHtmlByIndex.set(i, cleanInline);
      source = source.split(p.ph).join(token);
      continue;
    }
    if (p.isNested && !/<(?:script|style)\b/i.test(p.template)) {
      const cleanNested = restoreCapturesSmart(
        injectFontAwesomeFallbackIcons(sanitizeVisibleHtml(demoteInlineHandlers(extractBody(p.template)))),
        p.captures,
        escapeHtml,
        true,
      );
      resolvedHtmlByIndex.set(i, cleanNested);
      continue;
    }
    const scoped = buildScopedScriptHtml(p.template, seed ? `${seed}-${i}` : undefined);
    // 上下文感知还原 <script> 内捕获（保留 JSON/字符串引号并转义 </script），HTML 仍走严格 F-P0-4 转义
    const safeScripts = scoped.scripts.map((code) => restoreScriptCaptures(code, p.captures));
    const finalScopedHtml = restoreCapturesSmart(
      scoped.html,
      p.captures,
      escapeHtml,
      safeScripts.length === 0 && !/<style\b/i.test(p.template),
    );
    resolvedHtmlByIndex.set(i, finalScopedHtml);
    built.push({
      index: i,
      pageFrame: false,
      scoped: { ...scoped, html: finalScopedHtml, scripts: safeScripts },
    });
  }

  const valid = built.filter((b) => b.scoped.html.trim().length > 0);
  const blocks: Array<{ scopeId: string; scripts: string[] }> = valid
    .filter((b) => !b.pageFrame)
    .map((b) => ({ scopeId: b.scoped.scopeId, scripts: b.scoped.scripts }));
  const builtByIndex = new Map(valid.map((b) => [b.index, b.scoped]));
  for (const b of valid) {
    source = source.split(placeholders[b.index].ph).join(`\u0000KDAI_BLOCK_${b.index}\u0000`);
  }
  for (const b of built) {
    if (!builtByIndex.has(b.index)) {
      resolvedHtmlByIndex.set(b.index, '');
      source = source.split(placeholders[b.index].ph).join('');
    }
  }

  const segments = source.split(/(\u0000KDAI_BLOCK_\d+\u0000)/g);
  let html = '';
  for (const seg of segments) {
    const m = /^\u0000KDAI_BLOCK_(\d+)\u0000$/.exec(seg);
    if (m) {
      const scoped = builtByIndex.get(Number(m[1]));
      if (scoped && scoped.html.trim().length > 0) html += scoped.html;
    } else if (seg) {
      let rendered = renderMdSegment(seg, seed);
      for (const [token, inlineHtml] of inlineHtmlMap) {
        if (rendered.includes(token)) rendered = rendered.split(token).join(inlineHtml);
      }
      html += rendered;
    }
  }
  for (let i = 0; i < placeholders.length; i++) {
    const p = placeholders[i];
    if (html.includes(p.ph)) html = html.split(p.ph).join(resolvedHtmlByIndex.get(i) ?? '');
  }
  for (let i = placeholders.length - 1; i >= 0; i--) {
    const p = placeholders[i];
    if (html.includes(p.ph)) html = html.split(p.ph).join(resolvedHtmlByIndex.get(i) ?? '');
  }
  const inlineEntries = [...inlineHtmlMap.entries()];
  for (let i = inlineEntries.length - 1; i >= 0; i--) {
    const [token, inlineHtml] = inlineEntries[i];
    if (html.includes(token)) html = html.split(token).join(inlineHtml);
  }
  return { html: enhanceProseScrollAnchors(html), blocks };
}

function renderMdSegment(seg: string, scopeId?: string): string {
  const s = seg.replace(/\u0000/g, '');
  if (!s.trim()) return '';
  const cleaned = foldFallbackThinkTags(stripHtmlComments(s));
  if (!cleaned.trim()) return '';
  return sanitizeMessageHtml(renderMarkdownWithHtml(cleaned), scopeId);
}

/** 兼容旧调用:清洗脚本 HTML(不含 script,样式作用域化由 buildScopedScriptHtml 负责) */
export function cleanScriptHtml(replaceString: string): string {
  return buildScopedScriptHtml(replaceString).html;
}

/** 角色卡脚本中是否存在把 <StatusPlaceHolderImpl/> 渲染为 HTML 状态栏的脚本 */
export function hasStatusPlaceholderScript(scripts: RegexScript[]): boolean {
  return scripts.some((s) => s.enabled && !!s.replace_string && /StatusPlaceHolderImpl/i.test(s.find_regex));
}

/** 组装消息渲染文本:带状态栏且角色卡存在 HTML 状态栏脚本时,在正文后追加占位符 */
export function buildMessageRenderText(
  text: string,
  statusBarText: string | null | undefined,
  hasStatusScript: boolean,
): string {
  if (statusBarText && hasStatusScript && !/<StatusPlaceHolderImpl/i.test(text)) {
    return `${text}\n<StatusPlaceHolderImpl/>`;
  }
  return text;
}

/** 应用「隐藏类」脚本(replace_string 为空):支持 substitute_regex 宏展开与原始 flags */
export function stripHiddenPlaceholders(
  text: string,
  scripts: RegexScript[],
  depth?: number,
  placement?: number,
  macros?: DisplayMacroCtx,
): string {
  const ctx: DisplayMacroCtx | undefined = macros
    ? (placement !== undefined && macros.placement === undefined ? { ...macros, placement } : macros)
    : (placement !== undefined ? { placement } : undefined);
  let out = text;
  for (const script of scripts) {
    if (!shouldRunDisplayScript(script, depth, ctx)) continue;
    if (script.replace_string && script.replace_string.trim()) continue;
    const re = compileRegexScript(script.find_regex, script.substitute_regex, ctx);
    if (!re) continue;
    out = out.replace(re, '');
  }
  return out;
}
