// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import { useAppStore } from '../store';
import { pluginApi } from './api';
import { createPluginHost } from './host';
import { safeModeActive } from '../composables/useSafeMode';
import { pluginAccess } from './presentation/ui';
import { pickPluginMedia } from './picker';
import { runModel } from './model';
import type { PluginInfo, RunResult } from './contract';

vi.mock('./api', async original => ({ ...await original<typeof import('./api')>(), pluginApi: { run: vi.fn(), library: vi.fn() } }));
vi.mock('./model', () => ({ runModel: vi.fn() }));
vi.mock('./picker', () => ({ pickPluginMedia: vi.fn() }));

const item: PluginInfo = {
  manifest: { apiVersion: 1, id: 'demo.tool', name: '记事', author: 'a', version: '1.2.0', minHostVersion: '0.5.5',
    types: ['panel'], entry: 'main.js', permissions: ['ui', 'events', 'model', 'media'], settings: {}, assets: [] },
  enabled: true, digest: '01', revision: 'R', failures: 0, previous: null, lastError: null, settings: {},
};
const reply: RunResult = {
  revision: 'R', elapsedMs: 7, logs: [], storage: {}, subscriptions: ['message'], actions: [],
  view: { panels: [], shortcuts: [], buttons: [{ id: 'send', label: '试一试' }] },
};
const fake = vi.mocked(pluginApi);
beforeEach(() => {
  vi.clearAllMocks();
  setActivePinia(createPinia());
  safeModeActive.value = false;
  fake.library.mockResolvedValue({ libraryId: 'L', items: [item], retained: [], safeMode: false });
  fake.run.mockResolvedValue(reply);
});
it('全局安全模式拦截已授权插件，恢复后在退出时清除界面', async () => {
  safeModeActive.value = true;
  const host = createPluginHost(useAppStore());
  await host.refresh();
  expect(fake.run).not.toHaveBeenCalled();
  safeModeActive.value = false;
  await vi.waitFor(() => expect(pluginAccess('demo.tool')).toBeTruthy());
  expect(fake.run).toHaveBeenCalledOnce();
  safeModeActive.value = true;
  expect(pluginAccess('demo.tool')).toBeUndefined();
  host.close();
  safeModeActive.value = false;
});
it('通过真实控件调用模型和媒体，取消只返回本次拒绝，不传出错误详情', async () => {
  const host = createPluginHost(useAppStore());
  await host.refresh();
  fake.run.mockResolvedValueOnce({ ...reply, actions: [{ type: 'model.generate', prompt: '写字', maxTokens: 3 }] });
  vi.mocked(runModel).mockResolvedValueOnce('成文');
  pluginAccess('demo.tool')?.actions[0].invoke();
  await vi.waitFor(() => expect(fake.run).toHaveBeenCalledTimes(3));
  expect(fake.run.mock.calls[2][1]).toEqual({ type: 'modelResult', ok: true, text: '成文' });
  fake.run.mockResolvedValueOnce({ ...reply, actions: [{ type: 'media.pick', kind: 'audio' }] });
  vi.mocked(pickPluginMedia).mockResolvedValueOnce(null);
  pluginAccess('demo.tool')?.actions[0].invoke();
  await vi.waitFor(() => expect(fake.run).toHaveBeenCalledTimes(5));
  expect(fake.run.mock.calls[4][1]).toEqual({ type: 'mediaResult', ok: false });
  host.close();
  expect(pluginAccess('demo.tool')).toBeUndefined();
});
