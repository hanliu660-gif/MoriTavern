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

import * as boot from '../bootReady';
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
  themeReady.promise = new Promise<void>((resolve) => { themeReady.resolve = resolve; });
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
  it('移动端传统开屏至少柔和展示 420ms；等待主题 CSS 与首屏 P0 就绪后再 260ms 平滑收尾', async () => {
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

it('安卓阅读页关闭动效时，数据就绪即可进入，不经过旧开屏和固定淡出', async () => {
  themeReady.resolve();
  const wrapper = mount(SplashScreen,{props:{reader:true,themed:false}});
  const store = useAppStore();
  expect(wrapper.find('.sv-splash').exists()).toBe(false);
  markFirstScreenReady();
  await vi.advanceTimersByTimeAsync(36);
  expect(store.splashDone).toBe(true);
  wrapper.unmount();
});

describe('电脑端直接进入主界面', () => {
  beforeEach(() => {
    document.body.innerHTML = '<style id="kd-boot-style"></style><div id="kd-boot-splash"></div>';
    vi.spyOn(boot, 'notifyNativeFirstFrame').mockImplementation(() => {});
    // 隐藏的 WebView 可能在显示窗口前暂停所有动画帧。
    vi.stubGlobal('requestAnimationFrame', vi.fn(() => 1));
  });
  afterEach(() => { document.body.innerHTML = ''; });

  it('阅读页先等数据、主题和实际输入区，三者齐备后同一轮开放操作', async () => {
    const wrapper = mount(SplashScreen, { props: { desktop: true, waitingForReader: true } });
    expect(wrapper.find('.sv-splash, .reader-opening').exists()).toBe(false);
    expect(document.getElementById('kd-boot-splash')).toBeTruthy();
    markFirstScreenReady();
    themeReady.resolve();
    await flushPromises();
    expect(useAppStore().splashDone).toBe(false);
    await wrapper.setProps({ waitingForReader: false });
    await flushPromises();
    expect(useAppStore().splashDone).toBe(true);
    expect(document.getElementById('kd-boot-splash')).toBeNull();
    expect(document.getElementById('kd-boot-style')).toBeNull();
    expect(boot.notifyNativeFirstFrame).toHaveBeenCalledTimes(1);
    wrapper.unmount();
  });

  it('工作台无需阅读框架或动画帧，主题晚到也不提前揭幕', async () => {
    const wrapper = mount(SplashScreen, { props: { desktop: true } });
    markFirstScreenReady();
    await flushPromises();
    expect(useAppStore().splashDone).toBe(false);
    themeReady.resolve();
    await flushPromises();
    expect(useAppStore().splashDone).toBe(true);
    expect(boot.notifyNativeFirstFrame).toHaveBeenCalledTimes(1);
    wrapper.unmount();
  });

  it('慢启动时先显示静态占位，等数据就绪才允许操作，窗口只通知一次', async () => {
    const wrapper = mount(SplashScreen, { props: { desktop: true } });
    themeReady.resolve();
    await flushPromises();
    expect(boot.notifyNativeFirstFrame).toHaveBeenCalledTimes(1);
    expect(document.getElementById('kd-boot-splash')).toBeTruthy();
    expect(useAppStore().splashDone).toBe(false);
    markFirstScreenReady();
    await flushPromises();
    expect(useAppStore().splashDone).toBe(true);
    expect(boot.notifyNativeFirstFrame).toHaveBeenCalledTimes(1);
    wrapper.unmount();
  });

  it('资源或阅读框架一直未响应也保留原有 2.2 秒兜底', async () => {
    const wrapper = mount(SplashScreen, { props: { desktop: true, waitingForReader: true } });
    await vi.advanceTimersByTimeAsync(2199);
    expect(useAppStore().splashDone).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(useAppStore().splashDone).toBe(true);
    wrapper.unmount();
  });

  it('中途卸载后不误开窗口、不改变下一次启动状态', async () => {
    const wrapper = mount(SplashScreen, { props: { desktop: true } });
    wrapper.unmount();
    themeReady.resolve();
    markFirstScreenReady();
    await vi.advanceTimersByTimeAsync(3000);
    expect(boot.notifyNativeFirstFrame).not.toHaveBeenCalled();
    expect(useAppStore().splashDone).toBe(false);
  });
});
