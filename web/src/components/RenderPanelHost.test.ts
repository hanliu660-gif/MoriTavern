// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import RenderPanelHost from './RenderPanelHost.vue';
import { RENDER_PANEL_CHANNEL } from '../renderPanel';

describe('RenderPanelHost 画布宿主', () => {
  it('默认保持原画布底色;transparent 时只让出 background-color', async () => {
    const opaque = mount(RenderPanelHost);
    expect(opaque.find('.sv-canvas').classes()).not.toContain('sv-canvas--ambient');

    const transparent = mount(RenderPanelHost, { props: { transparent: true } });
    expect(transparent.find('.sv-canvas').classes()).toContain('sv-canvas--ambient');
    // hydrate 在空画布上是幂等 no-op,不得抛错
    await expect(transparent.vm.hydrate()).resolves.toBeUndefined();
    opaque.unmount();
    transparent.unmount();
  });

  it('ready 注入后立刻推送 viewport 高度，并在 window.resize 防抖约 100ms 后广播、卸载时清理', async () => {
    vi.useFakeTimers();
    const origHeight = window.innerHeight;
    Object.defineProperty(window, 'innerHeight', { configurable: true, value: 840 });
    const wrapper = mount(RenderPanelHost, {
      attachTo: document.body,
      slots: {
        default:
          '<div data-kd-render-panel="1" data-kd-render-nonce="panel-n1" data-kd-render-code="<html><head><style>body{min-height:100vh;}</style></head><body>ok</body></html>">' +
          '<iframe data-kd-render-frame="1"></iframe>' +
          '</div>',
      },
    });
    try {
      const frame = wrapper.find('iframe[data-kd-render-frame="1"]').element as HTMLIFrameElement;
      const fakeWin = { postMessage: vi.fn() };
      Object.defineProperty(frame, 'contentWindow', { configurable: true, value: fakeWin });

      await wrapper.vm.hydrate();
      const readyEv = new MessageEvent('message', {
        data: { channel: RENDER_PANEL_CHANNEL, nonce: 'panel-n1', type: 'ready' },
      });
      Object.defineProperty(readyEv, 'source', { value: fakeWin });
      window.dispatchEvent(readyEv);

      // 首次注入即发 boot + viewport
      const msgsAfterBoot = fakeWin.postMessage.mock.calls.map(([d]) => d as Record<string, unknown>);
      expect(msgsAfterBoot.some((m) => m.type === 'boot' && String(m.html).includes('var(--TH-viewport-height)'))).toBe(true);
      expect(msgsAfterBoot).toContainEqual({
        channel: RENDER_PANEL_CHANNEL,
        nonce: 'panel-n1',
        type: 'viewport',
        height: 840,
      });

      // 连续 resize 防抖 100ms，合并为一次最新高度广播
      fakeWin.postMessage.mockClear();
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: 900 });
      window.dispatchEvent(new Event('resize'));
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: 960 });
      window.dispatchEvent(new Event('resize'));
      expect(fakeWin.postMessage).not.toHaveBeenCalled();

      vi.advanceTimersByTime(100);
      expect(fakeWin.postMessage).toHaveBeenCalledTimes(1);
      expect(fakeWin.postMessage).toHaveBeenCalledWith(
        { channel: RENDER_PANEL_CHANNEL, nonce: 'panel-n1', type: 'viewport', height: 960 },
        '*',
      );

      // 卸载后不再响应 resize
      fakeWin.postMessage.mockClear();
      wrapper.unmount();
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: 1080 });
      window.dispatchEvent(new Event('resize'));
      vi.advanceTimersByTime(200);
      expect(fakeWin.postMessage).not.toHaveBeenCalled();
    } finally {
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: origHeight });
      vi.useRealTimers();
    }
  });
});
