import { expect, it, vi } from 'vitest';
import type { PluginManifest, RunResult } from './contract';
import { officialExamples } from './examples';
import { createStudioHost } from './studioHost';
import { pluginApi } from './api';
import { saveBinaryFile } from '../exportFile';

vi.mock('../exportFile', () => ({ saveBinaryFile: vi.fn() }));
vi.mock('./api', () => ({ pluginApi: {
  inspect: vi.fn(), pack: vi.fn(), preview: vi.fn(), install: vi.fn(), run: vi.fn(),
} }));
vi.mock('./model', () => ({ proposeEdits: vi.fn() }));

const manifest: PluginManifest = {
  apiVersion: 1, name: 'Test', id: 'test.one', minHostVersion: '0.5.5', version: '1.0.0', author: 'Author',
  types: ['panel'], entry: 'main.js', assets: [], permissions: ['chat.read', 'ui', 'events', 'settings'],
  settings: { go: { type: 'boolean', default: false, label: '开启' } },
};
const files = [{ path: 'manifest.json', text: JSON.stringify(manifest) }, { path: 'main.js', text: 'demo' }];
const preview: RunResult = { revision: 'preview', elapsedMs: 0, logs: [], storage: {},
  actions: [{ type: 'ui.toast', text: '模拟' }], subscriptions: ['session'], view: { panels: [], buttons: [], shortcuts: [] } };
const inspect = vi.mocked(pluginApi.inspect);
const mockRun = vi.mocked(pluginApi.preview);
const editor = (live = () => true) => createStudioHost('a', live, vi.fn());

it('模拟角色、会话、消息只在本工程延续，重置后清空，未知能力不取真实数据', async () => {
  const host = editor();
  mockRun.mockResolvedValue(preview);
  inspect.mockResolvedValue({ manifest, files, digest: 'a' });
  await host.preview({ files, event: { type: 'start' } });
  await host.preview({ files, storage: {}, event: { type: 'session' } });
  await host.preview({ files, storage: {}, event: { type: 'message' } });
  await host.preview({ files, storage: {}, event: { type: 'action', id: 'x' }, appearance: { dark: true, mobile: false } });
  await host.preview({ files, event: { type: 'start' } });
  const [a, b, c, d, e] = mockRun.mock.calls.map(row => row[2]);
  expect(a.session?.id).toBeTruthy();
  expect(a.session?.id).not.toEqual(b.session?.id);
  expect(d.session).toEqual(b.session);
  expect(c.messages?.length).toBe((b.messages?.length ?? 0) + 1);
  expect(d.messages).toEqual(c.messages);
  expect(d.appearance.dark).toBe(true);
  expect(e.session).toEqual(a.session);
  expect(d.character).toBeUndefined();
  expect(d.memories).toBeUndefined();
  expect(mockRun.mock.calls[0][4]).toEqual({ go: false });
  expect(pluginApi.run).not.toHaveBeenCalled();
  expect(pluginApi.install).not.toHaveBeenCalled();
});

it('拒绝真实回执、包摘要错位和切库后迟到的操作', async () => {
  const host = editor();
  mockRun.mockResolvedValueOnce({ ...preview, revision: 'live' });
  await expect(host.preview({ files, event: { type: 'start' } })).rejects.toThrow();
  vi.mocked(pluginApi.pack).mockResolvedValue({ archive: 'UEsDBA==', digest: 'b' });
  await expect(host.pack(files)).rejects.toThrow();
  expect(saveBinaryFile).not.toHaveBeenCalled();
  await expect(editor(() => false).install(files)).rejects.toThrow();
});

it('打包使用审核过的标识、版本和统一跨端保存渠道，明确反馈取消', async () => {
  const host = editor();
  vi.mocked(pluginApi.pack).mockResolvedValue({ archive: 'UEsDBA==', digest: 'a' });
  vi.mocked(saveBinaryFile).mockResolvedValue({ saved: false, fileName: 'cancelled', via: 'dialog', locationLabel: '' });
  await expect(host.pack(files)).rejects.toThrow(/取消/);
  expect(vi.mocked(saveBinaryFile).mock.calls[0][0]).toBe('test.one-1.0.0.moriplugin');
});

it('预览复用刚检查的同内容副本，文件改变立即失效，执行仍交给隔离服务', async () => {
  const host = editor();
  inspect.mockClear();
  inspect.mockResolvedValue({ manifest, files, digest: 'a' });
  await host.inspect(files);
  await host.preview({ files: files.map(f => ({ ...f })), event: { type: 'start' } });
  expect(inspect).toHaveBeenCalledTimes(1);
  await host.preview({ files: [files[0], { ...files[1], text: 'new' }], event: { type: 'start' } });
  expect(inspect).toHaveBeenCalledTimes(2);
});

it('工作台只列示例摘要，按需逐个取得与打包源一致的完整独立副本', async () => {
  const catalog = editor().examples;
  const canonical = officialExamples();
  expect(catalog.map(({ id, name, summary }) => ({ id, name, summary })))
    .toEqual(canonical.map(({ id, name, summary }) => ({ id, name, summary })));
  for (const entry of catalog) {
    expect(entry).not.toHaveProperty('files');
    if (!('load' in entry)) throw new Error('示例目录提前展开');
    const first = await entry.load();
    const expected = canonical.find(item => item.id === entry.id);
    expect(first).toEqual(expected);
    first.files[0].text = '';
    first.files.length = 0;
    expect(await entry.load()).toEqual(expected);
  }
});
