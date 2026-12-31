import { describe, expect, it } from 'vitest';
import type { PackageFile } from '../contract';
import { blankProject, checkFileSet, fileKind, importResource, mutateFile, readManifest, utf8Bytes } from './files';

const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRcoAAAAASUVORK5CYII=';

describe('工作台包内文件', () => {
  it('新建副本有独立标识、入口和资源清单', () => {
    const first = blankProject();
    const second = blankProject();
    expect(readManifest(first.files).id).not.toEqual(readManifest(second.files).id);
    expect(readManifest(first.files).id).toMatch(/^[a-z][a-z\d-]*\.[a-z\d-]+$/);
    expect(readManifest(first.files).assets).toEqual([]);
    expect(first.files.map(f => f.path)).toEqual(expect.arrayContaining(['manifest.json', 'main.js']));
    checkFileSet(first.files, true);
  });

  it('包路径和 MIME 均需匹配，拒绝目录逃逸、设备名和大小写重名', () => {
    for (const path of [
      'assets/../image.png', 'ui/a/b.json', '/main.js', 'assets/.secret.jpg', 'assets/a\\b.png',
      'ui/CON.json', 'locales/trailing .json ', 'C:/main.js', 'assets/a.svg', 'main.mjs',
      'assets/a.PNG', 'assets/.png', 'assets//x.png', 'assets/' + '字'.repeat(40) + '.png',
      'ui/LPT².json', 'assets/COM¹.png', 'assets/com3 .jpeg',
    ]) expect(() => fileKind(path), path).toThrow();
    expect(fileKind('assets/纸间/墨 迹.png')).toBe('image/png');
    expect(fileKind('locales/zh-CN.json')).toBe('text');
    const bad = [...blankProject().files, { path: 'ui/a.json', text: '{}' }, { path: 'ui/A.json', text: '{}' }];
    expect(() => checkFileSet(bad)).toThrow(/重名|重复/);
    expect(() => checkFileSet([...blankProject().files, { path: 'assets/a.png', base64: btoa('SVG') }])).toThrow();
    expect(() => checkFileSet([...blankProject().files, { path: 'assets/a.png', text: 'x' }])).toThrow();
    expect(() => checkFileSet([...blankProject().files,
      { path: 'assets/A.png', base64: png }, { path: 'assets/a.png/other.png', base64: png },
    ])).toThrow(/目录/);
    expect(() => checkFileSet([...blankProject().files, { path: 'README.md', text: 'a\0b' }], true)).toThrow(/空字节/);
  });

  it('添加、改名、删除资源同步调整清单，旧版不变，不能删除主文件', async () => {
    const start = blankProject().files;
    const raw = Uint8Array.from(atob(png), x => x.charCodeAt(0));
    const added = await importResource(start, 'assets/一.png', raw);
    expect(readManifest(added).assets).toEqual(['assets/一.png']);
    expect(readManifest(start).assets).toEqual([]);
    const moved = mutateFile(added, 'assets/一.png', { path: 'assets/二.png', base64: png });
    expect(readManifest(moved).assets).toEqual(['assets/二.png']);
    expect(readManifest(mutateFile(moved, 'assets/二.png', null)).assets).toEqual([]);
    expect(() => mutateFile(start, 'main.js', null)).toThrow();
    expect(() => mutateFile(start, 'manifest.json', { path: 'README.md', text: '' })).toThrow();
    expect(() => mutateFile(added, null, { path: 'assets/一.png', base64: png })).toThrow();
    await expect(importResource(start, 'assets/photo.jpg', raw)).rejects.toThrow();
    await expect(importResource(start, 'assets/huge.wav', new Uint8Array(2 * 1024 * 1024 + 1))).rejects.toThrow();
  });

  it('中途可保存无效 JSON 草稿，检查和提案必须严格，长度按 UTF-8', () => {
    const base = blankProject().files;
    const broken: PackageFile[] = base.map(f => f.path === 'manifest.json' ? { path: f.path, text: '{' } : f);
    expect(() => checkFileSet(broken)).not.toThrow();
    expect(() => checkFileSet(broken, true)).toThrow(/manifest/);
    const noAssets = [...base, { path: 'assets/music.png', base64: png }];
    expect(() => checkFileSet(noAssets, true)).toThrow(/资源/);
    expect(utf8Bytes('森屿')).toBe(6);
    expect(() => checkFileSet([...base, { path: 'README.md', text: '屿'.repeat(90_000) }])).toThrow();
    expect(() => checkFileSet([...base, ...Array.from({ length: 64 }, (_, i) =>
      ({ path: 'ui/' + i + '.json', text: '{}' }))])).toThrow(/64/);
  });
});
