// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { h, nextTick, ref } from 'vue';
import { computeEffectiveDepth, computeEffectiveDepths } from '../../composables/useHtmlRenderDepth';
import { groupSize, useMessageDepth } from './readerBlocks';
import ReaderRows from './ReaderRows.vue';

afterEach(() => vi.unstubAllGlobals());

function create(count: number) {
  const stream = document.createElement('section');
  const messages = Array.from({ length: count }, (_, i) => ({
    id: i + 1, role: i % 2 ? 'user' as const : 'assistant' as const, content: String(i), extra: {},
  }));
  return mount(ReaderRows, {
    props: { stream, messages, editing: 0, session: 'session', avatar: '', name: '森屿' },
    slots: { default: ({ message }) => h('span', message.content) },
  });
}

it('长历史中跨段的末尾、编辑行和不满一段的余数全部可用', async () => {
  vi.stubGlobal('IntersectionObserver', class {
    observe() {}
    disconnect() {}
    unobserve() {}
  });
  const count = 20 * groupSize + 1;
  const wrapper = create(count);
  try {
    const blocks = wrapper.findAll('.readerBlock');
    expect(blocks).toHaveLength(21);
    expect(blocks[0].element.getAttribute('style')).toContain(String(groupSize / 2 * (72 + 180)));
    expect(blocks[19].findAll('article').length).toBeGreaterThan(0);
    expect(blocks[20].find('article').text()).toBe(String(count - 1));
    await wrapper.setProps({ editing: groupSize + 2 });
    expect(blocks[1].find('article').text()).toBe(String(groupSize + 1));
    await wrapper.setProps({ editing: 0 });
    await nextTick();
    expect(blocks[1].find('article').exists()).toBe(false);
  } finally {
    wrapper.unmount();
  }
});

it('缺少观察器时不让长历史永久停留在空白占位', () => {
  vi.stubGlobal('IntersectionObserver', undefined);
  const count = 17 * groupSize;
  const wrapper = create(count);
  try {
    expect(wrapper.findAll('article')).toHaveLength(count);
    expect(wrapper.findAll('[aria-hidden="true"]')).toHaveLength(0);
  } finally {
    wrapper.unmount();
  }
});

it('互动楼层保留连续助手、隐藏楼和系统楼口径，末两段、边界、首条卡与中间编辑一致', () => {
  const messages = ref(Array.from({ length: groupSize * 5 + 3 }, (_, n) => ({
    role: n % 13 === 8 ? 'system' as const : 'assistant' as const,
    extra: { hidden: n % 7 === 4, is_system: n % 11 === 3 },
  })));
  const compute = vi.fn(computeEffectiveDepths);
  const depth = useMessageDepth(messages, compute);
  const total = messages.value.length;
  const check = (at: number) => expect(depth(at)).toBe(computeEffectiveDepth(messages.value, at));
  [total - 1, total - 2, total - groupSize * 2].forEach(check);
  expect(compute).toHaveBeenCalledOnce();
  expect(compute.mock.calls[0][0]).toHaveLength(groupSize * 2);
  [total - groupSize * 2 - 1, 0, 28, 127].forEach(check);
  expect(compute).toHaveBeenCalledTimes(2);
  messages.value[126].extra.hidden = true;
  [0, 125, 126, total - 2].forEach(check);
  messages.value[total - 2].role = 'system';
  [0, 125, 126, total - 3].forEach(check);
  messages.value = [...messages.value].reverse();
  [0, 5, total - 2].forEach(check);
  messages.value = messages.value.slice(0, 2);
  [0, 1].forEach(check);
});
