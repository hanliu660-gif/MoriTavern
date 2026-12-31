// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import * as api from '../api';
import { useChatStore } from '../stores/chat';
import CacheHealthPanel from './CacheHealthPanel.vue';

vi.mock('../api', () => ({
  streamChat: vi.fn(),
  stopChat: vi.fn(),
  getCacheDiagnostics: vi.fn().mockRejectedValue(new Error('窗口数据不可用')),
  getSessionTotalTokens: vi.fn(),
  getGlobalTotalTokens: vi.fn(),
}));

beforeEach(() => {
  setActivePinia(createPinia());
  vi.clearAllMocks();
  vi.mocked(api.getSessionTotalTokens).mockResolvedValue(123_456);
  vi.mocked(api.getGlobalTotalTokens).mockResolvedValue(234_567_891);
});

async function panel(sessionId?: string) {
  useChatStore().currentSessionId = sessionId ?? null;
  const view = mount(CacheHealthPanel, { props: { reader: true, sessionId } });
  await flushPromises();
  return view;
}

it('诊断窗口加载失败仍显示累计，点击本会话与全局用量可独立切换精确值', async () => {
  const view = await panel('s');
  expect(view.get('.usageTotals summary').text()).toContain('累计用量');
  const session = view.get('button[data-total="session"]');
  const global = view.get('button[data-total="global"]');
  expect(session.text()).toContain('12.35万');
  expect(global.text()).toContain('2.35亿');
  await session.trigger('click');
  expect(session.text()).toContain((123_456).toLocaleString());
  expect(global.attributes('aria-pressed')).toBe('false');
  await global.trigger('click');
  expect(global.text()).toContain((234_567_891).toLocaleString());
  expect(session.attributes('aria-pressed')).toBe('true');
  await session.trigger('click');
  expect(session.text()).toContain('12.35万');
  view.unmount();
});

it('全局累计失败时明确提示，点击刷新后恢复，小额不切换精确值', async () => {
  vi.mocked(api.getGlobalTotalTokens).mockRejectedValueOnce(new Error('异常')).mockResolvedValue(9999);
  const view = await panel();
  expect(api.getSessionTotalTokens).not.toHaveBeenCalled();
  expect(view.get('[data-total="session"]').text()).toContain('未选会话');
  const global = view.get('[data-total="global"]');
  expect(global.text()).toContain('读取失败');
  await view.get('button.sv-btn').trigger('click');
  await flushPromises();
  expect(global.text()).toContain((9999).toLocaleString());
  expect(global.attributes('disabled')).toBeDefined();
  view.unmount();
});

it('切换会话时重新统计并丢弃前一会话迟到的窗口结果', async () => {
  let release!: (value: api.CacheDiagnostics) => void;
  vi.mocked(api.getCacheDiagnostics).mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
  const view = await panel('a');
  vi.mocked(api.getSessionTotalTokens).mockResolvedValueOnce(28);
  useChatStore().currentSessionId = 'b';
  await view.setProps({ sessionId: 'b' });
  await flushPromises();
  release({ session_id: 'a' } as api.CacheDiagnostics);
  await flushPromises();
  expect(api.getCacheDiagnostics).toHaveBeenCalledTimes(2);
  expect(view.emitted('loaded')).toBeUndefined();
  expect(view.get('[data-total="session"]').text()).toContain('28');
  view.unmount();
});
