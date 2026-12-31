import { expect, it } from 'vitest';
import type { UiPresentation } from '../contract';
import { imageOf, paletteVars, availableButtons } from './appearance';

const png = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=';
function fixture(): UiPresentation {
  const palette = {
    background: '#eeeeee', surface: '#ffffff', text: '#222222', accent: '#997744',
    button: '#665544', buttonText: '#ffffff', image: 'assets/one.png',
  };
  return { id: 'mori.inspect', name: '外观', assets: { 'assets/one.png': png },
    view: { panels: [], shortcuts: [], buttons: [], theme: { light: palette, dark: palette, font: 'serif' } } };
}

it('图片只从本包中按位图名称、类型和内容头部取用', () => {
  const item = fixture();
  expect(imageOf(item,'assets/one.png')).toBe(png);
  for (const path of ['other.png', 'assets/../one.png', 'assets/a.png#b.png', 'assets/one.jpg', 'https://invalid.test/one.png']) {
    item.assets[path] = png;
    expect(imageOf(item, path)).toBeUndefined();
  }
  for (const body of ['data:image/svg+xml;base64,PHN2Zz4=', 'data:image/png;base64,PHN2Zz4=', 'https://invalid.test', png + ')']) {
    item.assets['assets/one.png'] = body;
    expect(imageOf(item,'assets/one.png')).toBeUndefined();
  }
  item.assets = Object.create({ 'assets/one.png': png });
  expect(imageOf(item,'assets/one.png')).toBeUndefined();
});

it('主题样式只接受六位颜色、预设字体和范围内的整数半径', () => {
  const item = fixture();
  if (!item.view.theme) throw new Error('测试缺失主题');
  const theme = item.view.theme;
  for (const radius of [0, 32, 7.5, -1, 33]) {
    theme.radius = radius;
    expect(paletteVars(item,true)['--mp-radius']).toBe([0,32].includes(radius) ? String(radius) + 'px' : '10px');
  }
  theme.dark.background = '#abc';
  expect(paletteVars(item,true)).toEqual({});
  theme.dark.background = '#abcabc';
  Object.assign(theme, { font: 'constructor' });
  expect(paletteVars(item,true)).toEqual({});
});

it('同一插件同一动作仅保留独立按钮，弹窗只展示当前面板操作', () => {
  const item = fixture();
  item.view.buttons.push({ id: 'enter', label: '进入' });
  item.view.shortcuts.push({ id: 'enter', label: '重复' });
  expect(availableButtons(item)).toEqual(item.view.buttons);
  expect(availableButtons(item, { id: 'info', title: '说明', text: '' })).toEqual([]);
});
