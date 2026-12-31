import { describe, expect, it } from 'vitest';
import type { PackageFile, PluginManifest, PluginView } from './contract';
import { createPresentation } from './assets';

const view: PluginView = { panels: [], buttons: [], shortcuts: [] };
const manifest: PluginManifest = {
  apiVersion: 1, id: 'demo.paper', name: '纸笺', version: '1.0.0',
  author: '森屿', entry: 'main.js', minHostVersion: '0.5.5',
  types: ['panel'], permissions: ['ui'], settings: {}, assets: ['assets/icon.png'],
};
describe('插件画面仅拿到当前包登记的本地图片', () => {
  it('只映射本包图片，不把文本、未登记图片、音频或 URL 透给渲染器', () => {
    const files: PackageFile[] = [
      { path: 'main.js', text: 'mori.ui.toast("欢迎")' },
      { path: 'assets/icon.png', base64: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB' },
      { path: 'assets/other.png', base64: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB' },
      { path: 'assets/audio.wav', base64: 'UklGRg==' },
    ];
    const item = createPresentation(manifest, files, view);
    expect(item.id).toBe(manifest.id);
    expect(item.view).toEqual(view);
    expect(Object.keys(item.assets)).toEqual(['assets/icon.png']);
    expect(item.assets['assets/icon.png']).toMatch(/^data:image\/png;base64,iVBOR/);
  });
  it.each(['../icon.png', 'assets/../icon.png', 'assets/bad.svg', 'https://example.invalid/test.png',
    'assets//icon.png', 'assets/image.png?test', 'assets/.hidden.png'])('预览忽略不安全路径 %s', path => {
    const item = createPresentation({ ...manifest, assets: [path] }, [{path, base64: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB'}], view);
    expect(Object.keys(item.assets)).toEqual([]);
  });
  it('不把不匹配的内容伪装成图片', () => {
    const item = createPresentation(manifest, [{path: 'assets/icon.png',base64:'PHN2Zy8+'}], view);
    expect(Object.keys(item.assets)).toEqual([]);
  });
});

