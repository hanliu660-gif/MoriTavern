// 前端 HTML / iframe 渲染深度门控：
// 社区长聊（50~200+ 楼）里若每楼同时挂重型状态栏/iframe，手机端极易发热卡顿甚至 OOM。
// 默认仅对最近 N 楼（3 / 5 / 10，或 0 = 全部）渲染重型 HTML/iframe；超深度旧楼退化为纯文本并支持单楼点击展开。
import { ref, watch, type Ref } from 'vue';
import type { UiMessage } from '../sseReducer';
import type { HtmlRenderDepth } from '../stores/uiPrefs';

export function hasHeavyHtmlCandidate(m: UiMessage, scriptCount: number): boolean {
  if (scriptCount > 0) return true;
  const text = m.content || '';
  if (text.includes('<html') || text.includes('<!DOCTYPE') || text.includes('.load(')) return true;
  if (text.includes('<style') || text.includes('<iframe') || text.includes('```html')) return true;
  return Boolean(m.extra?.status_bar);
}

export function useHtmlRenderDepth(currentSessionId: Ref<string | null>) {
  const revealedIds = ref<Set<number>>(new Set());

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

  function isDeferred(
    m: UiMessage,
    depth: number,
    renderHtml: boolean,
    maxDepth: HtmlRenderDepth,
  ): boolean {
    if (!renderHtml || maxDepth <= 0) return false;
    if (m.role !== 'assistant' || m.streaming) return false;
    if (depth < maxDepth) return false;
    return !revealedIds.value.has(m.id);
  }

  function showBar(
    m: UiMessage,
    depth: number,
    renderHtml: boolean,
    maxDepth: HtmlRenderDepth,
    scriptCount: number,
  ): boolean {
    return isDeferred(m, depth, renderHtml, maxDepth) && hasHeavyHtmlCandidate(m, scriptCount);
  }

  return {
    revealedIds,
    reveal,
    isDeferred,
    showBar,
  };
}
