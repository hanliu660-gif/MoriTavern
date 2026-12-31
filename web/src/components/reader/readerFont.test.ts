// @vitest-environment happy-dom
import { beforeEach, it, expect } from 'vitest';
import { nextTick } from 'vue';
import { mount } from '@vue/test-utils';
import ReaderFontSize from './ReaderFontSize.vue';
import { setActivePinia, createPinia } from 'pinia';
import { mountReaderForTest } from './readerHarness.test-helpers';
import { CHAT_FONT_SIZE_KEY } from '../../stores/uiPrefs';
import { readFileSync } from 'node:fs';
import { URL as FileURL } from 'node:url';

const readerCss = readFileSync(new FileURL('./reader.css', import.meta.url), 'utf8');
const interactiveCss = readFileSync(new FileURL('../../theme/worlds/reader.css', import.meta.url), 'utf8');

const layout = 'mori.volume.layout.1';
const size = () => document.documentElement.style.getPropertyValue('--fs');
const shared = () => document.documentElement.style.getPropertyValue('--chat-font-size');
beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
  document.documentElement.style.removeProperty('--fs');
});

it('仅存在旧阅读字号时迁一次，保留同一份布局的其他偏好，恢复默认后重启不会复活', async () => {
  localStorage.setItem(layout, JSON.stringify({ font: 19, showArt: false }));
  const { wrapper, store } = await mountReaderForTest();
  expect(store.chatFontSize).toBe(19);
  expect(size()).toBe('1.1875rem');
  expect(document.documentElement.hasAttribute('data-explicit-chat-size')).toBe(true);
  expect(shared()).toBe(size());
  expect(JSON.parse(localStorage.getItem(layout)!)).toEqual({ showArt: false });
  await wrapper.findAll('[aria-label="切换主题"]')[0].trigger('click');
  await wrapper.get('[aria-label="恢复默认正文字号"]').trigger('click');
  expect(store.chatFontSize).toBeNull();
  expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBeNull();
  wrapper.unmount();
  setActivePinia(createPinia());
  const reloaded = await mountReaderForTest();
  expect(reloaded.store.chatFontSize).toBeNull();
  expect(size()).toBe('1rem');
  expect(shared()).toBe('');
  expect(document.documentElement.hasAttribute('data-explicit-chat-size')).toBe(false);
});

it('旧阅读字号与界面字号冲突时保留明确选择的共享值，两边后续实时同步并允许 12px', async () => {
  localStorage.setItem(CHAT_FONT_SIZE_KEY, '21');
  localStorage.setItem(layout, JSON.stringify({ font: 15, wide: true }));
  const { wrapper, store } = await mountReaderForTest();
  expect(size()).toBe('1.3125rem');
  expect(store.chatFontSize).toBe(21);
  expect(JSON.parse(localStorage.getItem(layout)!)).toEqual({ wide: true });
  await wrapper.findAll('[aria-label="切换主题"]')[0].trigger('click');
  const slider = wrapper.get<HTMLInputElement>('.page-theme input[type="range"]');
  expect(slider.attributes('min')).toBe('12');
  expect(slider.attributes('max')).toBe('24');
  expect(slider.element.value).toBe('21');
  await slider.setValue('12');
  expect(store.chatFontSize).toBe(12);
  expect(size()).toBe('0.75rem');
  expect(size()).toBe(shared());
  store.setChatFontSize(24);
  await nextTick();
  expect(slider.element.value).toBe('24');
  expect(size()).toBe('1.5rem');
  expect(size()).toBe(shared());
});

it.each([16, 3, 99, 'xx'])('历史默认或非法值 %s 不应制造显式偏好', async old => {
  localStorage.setItem(layout, JSON.stringify({ font: old }));
  const { store } = await mountReaderForTest();
  expect(store.chatFontSize).toBeNull();
  expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBeNull();
  expect(JSON.parse(localStorage.getItem(layout)!)).not.toHaveProperty('font');
});

it('窄屏减一仅用于默认值，两种视图都尊重已设置字号', () => {
  expect(readerCss).toContain(':root[data-explicit-chat-size] #stream .prose');
  expect(interactiveCss).not.toContain('calc(var(--chat-font-size,16px) - 1px)');
  expect(interactiveCss).toContain('font-size:var(--chat-font-size,15px)');
});

it('阅读主题集中管理排版、字号与动效，快捷栏交给独立管理页', async () => {
  const { wrapper, store } = await mountReaderForTest();
  try {
    await wrapper.findAll('[aria-label="切换主题"]')[0].trigger('click');
    const panel = wrapper.get('.page-theme');
    expect(panel.text()).not.toContain('快捷栏');
    for (const name of ['书卷', '气泡', '减弱界面动效', '正文字号', '正文预览']) {
      expect(panel.text()).toContain(name);
    }
    const slider = panel.get('input[type="range"]');
    expect(slider.attributes('min')).toBe('12');
    expect(slider.attributes('max')).toBe('24');
    for (const [name, value] of [['小', 14], ['标准', 16], ['大', 18], ['特大', 20]] as const) {
      const choice = panel.get('button[aria-label="' + name + ' ' + value + 'px"]');
      await choice.trigger('click');
      expect(choice.attributes('aria-pressed')).toBe('true');
      expect(store.chatFontSize).toBe(value);
    }
    await slider.setValue('19');
    expect(store.chatFontSize).toBe(19);
    expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBe('19');
    expect(panel.get('output').text()).toContain('19px');
    await panel.get('[aria-label="减小字号"]').trigger('click');
    expect(store.chatFontSize).toBe(18);
    await panel.get('[aria-label="增大字号"]').trigger('click');
    expect(store.chatFontSize).toBe(19);
    await panel.get('[aria-label="恢复默认正文字号"]').trigger('click');
    expect(store.chatFontSize).toBeNull();
    expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBeNull();
  } finally {
    wrapper.unmount();
  }
});

it('调节正文字号在 12 到 24px 边界禁用相应按钮，可恢复默认值', async () => {
  const panel = mount(ReaderFontSize);
  try {
    const slider = panel.get('input[type="range"]');
    const down = panel.get('[aria-label="减小字号"]');
    const up = panel.get('[aria-label="增大字号"]');
    await slider.setValue('12');
    expect(down.attributes('disabled')).toBeDefined();
    expect(up.attributes('disabled')).toBeUndefined();
    expect(panel.get('output').text()).toBe('12px');
    await slider.setValue('24');
    expect(up.attributes('disabled')).toBeDefined();
    expect(down.attributes('disabled')).toBeUndefined();
    expect(panel.get('output').text()).toBe('24px');
    await panel.get('[aria-label="恢复默认正文字号"]').trigger('click');
    expect(localStorage.getItem(CHAT_FONT_SIZE_KEY)).toBeNull();
    expect(panel.get('output').text()).toBe('默认');
  } finally {
    panel.unmount();
  }
});
