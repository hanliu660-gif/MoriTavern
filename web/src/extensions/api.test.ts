import { beforeEach, expect, it, vi } from 'vitest';
import { request } from '../api/client';
import { pluginApi, targetOf } from './api';
import { archiveBytes, encodeBytes } from './binary';

vi.mock('../api/client', () => ({ request: vi.fn() }));
const api = vi.mocked(request);
beforeEach(() => { api.mockReset(); });

it('管理操作始终附带资料库、标识和代次，授权按清单逐项传入', async () => {
  const target = targetOf('a', { id: 'b.demo', revision: 'v1' });
  await pluginApi.library();
  await pluginApi.enable(target, ['ui', 'storage']);
  await pluginApi.rollback(target);
  await pluginApi.saveSettings(target, { on: true });
  await pluginApi.disable(target);
  await pluginApi.uninstall(target, false);
  await pluginApi.exportData(target);
  await pluginApi.source(target);
  await pluginApi.safeMode('a', true, false);
  expect(api.mock.calls[0]).toEqual(['/mori/v1/library', { cache: 'no-store' }]);
  expect(api.mock.calls.slice(1).map(([url, o]) => [url, o?.method, JSON.parse(String(o?.body))])).toEqual([
    ['/mori/v1/enable', 'POST', { libraryId: 'a', id: 'b.demo', revision: 'v1', permissions: ['ui', 'storage'] }],
    ['/mori/v1/rollback', 'POST', target], ['/mori/v1/settings', 'POST', { ...target, settings: { on: true } }],
    ['/mori/v1/disable', 'POST', target], ['/mori/v1/uninstall', 'POST', { ...target, deleteData: false }],
    ['/mori/v1/export-data', 'POST', target], ['/mori/v1/source', 'POST', target],
    ['/mori/v1/safe-mode', 'POST', { libraryId: 'a', enabled: true, expectedSafeMode: false }],
  ]);
});

it('检查、打包、安装、模拟、真实执行各有独立请求，禁止注入存储与主机信息', async () => {
  const target = { libraryId: 'lib', id: 'x.y', revision: 'r' };
  const files = [{ path: 'main.js', text: 'hello' }];
  const packed = { archive: 'a', digest: 'd' };
  const context = { appearance: { dark: false, mobile: true, theme: 'wood' } };
  const event = { type: 'start' } as const;
  await pluginApi.inspect({ files });
  await pluginApi.inspect({ archive: 'a' });
  await pluginApi.pack(files);
  await pluginApi.install('lib', packed, null, false);
  await pluginApi.install('lib', packed, 'r', true);
  await pluginApi.preview(files, event, context, {}, {});
  await pluginApi.run(target, event, context);
  expect(api.mock.calls.map(([url, o]) => [url, JSON.parse(String(o?.body))])).toEqual([
    ['/mori/v1/inspect', { files }], ['/mori/v1/inspect', { archive: 'a' }],
    ['/mori/v1/pack', { files }],
    ['/mori/v1/install', { ...packed, libraryId: 'lib', expectedRevision: null, reuseData: false }],
    ['/mori/v1/install', { ...packed, libraryId: 'lib', expectedRevision: 'r', reuseData: true }],
    ['/mori/v1/preview', { files, event, context, storage: {}, settings: {} }],
    ['/mori/v1/run', { ...target, event, context }],
  ]);
});

it('二进制往返不损失跨块数据，过大和损坏的包不给保存', () => {
  const bytes = Uint8Array.from({ length: 170006 }, (_, i) => i % 256);
  bytes.set([80, 75, 3, 4]);
  expect(archiveBytes(encodeBytes(bytes))).toEqual(bytes);
  expect(() => archiveBytes('YXNk')).toThrow();
  expect(() => archiveBytes(' ')).toThrow();
  expect(() => archiveBytes('a'.repeat(10 * 1024 * 1024))).toThrow();
});
