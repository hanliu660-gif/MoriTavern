import { beforeEach, expect, it, vi } from 'vitest';
import type { PluginInfo, PluginLibrary } from './contract';
import { pluginApi, targetOf } from './api';
import { askConfirm } from '../composables/useFeedback';
import { createManagement } from './management';

vi.mock('../composables/useFeedback', () => ({ askConfirm: vi.fn(), showToast: vi.fn() }));
vi.mock('./api', async orig => ({ ...await orig<typeof import('./api')>(), pluginApi: {
  inspect: vi.fn(), pack: vi.fn(), install: vi.fn(), library: vi.fn(), enable: vi.fn(), disable: vi.fn(),
  safeMode: vi.fn(), rollback: vi.fn(), uninstall: vi.fn(), saveSettings: vi.fn(), source: vi.fn(), exportData: vi.fn(),
} }));
const ask = vi.mocked(askConfirm);
const api = vi.mocked(pluginApi);
const item = (id = 'a.a', revision = 'r'): PluginInfo => ({
  manifest: { id, apiVersion: 1, name: '书签', author: '作者', minHostVersion: '0.5.5', version: '1.0.0',
    entry: 'main.js', assets: [], settings: {}, permissions: ['theme'], types: ['theme'] },
  settings: {}, digest: '01', previous: null, failures: 0, lastError: null, revision, enabled: false,
});
const runtime = { clear: vi.fn(), stop: vi.fn(), sync: vi.fn(), click: vi.fn(), emit: vi.fn() };
const lib = (...items: PluginInfo[]): PluginLibrary => ({ libraryId: 'lib', safeMode: false, items, retained: [] });
const target = targetOf('lib', item());

async function open(library: PluginLibrary) {
  api.library.mockResolvedValue(library);
  const m = createManagement(runtime, () => false);
  await m.refresh();
  return m;
}
beforeEach(() => {
  vi.clearAllMocks();
  ask.mockReset().mockResolvedValue(true);
  api.inspect.mockResolvedValue({ manifest: item().manifest, digest: '01', files: [] });
  api.pack.mockResolvedValue({ digest: '01', archive: 'zip' });
});

it('首装先检查与确认，安装后保持停用，双击安装只提交一份', async () => {
  const initial = lib();
  const m = await open(initial);
  api.install.mockImplementationOnce(async () => { api.library.mockResolvedValue(lib(item())); return item(); });
  ask.mockResolvedValueOnce(false);
  expect(await m.install({ files: [] })).toBe(false);
  expect(api.install).not.toHaveBeenCalled();
  await Promise.all([m.install({ files: [] }), m.install({ files: [] })]);
  expect(api.install).toHaveBeenCalledOnce();
  expect(api.install).toHaveBeenCalledWith('lib', { archive: 'zip', digest: '01' }, null, false);
  expect(m.library.value?.items[0].enabled).toBe(false);
  expect(api.enable).not.toHaveBeenCalled();
});

it('已有同名封存数据必须再次授权，拒绝时不动数据，接受后附上保留代次', async () => {
  const m = await open({ ...lib(), retained: [{ id: 'a.a', revision: 'kept' }] });
  ask.mockResolvedValueOnce(true).mockResolvedValueOnce(false);
  expect(await m.install({ archive: 'zip' })).toBe(false);
  expect(api.install).not.toHaveBeenCalled();
  await m.install({ archive: 'zip' });
  expect(api.install).toHaveBeenCalledWith('lib', { archive: 'zip', digest: '01' }, 'kept', true);
  expect(api.uninstall).not.toHaveBeenCalled();
});
it('升级显示作者变化，拒绝同版本，回退不自动启用', async () => {
  const installed = item();
  const m = await open(lib(installed));
  await expect(m.install({ archive: 'zip' })).rejects.toThrow(/版本/);
  const manifest = { ...installed.manifest, author: '新作者', version: '1.2.0' };
  api.inspect.mockResolvedValueOnce({ manifest, digest: '01', files: [] });
  await m.install({ archive: 'zip' });
  expect(JSON.stringify(ask.mock.calls)).toContain('新作者');
  expect(api.install).toHaveBeenCalledWith('lib', { archive: 'zip', digest: '01' }, 'r', false);
  const next = { ...installed, previous: installed.manifest, manifest, revision: 'rev2' };
  api.library.mockResolvedValue(lib(next));
  await m.refresh();
  await m.rollback(next);
  expect(api.rollback).toHaveBeenCalledWith(targetOf('lib', next));
  expect(api.enable).not.toHaveBeenCalled();
});
it('主题互斥二次确认，停用失败或中止不误启用新主题', async () => {
  const other = { ...item('z.z'), enabled: true };
  const m = await open(lib(item(), other));
  ask.mockResolvedValueOnce(true).mockResolvedValueOnce(false);
  expect(await m.enable(item())).toBe(false);
  expect(api.disable).not.toHaveBeenCalled();
  api.disable.mockRejectedValueOnce(new Error('停用失败'));
  await expect(m.enable(item())).rejects.toThrow(/失败/);
  expect(api.enable).not.toHaveBeenCalled();
  await m.enable(item());
  expect(api.disable).toHaveBeenCalledWith(targetOf('lib', other));
  expect(api.enable).toHaveBeenCalledWith(target, ['theme']);
});
it('删除私有数据再确认，停用与默认卸载只作用于目标代次', async () => {
  const active = { ...item(), enabled: true };
  const m = await open(lib(active));
  await m.disable(active);
  expect(api.disable).toHaveBeenCalledWith(target);
  await m.uninstall(active, false);
  expect(api.uninstall).toHaveBeenCalledWith(target, false);
  ask.mockResolvedValueOnce(true).mockResolvedValueOnce(false);
  expect(await m.uninstall(active, true)).toBe(false);
  expect(api.uninstall).toHaveBeenCalledTimes(1);
  await expect(m.uninstall(item('a.a', 'stale'), true)).rejects.toThrow();
});
it('进入安全模式立即撤销运行中界面，退出不自动授予旧能力，切库后拒绝旧控件', async () => {
  const m = await open(lib(item()));
  api.safeMode.mockResolvedValueOnce({ ...lib(item()), safeMode: true });
  api.library.mockResolvedValue({ ...lib(item()), safeMode: true });
  await m.toggleSafeMode();
  expect(runtime.clear).toHaveBeenCalled();
  expect(api.safeMode).toHaveBeenCalledWith('lib', true, false);
  await expect(m.enable(item())).rejects.toThrow(/安全模式/);
  api.library.mockResolvedValue({ ...lib(), libraryId: 'other' });
  await m.refresh();
  await expect(m.saveSettings(item(), {})).rejects.toThrow();
  expect(api.saveSettings).not.toHaveBeenCalled();
  expect(api.enable).not.toHaveBeenCalled();
});

it('切库、卸载时丢弃旧请求，读取失败时保留重试机会', async () => {
  const m = await open(lib(item()));
  api.library.mockRejectedValueOnce(new Error('读取失败'));
  await m.refresh();
  expect(m.error.value).toContain('读取失败');
  expect(m.library.value).toBeNull();
  await m.refresh();
  expect(m.library.value?.libraryId).toBe('lib');
  ask.mockImplementationOnce(async () => { m.close(); return true; });
  await expect(m.enable(item())).rejects.toThrow();
  expect(api.enable).not.toHaveBeenCalled();
});

it('插件版本的大整数分段保留完整精度', async () => {
  const old = item();
  old.manifest.version = '9007199254740992.0.0';
  const m = await open(lib(old));
  api.inspect.mockResolvedValueOnce({ files: [], digest: '02', manifest: { ...old.manifest, version: '9007199254740993.0.0' } });
  expect(await m.install({ archive: 'z' })).toBe(true);
  expect(api.install).toHaveBeenCalledOnce();
});
