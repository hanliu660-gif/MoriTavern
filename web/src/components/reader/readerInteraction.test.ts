// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { nextTick, ref, shallowRef } from 'vue';
import { useCanvasBounds } from './readerInteraction';
import { containsFrontend } from '../../renderHints';

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it('普通文本、叙述中的代码和用户贴文不会被误判为整页卡', () => {
  const message = (content: string, role = 'assistant', streaming = false) => ({ role, content, streaming });
  expect(containsFrontend([message('序章')])).toBe(false);
  expect(containsFrontend([message('示例\n```html\n<body>标题</body>\n```')])).toBe(false);
  expect(containsFrontend([message('<html></html>', 'user')])).toBe(false);
  expect(containsFrontend([message('<html></html>', 'assistant', true)])).toBe(false);
  expect(containsFrontend([message('```html\n<body>标题</body>\n```')])).toBe(true);
  expect(containsFrontend([message('<!DOCTYPE html><HTML lang="zh"><BODY>标题</BODY></HTML>'), message('后文')])).toBe(true);
  expect(containsFrontend([message('叙事'), message('<html></html>')])).toBe(true);
});

it('互动层始终贴合正文，尺寸改变后更新，关闭后解除两份文档的监听', async () => {
  const stream = document.createElement('section');
  const current = shallowRef<HTMLElement | undefined>(stream);
  const rect = vi.spyOn(stream, 'getBoundingClientRect').mockReturnValue(new DOMRect(280, 98, 720, 500));
  const disconnect = vi.fn();
  let observe!: () => void;
  vi.stubGlobal('ResizeObserver', class {
    constructor(report: () => void) { observe = report; }
    observe() {}
    disconnect = disconnect;
  });
  const enabled = ref(false);
  const bounds = useCanvasBounds(current, enabled);
  expect(bounds.value).toBeNull();
  enabled.value = true;
  await nextTick();
  expect(bounds.value).toEqual({ left: '280px', top: '98px', width: '720px', height: '500px' });
  rect.mockReturnValue(new DOMRect(0, 118, 375, 281));
  observe();
  expect(bounds.value).toEqual({ left: '0px', top: '118px', width: '375px', height: '281px' });
  rect.mockReturnValue(new DOMRect(0, 97, 375, 281));
  document.dispatchEvent(new Event('transitionend'));
  expect(bounds.value?.top).toBe('97px');
  enabled.value = false;
  await nextTick();
  expect(disconnect).toHaveBeenCalledOnce();
  observe();
  expect(bounds.value).toBeNull();
});
