// @vitest-environment happy-dom
import { paletteId } from '../theme';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { mountReaderForTest } from './reader/readerHarness.test-helpers';
import { createPinia, setActivePinia } from 'pinia';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

vi.mock('../api/presets', () => ({
  listPresets: vi.fn(async () => ({ presets: [], character_bindings: {} })),
}));

import { useAppStore } from '../store';
import { formatSessionUpdatedAt } from './chat/useChatTopbarController';

async function mountTopbar() {
  setActivePinia(createPinia());
  const store = useAppStore();
  // 在已选角色的酒馆里切换 HTML 时只写合成角色的内存偏好。
  store.currentCharacterId = 'test-character';
  return mountReaderForTest();
}

describe('阅读器顶栏', () => {
  beforeEach(() => {
    paletteId.value = 'dusk';
    memStorage.clear();
  });

  it('插画模式将用量和 HTML 放入更多菜单并保留操作', async () => {
    paletteId.value = 'dusk';
    const { wrapper, store } = await mountTopbar();
    const toggle = vi.spyOn(store, 'toggleRenderHtml');
    expect(wrapper.findAll('.topPills button.pill')).toHaveLength(2);
    expect(wrapper.find('.toolBtn').exists()).toBe(true);
    await wrapper.get('[aria-label="更多会话操作"]').trigger('click');
    expect(wrapper.find('.page-more .tiny').exists()).toBe(true);
    const html = wrapper.get('.page-more [data-entry="html"]');
    expect(html.text()).toContain('HTML');
    await html.trigger('click');
    expect(toggle).toHaveBeenCalledOnce();
    wrapper.unmount();
  });

  it('更多菜单渲染上下文与本轮用量', async () => {
    const { wrapper } = await mountTopbar();
    expect(wrapper.find('#chat header').exists()).toBe(true);
    await wrapper.get('[aria-label="更多会话操作"]').trigger('click');
    const stats = wrapper.get('.page-more .tiny');
    expect(stats.attributes('type')).toBe('button');
    expect(stats.text()).toContain('CTX');
    expect(stats.text()).toContain('本轮');
    wrapper.unmount();
  });

  it('⋯ 菜单可开合,Esc 关闭', async () => {
    const { wrapper } = await mountTopbar();
    await wrapper.find('[aria-label="更多会话操作"]').trigger('click');
    expect(wrapper.find('.page-more').exists()).toBe(true);
    expect(wrapper.find('.page-more').attributes('role')).toBe('dialog');

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await wrapper.vm.$nextTick();
    await vi.waitFor(() => expect(wrapper.find('.page-more').exists()).toBe(false));
    wrapper.unmount();
  });

  it('菜单里的 HTML 开关仍走 store action', async () => {
    const { store, wrapper } = await mountTopbar();
    const spy = vi.spyOn(store, 'toggleRenderHtml');
    await wrapper.find('[aria-label="更多会话操作"]').trigger('click');
    await wrapper.get('.page-more [data-entry="html"]').trigger('click');
    expect(spy).toHaveBeenCalled();
    wrapper.unmount();
  });

  it('更多菜单显示缓存命中指标（未上报显 —），点击一键直达优化面板', async () => {
    const { store, wrapper } = await mountTopbar();
    await wrapper.get('[aria-label="更多会话操作"]').trigger('click');
    const stats = wrapper.get('.page-more .tiny');
    expect(stats.text()).toContain('命中');
    expect(stats.text()).toContain('—');
    expect(store.optimizeOpen).toBe(false);
    await stats.trigger('click');
    expect(store.optimizeOpen).toBe(true);
    wrapper.unmount();
  });

  it('formatSessionUpdatedAt 格式化有效时间并忽略非法日期', () => {
    expect(formatSessionUpdatedAt('not-a-date')).toBe('');
    expect(formatSessionUpdatedAt('2026-12-08T06:15:00Z')).toMatch(/\d{2}\/\d{2}/);
  });
});
