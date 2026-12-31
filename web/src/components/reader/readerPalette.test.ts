// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { applyReaderPalette } from './readerPalette';

let page: Document;
let commits: Array<() => void>;
let ends: Array<() => void>;
const skipTransition = vi.fn();
const sync = vi.fn();

beforeEach(() => {
  page = document.implementation.createHTMLDocument();
  Object.defineProperty(page,'hidden',{value:false});
  page.body.dataset.skin = 'glass';
  commits = [];
  ends = [];
  vi.clearAllMocks();
  Object.defineProperty(page,'startViewTransition',{ configurable:true, value:(change: () => void) => {
    commits.push(change);
    return { ready:Promise.resolve(), finished:new Promise<void>(r => ends.push(r)),skipTransition };
  } });
});

it('首帧直接上色，重复设置同一色板不触发过渡或原生通信', () => {
  delete page.body.dataset.skin;
  applyReaderPalette(page,'glass',false,false,sync);
  expect(page.body.classList.contains('light')).toBe(true);
  applyReaderPalette(page,'glass',false,false,sync);
  expect(sync).toHaveBeenCalledOnce();
  expect(commits).toHaveLength(0);
});
it('只在切换时混合一个阅读视口，完成后释放临时标记', async () => {
  const stop = applyReaderPalette(page,'sage',false,false,sync);
  expect(page.body.dataset.skin).toBe('glass');
  expect(commits).toHaveLength(1);
  commits[0]();
  expect(page.body.dataset.skin).toBe('sage');
  expect(page.body.classList.contains('light')).toBe(true);
  expect(page.documentElement.hasAttribute('data-reader-blend')).toBe(true);
  ends[0]();
  await Promise.resolve();
  expect(page.documentElement.hasAttribute('data-reader-blend')).toBe(false);
  expect(sync).toHaveBeenCalledOnce();
  stop?.();
  expect(skipTransition).not.toHaveBeenCalled();
});
it('快速连切只提交最后一组颜色，过期回调不能把皮肤换回去', async () => {
  const stop = applyReaderPalette(page,'wood',true,false,sync);
  stop?.();
  applyReaderPalette(page,'dusk',false,false,sync);
  commits[1]();
  commits[0]();
  ends[0]();
  await Promise.resolve();
  expect(page.body.dataset.skin).toBe('dusk');
  expect(page.documentElement.hasAttribute('data-reader-blend')).toBe(true);
  expect(sync).toHaveBeenCalledOnce();
  expect(skipTransition).toHaveBeenCalledOnce();
  ends[1]();
});
it('减弱动效、旧版 WebView 和系统拒绝过渡均直接显示正确颜色', () => {
  applyReaderPalette(page,'wood',true,true,sync);
  expect(page.body.dataset.skin).toBe('wood');
  Object.defineProperty(page,'startViewTransition',{ value:undefined,configurable:true });
  applyReaderPalette(page,'sage',false,false,sync);
  expect(page.body.dataset.skin).toBe('sage');
  Object.defineProperty(page,'startViewTransition',{value:() => { throw new Error('unavailable'); }});
  applyReaderPalette(page,'dusk',true,false,sync);
  expect(page.body.dataset.skin).toBe('dusk');
  expect(page.documentElement.hasAttribute('data-reader-blend')).toBe(false);
  expect(sync).toHaveBeenCalledTimes(3);
  expect(commits).toHaveLength(0);
});
