// @vitest-environment happy-dom
import { afterEach, expect, it } from 'vitest';
import { isDark } from '../../theme';
import type { UiPresentation } from '../contract';
import { officialExamples } from '../examples';
import { applyPluginTheme, attachReaderTheme, removePluginTheme } from './theme';

const file = officialExamples()[0].files.find(f => f.path === 'assets/grain.png');
const image = 'data:image/png;base64,' + file?.base64;
function paper(id = 'mori.paper'): UiPresentation {
  const light = {
    background: '#fafafa', surface: '#fffefe', text: '#102030', accent: '#003355', button: '#236766',
    buttonText: '#ffffff', image: 'assets/grain.png',
  };
  return {
    id, name: '纸页', assets: { 'assets/grain.png': image },
    view: { panels: [], shortcuts: [], buttons: [],
      theme: { dark: { ...light, background: '#191919' }, light, radius: 14, font: 'serif' } },
  };
}
afterEach(() => {
  applyPluginTheme(null);
  document.documentElement.style.removeProperty('--mp-bg');
  isDark.value = false;
});

it('宿主与已挂载阅读器同步亮暗，自定义字号及原值始终保留', () => {
  const reader = document.implementation.createHTMLDocument('阅读器');
  const release = attachReaderTheme(reader);
  const host = document.documentElement;
  host.style.setProperty('--mp-bg', 'teal', 'important');
  reader.documentElement.style.setProperty('--fs', '20px');
  isDark.value = false;
  applyPluginTheme(paper());
  for (const doc of [document, reader]) {
    expect(doc.querySelectorAll('style[data-mori-skin]')).toHaveLength(1);
    expect(doc.documentElement.style.getPropertyValue('--mp-bg')).toBe('#fafafa');
    expect(doc.documentElement.style.getPropertyValue('--mp-image')).toContain(image);
    expect(doc.documentElement.style.getPropertyValue('--mp-font')).toContain('serif');
    expect(doc.documentElement.style.getPropertyValue('--mp-radius')).toBe('14px');
  }
  isDark.value = true;
  expect(reader.documentElement.style.getPropertyValue('--mp-bg')).toBe('#191919');
  expect(host.style.getPropertyValue('--mp-bg')).toBe('#191919');
  applyPluginTheme(null);
  expect(host.style.getPropertyValue('--mp-bg')).toBe('teal');
  expect(host.style.getPropertyPriority('--mp-bg')).toBe('important');
  expect(reader.documentElement.style.getPropertyValue('--fs')).toBe('20px');
  for (const doc of [document,reader]) expect(doc.querySelector('style[data-mori-skin]')).toBeNull();
  release();
});

it('先启用主题再进入阅读器，同一文档只有一个主题，旧主题释放不会撤掉新主题', () => {
  applyPluginTheme(paper('old.paper'));
  const reader = document.implementation.createHTMLDocument('新阅读器');
  const detach = attachReaderTheme(reader);
  expect(reader.querySelectorAll('style[data-mori-skin]')).toHaveLength(1);
  const next = paper();
  applyPluginTheme(next);
  applyPluginTheme(next);
  removePluginTheme('old.paper');
  expect(reader.querySelectorAll('style[data-mori-skin]')).toHaveLength(1);
  detach();
  expect(reader.querySelector('style[data-mori-skin]')).toBeNull();
  expect(document.querySelector('style[data-mori-skin]')).not.toBeNull();
  removePluginTheme(next.id);
  isDark.value = true;
  expect(document.querySelector('style[data-mori-skin]')).toBeNull();
  expect(document.documentElement.style.getPropertyValue('--mp-bg')).toBe('');
});

it('失效配色立即恢复，宿主样式与图片保持分开', () => {
  const invalid = paper();
  if (!invalid.view.theme) throw new Error('缺少测试主题');
  invalid.view.theme.light.surface = 'red}body{display:none}';
  isDark.value = false;
  applyPluginTheme(paper());
  expect(document.querySelector('style[data-mori-skin]')?.textContent).not.toContain(image);
  applyPluginTheme(invalid);
  expect(document.querySelector('style[data-mori-skin]')).toBeNull();
  expect(document.documentElement.style.getPropertyValue('--mp-bg')).toBe('');
});
