// ChatMessageItem 纯消息元信息解析与 HTML/渲染面板/EJS 槽位渲染辅助（自 ChatMessageItem.vue 拆分）。
import type { RegexScript } from '../api';
import {
  buildInlineCardHtml,
  escapeAttr as escapeHtmlAttr,
  inlineCardNonce,
  isScriptedPageDocument,
  registerInlineCard,
  stripDocumentFence,
} from '../inlineCardRegistry';
import {
  renderMarkdown,
  renderMarkdownWithHtml,
  renderUserMarkdown,
  stripHtmlComments,
} from '../markdown';
import {
  buildRemoteResourceHtml,
  compileRegexScript,
  expandDisplayMacros,
  expandReplaceRefs,
  extractBodyLoadUrl,
  renderScopedScripts,
  sanitizeMessageHtml,
  scriptAppliesAtDepth,
  scriptAppliesAtPlacement,
  stableFrameNonce,
  stripHiddenPlaceholders,
  type DisplayMacroCtx,
} from '../render';
import {
  getCachedPanelHeight,
  isFrontend,
  replaceFrontendPreBlocks,
} from '../renderPanel';
import type { UiMessage } from '../sseReducer';
import { foldFallbackThinkTags, formatFencedYamlCards } from '../utils/htmlCompat';
import { applyHostMacroLikes } from '../utils/tavernMacroLike';
import type { RenderTemplateEntry } from '../utils/renderTemplates';

/** 消息显示文本:优先服务端宏展开后的 content_display,缺省回退原文 */
export function displayText(m: { content: string; content_display?: string }): string {
  return m.content_display ?? m.content;
}

/** 用户消息附带的图像引用(extra.image_refs = [{id,name,mime}]) */
export function messageImages(m: UiMessage): Array<{ id: string; name: string }> {
  const refs = m.extra?.image_refs;
  if (!Array.isArray(refs)) return [];
  const out: Array<{ id: string; name: string }> = [];
  for (const r of refs) {
    if (typeof r === 'object' && r !== null) {
      const obj = r as Record<string, unknown>;
      if (typeof obj.id === 'string' && obj.id) {
        out.push({ id: obj.id, name: typeof obj.name === 'string' ? obj.name : '' });
      }
    }
  }
  return out;
}

/** 消息状态栏文本(两步生成落库 extra.status_bar;无则 null) */
export function statusBar(m: { extra?: Record<string, unknown> }): string | null {
  const bar = m.extra?.status_bar;
  return typeof bar === 'string' && bar.trim() ? bar : null;
}

/** 该消息是否被 max_tokens 截断 */
export function truncated(m: { extra?: Record<string, unknown> }): boolean {
  return m.extra?.truncated === true;
}

/** 该消息是否为中断保留的部分产出 */
export function interrupted(m: { extra?: Record<string, unknown> }): boolean {
  return m.extra?.interrupted === true;
}

/** 当前 swipe 版本序号(1-based;无多版本返回 0) */
export function swipePosition(m: { extra?: Record<string, unknown> }): number {
  const idx = m.extra?.swipe_id;
  return typeof idx === 'number' && Number.isInteger(idx) ? idx + 1 : 0;
}

/** swipe 版本总数(无多版本返回 0) */
export function swipeTotal(m: { extra?: Record<string, unknown> }): number {
  const arr = m.extra?.swipes;
  return Array.isArray(arr) ? arr.length : 0;
}

export const escapeAttr = escapeHtmlAttr;

/** 消息渲染面板占位 HTML(TH-render 等价物；支持历史高度零跳动预填) */
export function buildRenderPanelHtml(code: string, seed: string): string {
  const id = `sv-rp-${seed}`;
  const escCode = escapeAttr(code);
  const nonce = stableFrameNonce(`panel${seed}`);
  const cachedH = getCachedPanelHeight(nonce);
  const phAttr = cachedH ? ` data-kd-placeholder-height="${cachedH}"` : '';
  const frameStyle = cachedH ? ` style="height:${cachedH}px"` : '';
  return (
    `<div class="TH-render sv-render-panel" id="${escapeAttr(id)}" data-kd-render-panel="1"${phAttr} data-kd-render-nonce="${escapeAttr(nonce)}" data-kd-render-code="${escCode}">` +
    `<div class="sv-render-panel-head">` +
    `<span class="sv-render-panel-title">渲染面板</span>` +
    `<button type="button" class="sv-render-panel-toggle" title="折叠回代码块">收起 ▾</button>` +
    `</div>` +
    `<iframe class="sv-render-panel-frame" data-kd-render-frame="1"${frameStyle} sandbox="allow-scripts" ` +
    `referrerpolicy="no-referrer" src="/render-frame.html#${escapeAttr(nonce)}" title="渲染面板"></iframe>` +
    `<div class="sv-render-panel-note">面板 HTML 由消息正文代码块渲染,已隔离加载(无网络、无宿主访问)。</div>` +
    `</div>`
  );
}

/** 纯文本展示(system 消息) */
export function messagePlain(content: string): string {
  return content || ' ';
}

/** 判定整条消息是否仅包含单份整页文档（无交错叙事正文或多代码块） */
function isStandaloneDocumentMessage(text: string): boolean {
  const trimmed = text.trim();
  if (!trimmed) return false;
  if (!trimmed.includes('```')) {
    return trimmed.startsWith('<') && isFrontend(trimmed);
  }
  const fences = trimmed.match(/```[^\r\n]*\r?\n[\s\S]*?```/g);
  if (!fences || fences.length !== 1) return false;
  return trimmed.replace(fences[0], '').replace(/=+/g, '').trim().length === 0;
}

export interface AssistantRenderInput {
  m: UiMessage;
  text: string;
  scopeId: string;
  depth: number;
  scripts: RegexScript[];
  renderHtml: boolean;
  scriptAuthorized?: boolean;
  deferHeavyHtml?: boolean;
  charName: string;
  userName: string;
}

/** 助手消息实际 HTML 渲染（缓存未命中时执行；支持多 `<pre>` 前端面板与正文交错渲染） */
export function renderAssistantMessageHtml(input: AssistantRenderInput): string {
  const { m, text, scopeId, depth, scripts, renderHtml, scriptAuthorized, deferHeavyHtml, charName, userName } = input;
  const standalone = isStandaloneDocumentMessage(text);
  if (!deferHeavyHtml) {
    const resourceUrl = extractBodyLoadUrl(text);
    if (resourceUrl) return buildRemoteResourceHtml(resourceUrl, scopeId);
    if (renderHtml && scriptAuthorized && standalone && isScriptedPageDocument(text)) {
      const shellSeed = `msg-direct-${scopeId}`;
      registerInlineCard(inlineCardNonce(shellSeed), stripDocumentFence(text));
      return buildInlineCardHtml(shellSeed);
    }
    if (!text.includes('```') && standalone) return buildRenderPanelHtml(text, scopeId);
  }
  const placement = m.role === 'user' ? 1 : 2;
  const macros: DisplayMacroCtx = { charName, userName, placement };
  const clean = formatFencedYamlCards(
    stripHtmlComments(
      applyHostMacroLikes(
        stripHiddenPlaceholders(text, scripts, depth, placement, macros),
        { role: m.role === 'user' ? 'user' : 'assistant' },
      ),
    ),
  );
  const attachPanels = (rendered: string): string =>
    deferHeavyHtml
      ? rendered
      : replaceFrontendPreBlocks(rendered, (code, idx) => buildRenderPanelHtml(code, `${scopeId}-p${idx}`));

  if (renderHtml && !deferHeavyHtml) {
    if (scripts.length > 0) {
      const scoped = renderScopedScripts(
        text,
        scripts,
        `msg-${m.id}`,
        depth,
        macros,
        Boolean(scriptAuthorized),
      );
      if (scoped) return attachPanels(scoped.html);
    }
    const subset = sanitizeMessageHtml(
      renderMarkdownWithHtml(foldFallbackThinkTags(clean)),
      scopeId,
    );
    if (subset.trim()) return attachPanels(subset);
  }
  const md = renderMarkdown(clean);
  if (!md.trim() && text.trim()) {
    return '<p class="sv-note">（此消息仅包含状态栏占位符或系统注释，开启 HTML 渲染可查看完整界面）</p>';
  }
  return attachPanels(md);
}

const HTML_TAG_RE = /<[a-zA-Z!/]/;

/** 筛选适用于指定 placement 与 depth 的展示层正则脚本（跳过禁用与 prompt_only 专属脚本） */
function filterDisplayScripts(
  scripts: RegexScript[],
  depth: number,
  placement: number,
  requireExplicitPlacement = false,
): RegexScript[] {
  return scripts.filter((s) => {
    if (!s.enabled) return false;
    if (s.prompt_only === true && !s.markdown_only) return false;
    if (!scriptAppliesAtDepth(s, depth)) return false;
    if (requireExplicitPlacement && !Array.isArray(s.placement)) return false;
    return scriptAppliesAtPlacement(s, placement);
  });
}

/**
 * 纯文本层展示正则替换（用于 placement=1 用户消息与 placement=6 推理内容）：
 * 按单遍顺序执行、尊重原始正则 flags 与 run_on_edit 过滤。
 */
export function applyDisplayRegexText(
  text: string,
  scripts: RegexScript[],
  depth: number,
  macros: DisplayMacroCtx,
  allowHtmlReplacements = false,
): { text: string; matched: boolean } {
  let out = text;
  let matched = false;
  for (const script of scripts) {
    if (!script.enabled) continue;
    if (script.prompt_only === true && !script.markdown_only) continue;
    if (macros.isEdit && !(script.run_on_edit ?? script.runOnEdit)) continue;
    if (!scriptAppliesAtDepth(script, depth)) continue;
    if (!scriptAppliesAtPlacement(script, macros.placement)) continue;
    const isHide = !script.replace_string || !script.replace_string.trim();
    if (!isHide && !allowHtmlReplacements && HTML_TAG_RE.test(script.replace_string)) {
      continue;
    }
    const re = compileRegexScript(script.find_regex, script.substitute_regex, macros);
    if (!re) continue;
    let scriptHit = false;
    out = out.replace(re, (...args: unknown[]) => {
      scriptHit = true;
      if (isHide) return '';
      const expanded = expandReplaceRefs(script.replace_string, args, script.trim_strings, macros);
      return expandDisplayMacros(expanded, macros);
    });
    if (scriptHit) matched = true;
  }
  return { text: out, matched };
}

export interface UserRenderInput {
  m: UiMessage;
  text: string;
  depth: number;
  scripts: RegexScript[];
  renderHtml: boolean;
  scriptAuthorized?: boolean;
  deferHeavyHtml?: boolean;
  charName: string;
  userName: string;
}

/** 用户消息渲染（placement=1 展示正则 + renderUserMarkdown；HTML 开启且命中 HTML 正则时走安全 scoped 渲染） */
export function renderUserMessageHtml(input: UserRenderInput): string {
  const { m, text, depth, scripts, renderHtml, scriptAuthorized, deferHeavyHtml, charName, userName } = input;
  const macroText = applyHostMacroLikes(text, { role: 'user' });
  if (!scripts || scripts.length === 0) return renderUserMarkdown(macroText);
  const applicable = filterDisplayScripts(scripts, depth, 1, false);
  if (applicable.length === 0) return renderUserMarkdown(macroText);

  const macros: DisplayMacroCtx = { charName, userName, placement: 1 };
  const hasHtmlScript = applicable.some((s) => !!s.replace_string && HTML_TAG_RE.test(s.replace_string));
  if (renderHtml && !deferHeavyHtml && hasHtmlScript) {
    const scoped = renderScopedScripts(
      text,
      applicable,
      `msg-${m.id}`,
      depth,
      macros,
      Boolean(scriptAuthorized),
    );
    if (scoped) return scoped.html;
  }
  const transformed = applyDisplayRegexText(text, applicable, depth, macros, false);
  return renderUserMarkdown(transformed.text);
}

export interface ReasoningRenderInput {
  text: string;
  scopeId: string;
  depth: number;
  scripts: RegexScript[];
  renderHtml: boolean;
  charName: string;
  userName: string;
}

export interface ReasoningDisplayResult {
  text: string;
  html: string | null;
}

/** 推理/思考过程渲染（ST placement=6 REASONING 展示正则；无命中保持纯文本 <pre>） */
export function renderReasoningDisplay(input: ReasoningRenderInput): ReasoningDisplayResult {
  const { text, scopeId, depth, scripts, renderHtml, charName, userName } = input;
  if (!text || !scripts || scripts.length === 0) return { text, html: null };
  const applicable = filterDisplayScripts(scripts, depth, 6, true);
  if (applicable.length === 0) return { text, html: null };

  const macros: DisplayMacroCtx = { charName, userName, placement: 6 };
  const plain = applyDisplayRegexText(text, applicable, depth, macros, false);
  const hasHtmlScript = applicable.some((s) => !!s.replace_string && HTML_TAG_RE.test(s.replace_string));
  if (renderHtml && hasHtmlScript) {
    const scoped = renderScopedScripts(text, applicable, `think-${scopeId}`, depth, macros, false);
    if (scoped && scoped.html.trim()) {
      return { text: plain.text.trim() ? plain.text : text, html: scoped.html };
    }
  }
  return { text: plain.text, html: null };
}

export interface RenderSlotInput {
  m: UiMessage;
  entries: RenderTemplateEntry[] | undefined;
  slot: 'before' | 'after';
  renderHtml: boolean;
  scriptAuthorized?: boolean;
  deferHeavyHtml?: boolean;
  depth?: number;
  mvuRev?: number;
}

/** [RENDER:BEFORE]/[RENDER:AFTER] 展示层 EJS 模板槽位渲染 */
export function buildRenderSlotHtml(input: RenderSlotInput): string {
  const { m, entries, slot, renderHtml, scriptAuthorized, deferHeavyHtml, mvuRev } = input;
  if (!entries || entries.length === 0) return '';
  if (m.role !== 'assistant' || m.streaming) return '';
  if (!renderHtml || !scriptAuthorized || deferHeavyHtml) return '';
  const depth = input.depth ?? 0;
  const isLast = depth === 0;
  const floorMvu = !isLast
    ? ((m.extra?.mvu as { stat_data?: Record<string, unknown>; display_data?: Record<string, unknown> } | undefined) ?? null)
    : null;
  const revSuffix = isLast ? `-r${mvuRev ?? 0}` : '';
  return entries
    .map((tpl) => {
      const seed = `rt-${slot}-${m.id}-${String(tpl.id)}${revSuffix}`;
      const nonce = inlineCardNonce(seed);
      registerInlineCard(nonce, tpl.content, {
        isEjsTemplate: true,
        messageMvu: floorMvu,
        messageContent: m.content,
        isLast,
      });
      return buildInlineCardHtml(seed, tpl.title);
    })
    .join('');
}
