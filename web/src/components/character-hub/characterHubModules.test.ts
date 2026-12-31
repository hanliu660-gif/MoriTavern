// @vitest-environment happy-dom
// characterHubModules.test.ts — Character Hub API、时长追踪与四页签组件基础导入断言
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import * as characterHubApi from '../../api/characterHub';
import { usePlaytimeTracker } from '../../composables/usePlaytimeTracker';
import CharacterOverviewTab from './CharacterOverviewTab.vue';
import CharacterPersonaTab from './CharacterPersonaTab.vue';
import CharacterStatsTab from './CharacterStatsTab.vue';
import CharacterWorldBookTab from './CharacterWorldBookTab.vue';

describe('Character Hub 模块导出与组件定义', () => {
  it('API 与时长追踪 composable 导出完整', () => {
    expect(typeof characterHubApi.getCharacterOverview).toBe('function');
    expect(typeof characterHubApi.recordCharacterPlaytime).toBe('function');
    expect(typeof characterHubApi.duplicateCharacter).toBe('function');
    expect(typeof characterHubApi.downloadCharacterPng).toBe('function');
    expect(typeof usePlaytimeTracker).toBe('function');
  });

  it('四张角色档案页签 SFC 均可正常加载', () => {
    expect(CharacterOverviewTab).toBeTruthy();
    expect(CharacterPersonaTab).toBeTruthy();
    expect(CharacterStatsTab).toBeTruthy();
    expect(CharacterWorldBookTab).toBeTruthy();
  });
});

describe('角色游玩心跳', () => {
  let unmount: (() => void) | undefined;
  const readers: HTMLElement[] = [];

  function requireNode<T>(value: T | null | undefined): T {
    if (value == null) throw new Error('阅读帧测试节点尚未挂载');
    return value;
  }

  function addReader() {
    const host = document.createElement('div');
    host.className = 'sv-frame-col reader-mode';
    host.innerHTML = '<div class="sv-body"><div class="reader-surface"><iframe class="mori-volume" srcdoc="<main id=stage></main>"></iframe></div></div>';
    document.body.append(host);
    readers.push(host);
    const frame = requireNode(host.querySelector('iframe'));
    const doc = requireNode(frame.contentDocument);
    return { host, frame, doc, stage: requireNode(doc.getElementById('stage')) };
  }

  function start(visible = true) {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    const visibility = vi.spyOn(document, 'visibilityState', 'get');
    visibility.mockReturnValue(visible ? 'visible' : 'hidden');
    const record = vi.spyOn(characterHubApi, 'recordCharacterPlaytime').mockResolvedValue(null);
    setActivePinia(createPinia());
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    let detachReaderActivity!: () => void;
    const wrapper = mount({
      setup() {
        detachReaderActivity = usePlaytimeTracker();
        return () => null;
      },
    });
    unmount = () => wrapper.unmount();
    return { store, record, visibility, detachReaderActivity };
  }

  afterEach(() => {
    unmount?.();
    unmount = undefined;
    vi.restoreAllMocks();
    for (const host of readers.splice(0)) host.remove();
    vi.useRealTimers();
  });

  it('已有阅读页可由滚轮、轻触和键盘恢复计时，重复加载不会重复绑定', () => {
    const { frame, doc, stage } = addReader();
    const add = vi.spyOn(doc, 'addEventListener');
    const { record } = start();
    expect(add.mock.calls.filter(([name]) => name === 'wheel')).toHaveLength(1);
    frame.dispatchEvent(new Event('load'));
    frame.dispatchEvent(new Event('load'));
    expect(add.mock.calls.filter(([name]) => name === 'wheel')).toHaveLength(1);
    for (const event of ['wheel', 'pointerdown', 'touchstart', 'keydown']) {
      vi.advanceTimersByTime(200_000);
      expect(vi.getTimerCount()).toBe(0);
      stage.addEventListener(event, (e) => e.stopPropagation(), { once: true });
      stage.dispatchEvent(new Event(event, { bubbles: true }));
      expect(vi.getTimerCount()).toBe(1);
    }
    expect(record).toHaveBeenCalledTimes(12);
    unmount?.();
    unmount = undefined;
    frame.dispatchEvent(new Event('load'));
    stage.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(0);
  });

  it('延迟创建、导航及退出阅读页后，旧文档都不能唤醒计时', () => {
    const { detachReaderActivity } = start();
    const { frame, doc, stage } = addReader();
    frame.dispatchEvent(new Event('load'));
    vi.advanceTimersByTime(200_000);
    stage.dispatchEvent(new Event('touchstart'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(200_000);
    requireNode(doc.defaultView).dispatchEvent(new Event('pagehide'));
    stage.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(0);
    frame.srcdoc = '<main id="stage">下一页</main>';
    frame.dispatchEvent(new Event('load'));
    const next = requireNode(frame.contentDocument?.getElementById('stage'));
    next.dispatchEvent(new Event('keydown'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(200_000);
    // 替换整个帧时不保证收到旧页面的 pagehide，新帧 load 必须同步解绑旧文档。
    const removed = vi.spyOn(next.ownerDocument, 'removeEventListener');
    const replacement = frame.cloneNode() as HTMLIFrameElement;
    frame.replaceWith(replacement);
    replacement.dispatchEvent(new Event('load'));
    expect(removed.mock.calls.filter(([name]) => name === 'wheel')).toHaveLength(1);
    const current = requireNode(replacement.contentDocument?.getElementById('stage'));
    current.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(200_000);
    detachReaderActivity();
    detachReaderActivity();
    current.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(0);
    window.dispatchEvent(new Event('pointerdown'));
    expect(vi.getTimerCount()).toBe(1);
  });

  it('后台、未选角色时不访问帧，恢复及换会话后仅当前阅读页可继续计时', async () => {
    const { store, visibility, record } = start(false);
    const { frame, stage } = addReader();
    const read = vi.spyOn(frame, 'contentDocument', 'get');
    frame.dispatchEvent(new Event('load'));
    store.currentCharacterId = null;
    await nextTick();
    visibility.mockReturnValue('visible');
    document.dispatchEvent(new Event('visibilitychange'));
    frame.dispatchEvent(new Event('load'));
    expect(read).not.toHaveBeenCalled();
    store.currentCharacterId = 'c2';
    await nextTick();
    vi.advanceTimersByTime(20_000);
    store.currentSessionId = 's2';
    await nextTick();
    expect(record).toHaveBeenCalledExactlyOnceWith('c2', { session_id: 's1', delta_seconds: 20 }, { keepalive: false });
    vi.advanceTimersByTime(200_000);
    stage.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(10_000);
    visibility.mockReturnValue('hidden');
    document.dispatchEvent(new Event('visibilitychange'));
    stage.dispatchEvent(new Event('touchstart'));
    expect(vi.getTimerCount()).toBe(0);
    expect(record).toHaveBeenLastCalledWith('c2', { session_id: 's2', delta_seconds: 10 }, { keepalive: true });
  });

  it('只读取主阅读页的同源文档，不访问外部资源帧、沙箱或内嵌卡片', () => {
    const { frame, stage } = addReader();
    const card = document.createElement('section');
    card.innerHTML = '<iframe class="mori-volume" srcdoc="<main></main>"></iframe>';
    const external = document.createElement('iframe');
    external.className = 'mori-volume';
    external.src = 'about:blank';
    const sandbox = frame.cloneNode() as HTMLIFrameElement;
    sandbox.setAttribute('sandbox', '');
    requireNode(frame.parentElement).prepend(card, external, sandbox);
    const other = [card.querySelector('iframe')!, external, sandbox];
    const reads = other.map((el) => vi.spyOn(el, 'contentDocument', 'get'));
    start();
    for (const el of other) el.dispatchEvent(new Event('load'));
    for (const read of reads) expect(read).not.toHaveBeenCalled();
    vi.advanceTimersByTime(200_000);
    stage.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(1);
  });

  it('后台和页面离开时停止唤醒，重复恢复只开启一份计时', () => {
    const { visibility, record } = start(false);
    expect(vi.getTimerCount()).toBe(0);
    visibility.mockReturnValue('visible');
    document.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event('pageshow'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(20_000);
    visibility.mockReturnValue('hidden');
    document.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event('pagehide'));
    expect(vi.getTimerCount()).toBe(0);
    expect(record).toHaveBeenCalledExactlyOnceWith('c1', { session_id: 's1', delta_seconds: 20 }, { keepalive: true });
    vi.advanceTimersByTime(60_000);
    visibility.mockReturnValue('visible');
    window.dispatchEvent(new Event('pageshow'));
    document.dispatchEvent(new Event('visibilitychange'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(10_000);
    window.dispatchEvent(new Event('pagehide'));
    expect(vi.getTimerCount()).toBe(0);
    expect(record).toHaveBeenLastCalledWith('c1', { session_id: 's1', delta_seconds: 10 }, { keepalive: true });
    unmount?.();
    unmount = undefined;
    window.dispatchEvent(new Event('pageshow'));
    expect(vi.getTimerCount()).toBe(0);
  });

  it('同角色切会话分开上报，未选角色时暂停，离开页面后恢复仍不计时', async () => {
    const { store, record } = start();
    vi.advanceTimersByTime(20_000);
    store.currentSessionId = 's2';
    await nextTick();
    expect(record).toHaveBeenCalledExactlyOnceWith('c1', { session_id: 's1', delta_seconds: 20 }, { keepalive: false });
    vi.advanceTimersByTime(10_000);
    store.currentCharacterId = null;
    await nextTick();
    expect(record).toHaveBeenLastCalledWith('c1', { session_id: 's2', delta_seconds: 10 }, { keepalive: false });
    expect(vi.getTimerCount()).toBe(0);
    window.dispatchEvent(new Event('pagehide'));
    window.dispatchEvent(new Event('pageshow'));
    await nextTick();
    expect(vi.getTimerCount()).toBe(0);
    store.currentCharacterId = 'c2';
    await nextTick();
    expect(vi.getTimerCount()).toBe(1);
  });

  it('超过三分钟无交互后停止心跳，交互或流式回复均可恢复', async () => {
    const { store, record } = start();
    vi.advanceTimersByTime(200_000);
    expect(record).toHaveBeenCalledTimes(3);
    expect(vi.getTimerCount()).toBe(0);
    window.dispatchEvent(new Event('wheel'));
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(200_000);
    expect(vi.getTimerCount()).toBe(0);
    store.generating = true;
    await nextTick();
    expect(vi.getTimerCount()).toBe(1);
  });
});
