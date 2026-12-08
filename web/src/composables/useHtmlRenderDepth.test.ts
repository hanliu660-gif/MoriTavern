// @vitest-environment happy-dom
import { ref } from 'vue';
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import {
  computeEffectiveDepth,
  computeEffectiveDepths,
  hasHeavyHtmlCandidate,
  useHtmlRenderDepth,
} from './useHtmlRenderDepth';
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

  it('P1-6 depth_ignore_hidden: 计数深度时跳过 role===system 与隐藏消息,并识别裸 <body> 重型卡片', () => {
    const sid = ref<string | null>('s2');
    const gate = useHtmlRenderDepth(sid);
    const list: UiMessage[] = [
      makeMsg(1, '<body>旧卡</body>'),
      { id: 2, role: 'system', content: '系统旁白', extra: {}, streaming: false },
      makeMsg(3, '隐藏楼层', { is_system: true }),
      makeMsg(4, '近楼助手'),
      { id: 5, role: 'user', content: '最新用户', extra: {}, streaming: false },
    ];

    // 默认 depth_ignore_hidden=true：跳过 idx 1(system) 与 idx 2(is_system)，idx 0 的有效深度为 2（< maxDepth 3，不延迟）
    expect(computeEffectiveDepth(list, 0, true)).toBe(2);
    expect(computeEffectiveDepths(list, true)).toEqual([2, 2, 2, 1, 0]);
    expect(gate.depthAt(list, 0)).toBe(2);
    expect(gate.isDeferred(list[0], gate.depthAt(list, 0), true, 3)).toBe(false);
    // 隐藏助手消息自身在 depth_ignore_hidden=true 时被门控跳过重型渲染
    expect(gate.isDeferred(list[2], gate.depthAt(list, 2), true, 3)).toBe(true);

    // 关闭 depth_ignore_hidden=false：system 与隐藏楼层计入深度，idx 0 深度为 4（>= 3，被延迟）
    expect(computeEffectiveDepth(list, 0, false)).toBe(4);
    expect(computeEffectiveDepths(list, false)).toEqual([4, 3, 2, 1, 0]);
    expect(gate.isDeferred(list[0], gate.depthAt(list, 0, false), true, 3, false)).toBe(true);

    // 裸 <body> 卡片也被识别为重型 HTML 候选
    expect(hasHeavyHtmlCandidate(list[0], 0)).toBe(true);
  });
});
