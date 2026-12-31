// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { useAppStore } from '../../../store';
import { isDark, motionMode, paletteId } from '../../../theme';
import { reloadQuickBarConfig, useQuickBar } from '../../../utils/quickBar';
import { applyPluginTheme, clearPluginUi, setPluginUi, showPluginDialog } from '../../../extensions/presentation';
import type { UiPresentation } from '../../../extensions/contract';
import { skins } from '../../reader/library';
import { mountReaderForTest } from '../../reader/readerHarness.test-helpers';
import Volume from '../../reader/Volume.vue';
import PluginSurface from './PluginSurface.vue';

const paper: UiPresentation = {
  id: 'mori.test', name: '模拟纸面', assets: {},
  view: { panels: [], buttons: [], shortcuts: [], theme: {
    light: { background: '#f1efed', surface: '#ffffff', text: '#102030', accent: '#008877', button: '#034956', buttonText: '#fafafa' },
    dark: { background: '#131210', surface: '#121212', text: '#ededed', accent: '#abcdef', button: '#f1efed', buttonText: '#102030' },
    radius: 16, font: 'serif',
  } },
};

const pref = { palette: paletteId.value, dark: isDark.value, motion: motionMode.value };
beforeEach(() => {
  setActivePinia(createPinia());
  localStorage.clear();
  reloadQuickBarConfig(localStorage);
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'Content-Type': 'application/json' } })));
});
afterEach(() => {
  clearPluginUi();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  paletteId.value = pref.palette;
  isDark.value = pref.dark;
  motionMode.value = pref.motion;
});

it('实际阅读器快捷栏可常驻、折叠、打开插件并回传动作，禁用后入口和窗口一起移除', async () => {
  const item: UiPresentation = {
    id: 'mori.book', name: '札记', assets: {},
    view: { panels: [], buttons: [], shortcuts: [{ id: 'open', label: '旅途札记' }] },
  };
  const dispatch = vi.fn();
  const open = vi.fn(() => showPluginDialog(item, {
    id: 'mark', title: '札记', text: '最新摘录', buttons: [{ id: 'clear', label: '移除' }],
  }, dispatch));
  const bar = useQuickBar();
  bar.setEnabled(true);
  bar.setDisplayMode('collapsible');
  const { wrapper } = await mountReaderForTest();
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    setPluginUi([item], open);
    await nextTick();
    const shortcut = '.quick [title="札记 · 旅途札记"]';
    expect(wrapper.find(shortcut).exists()).toBe(false);
    await wrapper.get('.expandQuick').trigger('click');
    (wrapper.get(shortcut).element as HTMLButtonElement).focus();
    await wrapper.get(shortcut).trigger('click');
    await flushPromises();
    expect(document.activeElement).toBe(surface.get('[data-dialog-initial]').element);
    expect(open).toHaveBeenCalledWith('mori.book','open');
    expect(wrapper.find(shortcut).exists()).toBe(false);
    await surface.get('[data-mori-action="clear"]').trigger('click');
    expect(dispatch).toHaveBeenCalledWith('mori.book','clear');
    await flushPromises();
    expect(document.activeElement).toBe(wrapper.get('.expandQuick').element);
    bar.setDisplayMode('always');
    await nextTick();
    await wrapper.get(shortcut).trigger('click');
    expect(surface.get('p').text()).toBe('最新摘录');
    expect(wrapper.find(shortcut).exists()).toBe(true);
    clearPluginUi(item.id);
    await nextTick();
    expect(wrapper.find(shortcut).exists()).toBe(false);
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
  } finally { surface.unmount(); }
});

it('独立阅读文档支持四套原生皮肤与明暗切换，保留字号和减弱动效，卸载后释放文档', async () => {
  const store = useAppStore();
  vi.spyOn(store, 'loadPromptInject').mockResolvedValue(undefined);
  store.setChatFontSize(21);
  motionMode.value = 'reduced';
  const doc = document.implementation.createHTMLDocument('模拟阅读器');
  const stage = doc.createElement('div');
  stage.id = 'stage';
  doc.body.appendChild(stage);
  applyPluginTheme(paper);
  const wrapper = mount(Volume, {
    attachTo: document.body, shallow: true, global: { stubs: { Teleport: false, teleport: false } },
  });
  try {
    const frame = wrapper.get('iframe');
    Object.defineProperty(frame.element, 'contentDocument', { value: doc });
    await frame.trigger('load');
    await flushPromises();
    expect(doc.querySelector('#chat .send')).not.toBeNull();
    const size = doc.documentElement.style.getPropertyValue('--fs');
    expect(size).not.toBe('');
    for (const [id, skin] of skins) {
      for (const dark of [false, true]) {
        paletteId.value = id;
        isDark.value = dark;
        await nextTick();
        expect(doc.body.dataset.skin).toBe(skin);
        expect(doc.body.classList.contains('light')).toBe(!dark);
        expect(doc.documentElement.dataset.motion).toBe('reduced');
        expect(doc.documentElement.style.getPropertyValue('--mp-bg')).toBe(dark ? '#131210' : '#f1efed');
        expect(doc.querySelectorAll('style[data-mori-skin]')).toHaveLength(1);
        expect(doc.documentElement.style.getPropertyValue('--fs')).toBe(size);
      }
    }
    clearPluginUi(paper.id);
    expect(doc.querySelector('style[data-mori-skin]')).toBeNull();
    expect(doc.body.dataset.skin).toBe(skins.at(-1)?.[1]);
    expect(doc.documentElement.style.getPropertyValue('--fs')).toBe(size);
    applyPluginTheme(paper);
  } finally { wrapper.unmount(); }
  expect(doc.querySelector('style[data-mori-skin]')).toBeNull();
  expect(document.querySelector('style[data-mori-skin]')).not.toBeNull();
});
