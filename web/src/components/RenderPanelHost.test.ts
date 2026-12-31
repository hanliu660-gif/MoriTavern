// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { h, nextTick } from 'vue';
import { isDark } from '../theme';
import { buildPassivePanel } from '../render';
import RenderPanelHost from './RenderPanelHost.vue';
import { getCachedPanelHeight, RENDER_PANEL_CHANNEL, resetPanelHeightCache } from '../renderPanel';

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

  it('P1-6: kd-panel-resize 缓存高度到 data-kd-placeholder-height,收起/展开与重挂恢复高度防滚动跳动', async () => {
    resetPanelHeightCache();
    const slotHtml =
      '<div class="TH-render sv-render-panel" data-kd-render-panel="1" data-kd-render-nonce="panel-ph1" data-kd-render-code="<body>ok</body>">' +
      '<button type="button" class="sv-render-panel-toggle">收起 ▾</button>' +
      '<iframe data-kd-render-frame="1"></iframe>' +
      '<div class="sv-render-panel-note">note</div>' +
      '</div>';
    const wrapper = mount(RenderPanelHost, { attachTo: document.body, slots: { default: slotHtml } });
    try {
      const panel = wrapper.find('[data-kd-render-panel="1"]').element as HTMLElement;
      const frame = wrapper.find('iframe[data-kd-render-frame="1"]').element as HTMLIFrameElement;
      const fakeWin = { postMessage: vi.fn() };
      Object.defineProperty(frame, 'contentWindow', { configurable: true, value: fakeWin });

      await wrapper.vm.hydrate();
      const resizeEv = new MessageEvent('message', {
        data: { channel: RENDER_PANEL_CHANNEL, nonce: 'panel-ph1', type: 'kd-panel-resize', height: 420 },
      });
      Object.defineProperty(resizeEv, 'source', { value: fakeWin });
      window.dispatchEvent(resizeEv);

      expect(frame.style.height).toBe('420px');
      expect(panel.dataset.kdPlaceholderHeight).toBe('420');
      expect(getCachedPanelHeight('panel-ph1')).toBe(420);

      // 收起保留 data-kd-placeholder-height
      await wrapper.find('.sv-render-panel-toggle').trigger('click');
      expect(panel.dataset.kdFolded).toBe('1');
      expect(panel.dataset.kdPlaceholderHeight).toBe('420');
      expect(frame.style.display).toBe('none');

      // 展开立即恢复 frame.style.height 与 minHeight 占位
      frame.style.height = '';
      await wrapper.find('.sv-render-panel-toggle').trigger('click');
      expect(panel.dataset.kdFolded).toBe('');
      expect(frame.style.height).toBe('420px');
      expect(panel.style.minHeight).toBe('420px');

      // 卸载后重新挂载（模拟深度门控展开 / 虚拟滚动重挂），hydrate 从缓存恢复高度
      wrapper.unmount();
      const remount = mount(RenderPanelHost, { attachTo: document.body, slots: { default: slotHtml } });
      try {
        const panel2 = remount.find('[data-kd-render-panel="1"]').element as HTMLElement;
        const frame2 = remount.find('iframe[data-kd-render-frame="1"]').element as HTMLIFrameElement;
        Object.defineProperty(frame2, 'contentWindow', { configurable: true, value: { postMessage: vi.fn() } });
        await remount.vm.hydrate();
        expect(frame2.style.height).toBe('420px');
        expect(panel2.dataset.kdPlaceholderHeight).toBe('420');
      } finally {
        remount.unmount();
      }
    } finally {
      wrapper.unmount();
      resetPanelHeightCache();
    }
  });
});

it('静态预览展开状态与源码切换同步，重复切换不进入脚本运行页', async () => {
  const text = '<html><body>海浪<script>void 0</script></body></html>';
  const wrapper = mount(RenderPanelHost, { slots: { default: () => h('section', { innerHTML: buildPassivePanel(text, 'sea') }) } });
  try {
    const button = wrapper.get('.sv-render-panel-toggle');
    const frame = wrapper.get<HTMLIFrameElement>('[data-kd-static-body]');
    expect(button.attributes('aria-expanded')).toBe('true');
    expect(frame.attributes('sandbox')).toBe('');
    expect(frame.attributes('srcdoc')).toContain('prefers-color-scheme');
    await button.trigger('click');
    expect(button.attributes('aria-expanded')).toBe('false');
    expect(button.attributes('title')).toContain('预览');
    expect(frame.element.style.display).toBe('none');
    expect(wrapper.get('pre').text()).toBe(text);
    await button.trigger('click');
    expect(button.attributes('aria-expanded')).toBe('true');
    expect(frame.element.style.display).toBe('');
    expect(wrapper.find('pre').exists()).toBe(false);
    expect(wrapper.find('[data-kd-render-frame]').exists()).toBe(false);
  } finally { wrapper.unmount(); }
});

it('切换明暗和重新挂载缓存静态页时跟随当前主题，不重载执行页或放宽沙箱', async () => {
  const before = isDark.value;
  isDark.value = false;
  const oldHtml = buildPassivePanel('<html><body>夜航<script>void 0</script></body></html>', 'night');
  isDark.value = true;
  const wrapper = mount(RenderPanelHost, { slots: { default: () => h('section', { innerHTML: oldHtml }) } });
  try {
    const frame = wrapper.get<HTMLIFrameElement>('[data-kd-static-body]');
    expect(frame.attributes('srcdoc')).toContain('data-kd-static-tone="dark"');
    isDark.value = false;
    await nextTick();
    expect(frame.attributes('srcdoc')).toContain('data-kd-static-tone="light"');
    expect(frame.attributes('srcdoc')).toContain('夜航');
    expect(frame.attributes('sandbox')).toBe('');
    expect(frame.attributes('srcdoc')).toContain("default-src 'none'");
    expect(wrapper.find('[data-kd-render-frame]').exists()).toBe(false);
  } finally {
    wrapper.unmount();
    isDark.value = before;
  }
});
