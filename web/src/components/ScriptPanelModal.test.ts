// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { ref } from 'vue';
import { describe, expect, it, vi } from 'vitest';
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
          buttons: [{ name: '🛡 防路由', visible: false }],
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
