// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils';
import { nextTick, ref } from 'vue';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useTavernRuntimeHub } from '../composables/useTavernRuntimeHub';
import { flushResourceStore } from '../resourceStore';
import { buildGlobalsUtilRuntimeJs } from '../sandbox/th-runtime/globals-util';
import {
  registerSandboxReloadSink,
  unregisterSandboxReloadSink,
} from '../utils/sandboxOutboundBridge';
import ScriptPanelModal from './ScriptPanelModal.vue';

vi.mock('../resourceStore', () => ({
  loadResourceSnapshot: vi.fn().mockResolvedValue({ local: {}, session: {}, caches: {} }),
  applyResourceSync: vi.fn(),
  flushResourceStore: vi.fn(),
}));

describe('ScriptPanelModal', () => {
  beforeEach(() => vi.clearAllMocks());
  function shortcut(initialButton?: string) {
    const hub = useTavernRuntimeHub({});
    const wrapper = mount(ScriptPanelModal, {
      attachTo: document.body,
      props: {
        target: {
          scope: 'preset', id: 'menu', name: '合成菜单', content: '/* fixture */',
          fromShortcut: true, initialButton, buttons: initialButton ? [{ name: '打开' }] : [],
        },
        runtimeHub: hub, buildCompatScript: () => '', currentCharacter: null, currentCharacterId: null,
        sessionId: 's1', messages: [], mvuVariables: null, userName: '用户',
      },
    });
    const frame = document.querySelector('iframe.sv-script-panel-frame') as HTMLIFrameElement;
    const post = vi.fn();
    Object.defineProperty(frame, 'contentWindow', { value: { postMessage: post }, configurable: true });
    const receive = (type: string, nonce = frame.src.split('#')[1]) => window.dispatchEvent(
      new MessageEvent('message', {
        source: frame.contentWindow, data: { type, nonce, channel: 'kedai-resource-frame-v1' },
      }),
    );
    return { wrapper, frame, post, receive, dispose: () => { wrapper.unmount(); hub.dispose(); } };
  }

  it('预设快捷入口不显示中转弹窗，同一个隔离帧展开和关闭，忽略旧帧通知', async () => {
    const { wrapper, frame, receive, post, dispose } = shortcut();
    try {
      expect(document.querySelector('.sv-script-panel-head')).toBeNull();
      expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
      receive('ready');
      await flushPromises();
      expect(post).toHaveBeenCalledWith(expect.objectContaining({ type: 'boot' }), '*');
      receive('panel-open', 'stale');
      await nextTick();
      const dialog = document.querySelector('.sv-script-panel-mask')!;
      expect(dialog.getAttribute('aria-busy')).toBe('true');
      receive('panel-open');
      await nextTick();
      expect(dialog.getAttribute('aria-busy')).toBe('false');
      expect(dialog.querySelector('iframe')).toBe(frame);
      expect(dialog.querySelector('.sv-modal')).toBeNull();
      receive('panel-close', 'stale');
      expect(wrapper.emitted('close')).toBeUndefined();
      receive('panel-close');
      expect(wrapper.emitted('close')).toHaveLength(1);
    } finally { dispose(); }
  });

  it('明确点选的按钮在脚本装好后只送达本帧一次，重发就绪消息不会再切换菜单', async () => {
    const { receive, post, dispose } = shortcut('打开');
    try {
      receive('ready');
      await flushPromises();
      receive('panel-mounted');
      receive('panel-mounted');
      const events = post.mock.calls.map(([m]) => m).filter(m => m.type === 'cross-event');
      expect(events.filter(m => m.name === 'script_button_打开')).toHaveLength(1);
    } finally { dispose(); }
  });

  it('点选后未打开菜单也不重复列出同一动作，迟到的界面仍能打开', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const { frame, receive, post, dispose } = shortcut('打开');
    try {
      receive('ready');
      await flushPromises();
      receive('panel-mounted');
      await vi.advanceTimersByTimeAsync(1600);
      expect(document.querySelector('.panel-choices')).toBeNull();
      expect(document.querySelector('.panel-controls .sv-btn')).toBeNull();
      receive('panel-open');
      await nextTick();
      expect(document.querySelector('.sv-script-panel-mask')?.getAttribute('aria-busy')).toBe('false');
      expect(document.querySelector('.sv-script-panel-frame')).toBe(frame);
      expect(post.mock.calls.filter(([m]) => m.name === 'script_button_打开')).toHaveLength(1);
    } finally { dispose(); vi.useRealTimers(); }
  });

  it('模块异常后不派发动作、不回到二次选择，保留退出途径', async () => {
    const { wrapper, frame, receive, post, dispose } = shortcut('打开');
    try {
      receive('ready');
      await flushPromises();
      window.dispatchEvent(new MessageEvent('message', { source: frame.contentWindow,
        data: { channel: 'kedai-resource-frame-v1', type: 'kd-error', kind: 'panel-module',
          nonce: frame.src.split('#')[1], message: '所需模块不可用' },
      }));
      receive('panel-mounted');
      await nextTick();
      expect(post.mock.calls.some(([m]) => m.type === 'cross-event')).toBe(false);
      expect(document.querySelector('.panel-choices')).toBeNull();
      expect(wrapper.emitted('close')).toHaveLength(1);
    } finally { dispose(); }
  });

  it('挂载可见沙箱控制面板、展示 ST fetch 劫持提示并响应按钮事件', async () => {
    const hub = useTavernRuntimeHub({});
    const broadcastSpy = vi.spyOn(hub, 'broadcastLifecycleEvent');
    const wrapper = mount(ScriptPanelModal, {
      global: { stubs: { Teleport: true } },
      props: {
        target: {
          id: 'luke-v11',
          name: '卢克之光 V11.1',
          content: 'var w = window; w.fetch = x; "/api/backends/chat-completions/generate"; document.body.appendChild(document.createElement("div"));',
          buttons: [{ name: '🛡 防路由', visible: true }, { name: '隐藏操作', visible: false }],
          scope: 'global',
        },
        runtimeHub: hub,
        buildCompatScript: () => '/*compat*/',
        currentCharacter: null,
        currentCharacterId: null,
        sessionId: 's1',
        messages: [],
        mvuVariables: null,
        userName: '千夏',
      },
    });

    expect(wrapper.text()).toContain('卢克之光 V11.1');
    expect(wrapper.text()).toContain('全局脚本');
    expect(wrapper.text()).toContain('ST 浏览器发包劫持');
    expect(wrapper.text()).toContain('🛡 防路由');
    expect(wrapper.text()).not.toContain('隐藏操作');

    const iframe = wrapper.find('iframe.sv-script-panel-frame');
    expect(iframe.attributes('sandbox')).toBe('allow-scripts');
    const src = iframe.attributes('src') ?? '';
    expect(src).toMatch(/^\/resource-frame\.html#sp_luke-v11_/);

    const routeBtn = wrapper.findAll('button').find((b) => b.text().includes('🛡 防路由'));
    expect(routeBtn).toBeDefined();
    await routeBtn?.trigger('click');
    expect(broadcastSpy).toHaveBeenCalledWith('script_button_🛡 防路由');

    // 重载与关闭前均应同步 flush 持久化快照
    const reloadBtn = wrapper.findAll('button').find((b) => b.text().trim() === '重载');
    await reloadBtn?.trigger('click');
    expect(flushResourceStore).toHaveBeenCalledWith('script-panel:luke-v11');

    await wrapper.get('[aria-label="关闭脚本控制面板"]').trigger('click');
    expect(wrapper.emitted('close')).toHaveLength(1);
    expect(flushResourceStore).toHaveBeenCalledTimes(2);

    wrapper.unmount();
    expect(flushResourceStore).toHaveBeenCalledTimes(3);
    hub.dispose();
  });

  it('向面板快照透传当前模型名，并在 localStorage 改写后关窗立即重载后台沙箱', async () => {
    const modelName = ref('抗截断-pg-gemini-4-argon');
    const hub = useTavernRuntimeHub({ modelName });
    expect(hub.buildSnapshot().modelName).toBe('抗截断-pg-gemini-4-argon');
    expect(buildGlobalsUtilRuntimeJs()).toContain('custom_model:activeModel');

    const reloadSpy = vi.fn();
    registerSandboxReloadSink(reloadSpy);
    const wrapper = mount(ScriptPanelModal, {
      global: { stubs: { Teleport: true } },
      props: {
        target: {
          id: 'twintail',
          name: '双马尾插件 v5.4.5',
          content: 'window.fetch = x; "/api/backends/chat-completions/generate";',
          scope: 'global',
        },
        runtimeHub: hub,
        buildCompatScript: () => '/*compat*/',
        currentCharacter: null,
        currentCharacterId: null,
        sessionId: 's1',
        messages: [],
        mvuVariables: null,
        userName: '千夏',
      },
    });

    const iframe = wrapper.find('iframe.sv-script-panel-frame').element as HTMLIFrameElement;
    const src = iframe.getAttribute('src') ?? '';
    const nonce = decodeURIComponent(src.split('#')[1] ?? '');

    // 模拟面板内插件修改 localStorage 配置（如开关塞垃圾）
    window.dispatchEvent(
      new MessageEvent('message', {
        source: iframe.contentWindow,
        data: {
          channel: 'kedai-resource-frame-v1',
          nonce,
          type: 'store-sync',
          subtype: 'storage',
          which: 'local',
          op: 'set',
          key: 'twintail_settings',
          value: '{"garbageEnabled":true}',
        },
      }),
    );

    // 立即关闭弹窗应同步触发后台 /sandbox.html 重载（无需等到防抖结束或重启应用）
    await wrapper.get('[aria-label="关闭脚本控制面板"]').trigger('click');
    expect(reloadSpy).toHaveBeenCalledTimes(1);

    wrapper.unmount();
    unregisterSandboxReloadSink(reloadSpy);
    hub.dispose();
  });
});
