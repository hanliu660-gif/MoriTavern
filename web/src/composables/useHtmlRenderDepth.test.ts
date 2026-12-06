// @vitest-environment happy-dom
import { ref } from 'vue';
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import { hasHeavyHtmlCandidate, useHtmlRenderDepth } from './useHtmlRenderDepth';
import DeferredHtmlBar from '../components/DeferredHtmlBar.vue';
import type { UiMessage } from '../sseReducer';

function makeMsg(id: number, content = '普通剧情正文', extra: Record<string, unknown> = {}): UiMessage {
  return { id, role: 'assistant', content, extra, streaming: false };
}

describe('useHtmlRenderDepth & DeferredHtmlBar', () => {
  it('defers assistant messages beyond maxDepth and reveals individual floors on demand', () => {
    const sid = ref<string | null>('s1');
    const gate = useHtmlRenderDepth(sid);
    const oldMsg = makeMsg(1, '<div>状态</div>');
    const recentMsg = makeMsg(6, '<div>最新状态</div>');

    expect(gate.isDeferred(recentMsg, 0, true, 5)).toBe(false);
    expect(gate.isDeferred(recentMsg, 4, true, 5)).toBe(false);
    expect(gate.isDeferred(oldMsg, 5, true, 5)).toBe(true);
    expect(gate.isDeferred(oldMsg, 5, true, 0)).toBe(false);
    expect(gate.isDeferred(oldMsg, 5, false, 5)).toBe(false);

    // 显式展开某一条旧楼层后立即放行，其余旧楼仍保持延迟
    gate.reveal(1);
    expect(gate.isDeferred(oldMsg, 5, true, 5)).toBe(false);
    expect(gate.isDeferred(makeMsg(2), 6, true, 5)).toBe(true);

    // 普通纯文本且无脚本时不显示折叠条，含 HTML/脚本时显示
    expect(hasHeavyHtmlCandidate(makeMsg(3, '纯文本对话'), 0)).toBe(false);
    expect(hasHeavyHtmlCandidate(makeMsg(3, '纯文本对话'), 2)).toBe(true);
    expect(hasHeavyHtmlCandidate(makeMsg(4, '<html><body>面板</body></html>'), 0)).toBe(true);
  });

  it('DeferredHtmlBar renders depth label and emits reveal on click', async () => {
    const wrapper = mount(DeferredHtmlBar, { props: { depth: 5 } });
    expect(wrapper.text()).toContain('最近 5 楼');
    await wrapper.find('.kd-depth-btn').trigger('click');
    expect(wrapper.emitted('reveal')).toHaveLength(1);
  });
});
