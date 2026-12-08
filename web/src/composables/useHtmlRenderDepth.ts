// 前端 HTML / iframe 渲染深度门控：
// 社区长聊（50~200+ 楼）里若每楼同时挂重型状态栏/iframe，手机端极易发热卡顿甚至 OOM。
// 默认仅对最近 N 楼（3 / 5 / 10，或 0 = 全部）渲染重型 HTML/iframe；超深度旧楼退化为纯文本并支持单楼点击展开。
// 支持 depth_ignore_hidden（对齐 JSR tauritavern_chat_surface）：计数深度时跳过 role==='system' 与隐藏消息。
import { ref, unref, watch, type Ref } from 'vue';
import { isFrontend } from '../renderPanel';
import type { UiMessage } from '../sseReducer';
import type { HtmlRenderDepth } from '../stores/uiPrefs';

export function isHiddenMessage(m: Pick<UiMessage, 'role' | 'extra'> | undefined): boolean {
  if (!m) return false;
  return m.role === 'system' || m.extra?.is_system === true || m.extra?.hidden === true;
}

/** 计算单条消息的有效楼层深度（depth_ignore_hidden=true 时跳过 system/隐藏消息，0 = 最新非隐藏楼） */
export function computeEffectiveDepth(
  messages: readonly Pick<UiMessage, 'role' | 'extra'>[],
  index: number,
  depthIgnoreHidden = true,
): number {
  if (!depthIgnoreHidden) return Math.max(0, messages.length - 1 - index);
  let depth = 0;
  for (let i = messages.length - 1; i > index; i--) {
    if (!isHiddenMessage(messages[i])) depth++;
  }
  return depth;
}

/** 单遍 O(N) 计算全部消息的有效楼层深度数组 */
export function computeEffectiveDepths(
  messages: readonly Pick<UiMessage, 'role' | 'extra'>[],
  depthIgnoreHidden = true,
): number[] {
  const n = messages.length;
  const out = new Array<number>(n);
  let seen = 0;
  for (let i = n - 1; i >= 0; i--) {
    out[i] = depthIgnoreHidden ? seen : n - 1 - i;
    if (depthIgnoreHidden && !isHiddenMessage(messages[i])) seen++;
  }
  return out;
}

export function hasHeavyHtmlCandidate(m: UiMessage, scriptCount: number): boolean {
  if (scriptCount > 0) return true;
  const text = m.content || '';
  if (isFrontend(text) || text.includes('<!DOCTYPE') || text.includes('.load(')) return true;
  if (text.includes('<style') || text.includes('<iframe') || text.includes('```html')) return true;
  return Boolean(m.extra?.status_bar);
}

export interface HtmlRenderDepthOptions {
  /** 计数深度时是否忽略 role==='system' / 隐藏消息（默认 true，对齐 JSR depth_ignore_hidden） */
  depthIgnoreHidden?: boolean | Ref<boolean>;
}

export function useHtmlRenderDepth(
  currentSessionId: Ref<string | null>,
  options: HtmlRenderDepthOptions = {},
) {
  const revealedIds = ref<Set<number>>(new Set());
  const readIgnoreHidden = (override?: boolean): boolean =>
    override ?? (options.depthIgnoreHidden === undefined ? true : Boolean(unref(options.depthIgnoreHidden)));

  watch(currentSessionId, () => {
    if (revealedIds.value.size > 0) {
      revealedIds.value = new Set();
    }
  });

  function reveal(messageId: number): void {
    const next = new Set(revealedIds.value);
    next.add(messageId);
    revealedIds.value = next;
  }

  function depthAt(
    messages: readonly Pick<UiMessage, 'role' | 'extra'>[],
    index: number,
    depthIgnoreHidden?: boolean,
  ): number {
    return computeEffectiveDepth(messages, index, readIgnoreHidden(depthIgnoreHidden));
  }

  function computeDepths(
    messages: readonly Pick<UiMessage, 'role' | 'extra'>[],
    depthIgnoreHidden?: boolean,
  ): number[] {
    return computeEffectiveDepths(messages, readIgnoreHidden(depthIgnoreHidden));
  }

  function isDeferred(
    m: UiMessage,
    depth: number,
    renderHtml: boolean,
    maxDepth: HtmlRenderDepth,
    depthIgnoreHidden?: boolean,
  ): boolean {
    if (!renderHtml || maxDepth <= 0) return false;
    if (m.role !== 'assistant' || m.streaming) return false;
    if (revealedIds.value.has(m.id)) return false;
    if (readIgnoreHidden(depthIgnoreHidden) && isHiddenMessage(m)) return true;
    return depth >= maxDepth;
  }

  function showBar(
    m: UiMessage,
    depth: number,
    renderHtml: boolean,
    maxDepth: HtmlRenderDepth,
    scriptCount: number,
    depthIgnoreHidden?: boolean,
  ): boolean {
    return isDeferred(m, depth, renderHtml, maxDepth, depthIgnoreHidden) && hasHeavyHtmlCandidate(m, scriptCount);
  }

  return {
    revealedIds,
    reveal,
    depthAt,
    computeDepths,
    isDeferred,
    showBar,
  };
}
