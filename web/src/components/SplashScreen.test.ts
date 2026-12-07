// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';

// 主题资源 Promise 由用例控制:验证 splash 不会在主题 CSS 与首屏数据就绪前揭幕。
const themeReady = vi.hoisted(() => {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => { resolve = r; });
  return { promise, resolve };
});
vi.mock('../theme/registry', () => ({
  whenThemeReady: () => themeReady.promise,
}));

import SplashScreen from './SplashScreen.vue';
import { useAppStore } from '../store';
import { __resetFirstScreenReadyForTest, markFirstScreenReady } from '../bootReady';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

beforeEach(() => {
  vi.useFakeTimers();
  memStorage.clear();
  __resetFirstScreenReadyForTest();
  setActivePinia(createPinia());
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('SplashScreen 首屏就绪揭幕规范', () => {
  it('至少柔和展示 420ms；等待主题 CSS 与首屏 P0 就绪后再 260ms 平滑收尾', async () => {
    const wrapper = mount(SplashScreen);
    const store = useAppStore();

    await vi.advanceTimersByTimeAsync(419);
    expect(wrapper.find('.sv-splash').classes()).not.toContain('fade-out');
    expect(store.splashDone).toBe(false);

    // 最短展示时间到了,但主题 CSS 与首屏 P0 还没就绪:仍不能抢先揭幕
    await vi.advanceTimersByTimeAsync(1);
    await flushPromises();
    expect(wrapper.find('.sv-splash').classes()).not.toContain('fade-out');
    expect(store.splashDone).toBe(false);

    // 仅主题 CSS 就绪、首屏 P0 还没落地:继续稳住开屏
    themeReady.resolve();
    await flushPromises();
    expect(wrapper.find('.sv-splash').classes()).not.toContain('fade-out');

    // 首屏 P0 数据落地后立刻开始平滑淡出，260ms 后完成揭幕
    markFirstScreenReady();
    await flushPromises();
    expect(wrapper.find('.sv-splash').classes()).toContain('fade-out');
    expect(store.splashDone).toBe(false);

    await vi.advanceTimersByTimeAsync(260);
    expect(store.splashDone).toBe(true);
    wrapper.unmount();
  });
});
