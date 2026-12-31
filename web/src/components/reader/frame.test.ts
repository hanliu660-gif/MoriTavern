// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { safeModeActive } from '../../composables/useSafeMode';
import { observeDraftWidth, observeSafeArea, shell } from './frame';

// Vitest 默认不处理 CSS。用同一套源码验证嵌入位置，产物样式另由浏览器烟测检查。
const readSheet = vi.hoisted(() => async (file: string) => {
  const { readFileSync } = await import('node:fs');
  const { URL } = await import('node:url');
  return { default: readFileSync(new URL(file, import.meta.url), 'utf8') };
});
vi.mock('./original/style.css?inline', () => readSheet('./original/style.css'));
vi.mock('./original/themes.css?inline', () => readSheet('./original/themes.css'));
vi.mock('./original/trial.css?inline', () => readSheet('./original/trial.css'));
vi.mock('./reader.css?inline', () => readSheet('./reader.css'));
vi.mock('./motion.css?inline', () => readSheet('./motion.css'));
vi.mock('./pageTurn.css?inline', () => readSheet('./pageTurn.css'));

function setup() {
  let deliver!: (entries: Partial<ResizeObserverEntry>[]) => void;
  const disconnect = vi.fn();
  const observe = vi.fn();
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: typeof deliver) { deliver = callback; }
    observe = observe;
    disconnect = disconnect;
  });
  const frames = new Map<number, FrameRequestCallback>();
  let id = 0;
  vi.stubGlobal('requestAnimationFrame', (fn: FrameRequestCallback) => {
    frames.set(++id, fn);
    return id;
  });
  vi.stubGlobal('cancelAnimationFrame', (n: number) => frames.delete(n));
  const draft = document.body.appendChild(document.createElement('textarea'));
  const fit = vi.fn();
  const dispose = observeDraftWidth(draft, fit);
  expect(observe).toHaveBeenCalledWith(draft, { box: 'border-box' });
  const notify = (inlineSize: number, blockSize: number) =>
    deliver([{ target: draft, borderBoxSize: [{ inlineSize, blockSize }] }]);
  const paint = () => {
    const batch = [...frames.values()];
    frames.clear();
    for (const callback of batch) callback(0);
  };
  return { draft, fit, frames, paint, notify, disconnect, dispose };
}

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

describe('阅读页输入框宽度监听', () => {
  it('同帧多次换宽只在下一帧排版一次，回报新高度时不再排版', () => {
    const { notify, fit, frames, paint, dispose } = setup();
    notify(800, 28);
    notify(350, 28);
    notify(350.5, 28);
    expect(fit).not.toHaveBeenCalled();
    expect(frames.size).toBe(1);
    paint();
    expect(fit).toHaveBeenCalledTimes(1);
    notify(350.5, 88);
    expect(frames.size).toBe(0);
    notify(351, 88);
    paint();
    expect(fit).toHaveBeenCalledTimes(2);
    dispose();
  });

  it('切换输入框或离开阅读页时取消待执行的排版', () => {
    const { notify, disconnect, dispose, frames, paint, fit } = setup();
    notify(340, 28);
    dispose();
    expect(disconnect).toHaveBeenCalledOnce();
    expect(frames.size).toBe(0);
    paint();
    expect(fit).not.toHaveBeenCalled();
  });

  it('尺寸回报与绘制之间移除的输入框不再写入', () => {
    const { draft, notify, paint, fit, dispose } = setup();
    notify(320, 28);
    draft.remove();
    paint();
    expect(fit).not.toHaveBeenCalled();
    dispose();
  });
});

it('阅读页首次绘制、旋转和键盘收放同步四边，卸载后停止同步', async () => {
  const host = document.body.appendChild(document.createElement('div'));
  const page = document.createElement('div');
  const inset = (side: string) => page.style.getPropertyValue('--safe-' + side);
  const flush = () => new Promise(resolve => setTimeout(resolve, 10));
  host.style.cssText = '--safe-top:48px; --safe-bottom:20px; --safe-left:0px; --safe-right:0px';
  const stop = observeSafeArea(host, page);
  expect([inset('top'), inset('bottom')]).toEqual(['48px', '20px']);
  host.style.cssText = '--safe-top:0px; --safe-bottom:0px; --safe-left:48px; --safe-right:24px';
  await flush();
  expect(['top','bottom','left','right'].map(inset)).toEqual(['0px','0px','48px','24px']);
  host.style.setProperty('--safe-bottom', '20px');
  await flush();
  expect(inset('bottom')).toBe('20px');
  stop();
  host.style.setProperty('--safe-top', '48px');
  await flush();
  expect(inset('top')).toBe('0px');
});

it('提示栏已经避开系统顶栏，页面内只保留其余三边，退出安全模式后还原', async () => {
  const host = document.body.appendChild(document.createElement('div'));
  const page = document.createElement('div');
  host.style.cssText = '--safe-top:32px; --safe-bottom:20px; --safe-left:8px; --safe-right:4px';
  safeModeActive.value = true;
  const stop = observeSafeArea(host,page);
  const edges = () => ['top','bottom','left','right'].map(side => page.style.getPropertyValue('--safe-' + side));
  try {
    expect(edges()).toEqual(['0px','20px','8px','4px']);
    safeModeActive.value = false;
    await Promise.resolve();
    expect(edges()).toEqual(['32px','20px','8px','4px']);
    safeModeActive.value = true;
    await Promise.resolve();
    expect(edges()[0]).toBe('0px');
  } finally {
    stop();
    host.remove();
    safeModeActive.value = false;
  }
});

it('阅读页样式随框架一次到达，保留布局、材质、引导、安全区与动画的覆盖次序', () => {
  expect(shell).not.toMatch(/<link|@import/);
  const css = shell.slice(shell.indexOf('<style>'), shell.indexOf('</style>'));
  const positions = ['--plate-', '--mw:', '.compactTheme', '.tryBtn', '#chat > header', '.fold #app > aside', '.step-next']
    .map(marker => css.indexOf(marker));
  expect(positions.every(pos => pos >= 0), positions.join(',')).toBe(true);
  expect(positions).toEqual([...positions].sort((a,b) => a - b));
  expect(shell.indexOf('</style>')).toBeLessThan(shell.indexOf('id="stage"'));
});
