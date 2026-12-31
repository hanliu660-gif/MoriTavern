// @vitest-environment happy-dom
// 主题注册表 / 插件 API 的最小契约测试:
//   - 内置主题与插件主题同一注册表,id 唯一、非法定义拒绝;
//   - apply 同步写 data-theme / 令牌 / class 并持久化,切换时清理旧令牌;
//   - 插件 CSS/字体声明注入 <head>,卸载时移除;
//   - 订阅者在注册/切换/卸载时收到快照;
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  DEFAULT_THEME_ID,
  THEME_API_VERSION,
  THEME_STORAGE_KEY,
  createThemeRegistry,
  installThemeApi,
  announceUiReady,
} from './registry';
import { BUILTIN_THEMES, DEFAULT_THEME, DARK_THEME } from './builtin';

interface MemoryStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

function memoryStorage(initial: Record<string, string> = {}): MemoryStorage {
  const map = new Map<string, string>(Object.entries(initial));
  return {
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => void map.set(key, value),
    removeItem: (key) => void map.delete(key),
  };
}

/** 每个用例用独立 detached document,避免污染 jsdom 主文档。 */
function testDoc(): Document {
  return document.implementation.createHTMLDocument('theme-test');
}

afterEach(() => {
  delete window.KedaiUI;
});

describe('主题注册表', () => {
  it('内置主题包含默认纸面与暗黑模式', () => {
    expect(BUILTIN_THEMES.map((t) => t.id)).toEqual([DEFAULT_THEME_ID, 'dark']);
    expect(DEFAULT_THEME.name).toContain('纸面');
    expect(DARK_THEME.name).toBe('暗黑模式');
  });

  it('应用主题:写 data-theme / 令牌 / class 并持久化,切换时清理旧值', async () => {
    const doc = testDoc();
    const root = doc.documentElement;
    const storage = memoryStorage();
    const reg = createThemeRegistry({
      storage,
      root,
      document: doc,
      builtinThemes: [
        { id: 'default', name: '默认' },
        { id: 'theme-a', name: 'A', tokens: { '--x': '1' }, className: 'is-a' },
        { id: 'theme-b', name: 'B', tokens: { '--y': '2' } },
      ],
    });

    await reg.apply('theme-a');
    expect(root.dataset.theme).toBe('theme-a');
    expect(root.style.getPropertyValue('--x')).toBe('1');
    expect(root.classList.contains('is-a')).toBe(true);
    expect(storage.getItem(THEME_STORAGE_KEY)).toBe('theme-a');

    await reg.apply('theme-b');
    expect(root.dataset.theme).toBe('theme-b');
    expect(root.style.getPropertyValue('--x')).toBe('');
    expect(root.style.getPropertyValue('--y')).toBe('2');
    expect(root.classList.contains('is-a')).toBe(false);
    expect(storage.getItem(THEME_STORAGE_KEY)).toBe('theme-b');
  });

  it('拒绝重复 id、非法 id 与非 --* 令牌', () => {
    const reg = createThemeRegistry({
      storage: memoryStorage(),
      document: testDoc(),
      builtinThemes: [{ id: 'default', name: '默认' }],
    });
    expect(reg.register({ id: 'default', name: '重复' })).toBe(false);
    expect(reg.register({ id: 'Bad ID', name: '非法' })).toBe(false);
    expect(reg.register({ id: 'bad-token', name: '坏令牌', tokens: { color: 'red' } })).toBe(false);
  });

  it('插件主题的 CSS/字体声明注入 head,卸载时移除并回退默认', async () => {
    const doc = testDoc();
    const reg = createThemeRegistry({
      storage: memoryStorage(),
      document: doc,
      builtinThemes: [{ id: 'default', name: '默认' }],
    });
    expect(
      reg.register({
        id: 'plugin-theme',
        name: '插件主题',
        className: 'plugin-theme-class',
        css: '[data-theme="plugin-theme"] .x{color:red}',
        fonts: [{ family: 'PluginFont', src: 'url("/plugin.woff2") format("woff2")' }],
      }),
    ).toBe(true);

    expect(doc.querySelector('style[data-kedai-theme-css="plugin-theme"]')).toBeTruthy();
    expect(doc.querySelector('style[data-kedai-theme-fonts="plugin-theme"]')).toBeTruthy();

    await reg.apply('plugin-theme');
    expect(doc.documentElement.dataset.theme).toBe('plugin-theme');
    expect(reg.unregister('plugin-theme')).toBe(true);
    expect(doc.querySelector('style[data-kedai-theme-css="plugin-theme"]')).toBeNull();
    expect(doc.documentElement.dataset.theme).toBe('default');
    expect(reg.getActive()).toBe('default');
    // 内置主题受保护,不能卸载
    expect(reg.unregister('default')).toBe(false);
  });

  it('订阅者在注册/切换时收到快照;init 读取已保存主题', async () => {
    const doc = testDoc();
    const storage = memoryStorage({ [THEME_STORAGE_KEY]: 'theme-b' });
    const reg = createThemeRegistry({
      storage,
      document: doc,
      builtinThemes: [
        { id: 'default', name: '默认' },
        { id: 'theme-b', name: 'B' },
      ],
    });
    const seen: string[] = [];
    const off = reg.subscribe((snap) => seen.push(snap.activeId));
    const pending = reg.init();
    expect(pending).toBeInstanceOf(Promise);
    await pending;
    expect(reg.getActive()).toBe('theme-b');
    expect(seen).toContain('theme-b');
    off();
    await reg.apply('default');
    expect(seen[seen.length - 1]).toBe('theme-b');
  });

  it('载入资源只调用一次,失败不阻断主题应用', async () => {
    const doc = testDoc();
    const load = vi.fn().mockRejectedValue(new Error('asset down'));
    const reg = createThemeRegistry({
      storage: memoryStorage(),
      document: doc,
      builtinThemes: [{ id: 'default', name: '默认' }, { id: 'lazy', name: 'Lazy', load }],
    });
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    await expect(reg.apply('lazy')).resolves.toBe(true);
    await reg.apply('default');
    await reg.apply('lazy');
    expect(load).toHaveBeenCalledTimes(1);
    expect(doc.documentElement.dataset.theme).toBe('lazy');
    warn.mockRestore();
  });

  it('preload 只加载资源不切主题;apply 复用同一 Promise', async () => {
    const doc = testDoc();
    const root = doc.documentElement;
    const storage = memoryStorage();
    const load = vi.fn().mockResolvedValue(undefined);
    const reg = createThemeRegistry({
      storage,
      root,
      document: doc,
      builtinThemes: [{ id: 'default', name: '默认' }, { id: 'lazy', name: 'Lazy', load }],
    });

    await expect(reg.preload('lazy')).resolves.toBe(true);
    expect(load).toHaveBeenCalledTimes(1);
    expect(reg.getActive()).toBe('default');
    expect(root.dataset.theme).toBeUndefined();
    expect(storage.getItem(THEME_STORAGE_KEY)).toBeNull();

    await reg.apply('lazy');
    expect(load).toHaveBeenCalledTimes(1);
    expect(reg.getActive()).toBe('lazy');
    expect(await reg.preload('missing')).toBe(false);
  });

  it('卸载后同名主题使用新资源，仍在加载的旧资源不能占用缓存', async () => {
    const reg = createThemeRegistry({ storage: memoryStorage(), document: testDoc() });
    let finish!: () => void;
    const loading = new Promise<void>((resolve) => { finish = resolve; });
    reg.register({ id: 'lazy', name: '旧版', load: () => loading });
    const first = reg.preload('lazy');
    reg.unregister('lazy');
    const load = vi.fn().mockResolvedValue(undefined);
    reg.register({ id: 'lazy', name: '新版', load });
    const second = reg.apply('lazy');
    finish();
    await Promise.all([first, second, reg.preload('lazy')]);
    expect(load).toHaveBeenCalledOnce();
    expect(reg.getActive()).toBe('lazy');
  });

  it('快速切换只用一份过渡样式，最后一次切换两帧后才移除', async () => {
    const doc = testDoc();
    const reg = createThemeRegistry({ storage: memoryStorage(), document: doc });
    const frames: FrameRequestCallback[] = [];
    const frame = () => frames.splice(0).forEach((run) => run(0));
    vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => frames.push(run));
    try {
      await reg.apply('dark');
      frame();
      await reg.apply('default');
      await reg.apply('dark');
      expect(doc.head.querySelectorAll('[data-kedai-theme-switching]')).toHaveLength(1);
      expect(frames).toHaveLength(1);
      frame();
      expect(doc.documentElement.dataset.themeSwitching).toBe('1');
      frame();
      expect(doc.documentElement.dataset.themeSwitching).toBeUndefined();
      expect(doc.head.querySelector('[data-kedai-theme-switching]')).toBeNull();
      expect(frames).toHaveLength(0);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('window.KedaiUI 插件接口', () => {
  it('暴露版本号/注册/切换/订阅函数,并在挂载后广播 ui-ready', () => {
    const api = installThemeApi();
    expect(api?.version).toBe(THEME_API_VERSION);
    expect(window.KedaiUI).toBe(api);
    expect(typeof window.KedaiUI?.registerTheme).toBe('function');
    expect(typeof window.KedaiUI?.applyTheme).toBe('function');
    expect(typeof window.KedaiUI?.onChange).toBe('function');

    const listener = vi.fn();
    window.addEventListener('kedai:ui-ready', listener);
    announceUiReady();
    expect(listener).toHaveBeenCalledTimes(1);
    window.removeEventListener('kedai:ui-ready', listener);
  });
});
