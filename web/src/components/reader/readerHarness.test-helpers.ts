// 在合成页面里挂载真实阅读器。让 srcdoc 使用测试文档，便于验证焦点和抽屉层级。
import { h } from 'vue';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, vi } from 'vitest';
import { useAppStore } from '../../store';
import Volume from './Volume.vue';
import Pages from './Pages.vue';

const release: Array<() => void> = [];
afterEach(() => {
  for (const close of release.splice(0)) close();
});

export async function mountReaderForTest() {
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
  const store = useAppStore();
  vi.spyOn(store, 'loadPromptInject').mockResolvedValue(undefined);
  const host = document.createElement('div');
  document.body.appendChild(host);
  const wrapper = mount({
    setup: () => () => h('div', [h('div', { id: 'stage' }), h(Volume)]),
  }, {
    attachTo: host,
    shallow: true,
    global: { stubs: {
      Volume: false, Pages: false, Bindings: false, ReaderParams: false, ReaderTabs: false, ReaderFontSize: false,
      ReaderPrompt: false, ReaderSection: false, SettingsModal:false, QuickRepliesModal:false, QuickReplies:false, ReaderScripts: false, CardScriptButtonsBar: false, ScriptPanelIcon: false,
      Teleport: false, teleport: false,
    } },
  });
  release.push(() => {
    if (wrapper.exists()) wrapper.unmount();
    host.remove();
  });
  const frame = wrapper.get('iframe');
  Object.defineProperty(frame.element, 'contentDocument', { value: document });
  await frame.trigger('load');
  await flushPromises();
  return { wrapper, store, frame };
}

export async function activeComposer(wrapper: VueWrapper) {
  await wrapper.get('[aria-label="酒馆工具箱"]').trigger('click');
  const input = wrapper.getComponent(Pages).props('input');
  await wrapper.get('.panelHead [aria-label="关闭"]').trigger('click');
  return input;
}
