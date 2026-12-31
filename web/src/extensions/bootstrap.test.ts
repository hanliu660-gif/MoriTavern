// @vitest-environment happy-dom
import { expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { createPluginBridge } from './bootstrap';
import { pluginApi } from './api';
import { useAppStore } from '../store';
import * as hosts from './host';

it('空库不初始化运行界面，手动打开只加载一次，销毁后不再重开', async () => {
  setActivePinia(createPinia());
  const create = vi.spyOn(hosts, 'createPluginHost');
  const bridge = createPluginBridge(useAppStore());
  const probe = vi.spyOn(pluginApi, 'library').mockResolvedValue({ libraryId: 'library', items: [], retained: [], safeMode: false });
  await bridge.afterReady();
  expect(create).not.toHaveBeenCalled();
  const [model, again] = await Promise.all([bridge.ensure(), bridge.ensure()]);
  expect(model).toBe(again);
  expect(create).toHaveBeenCalledTimes(1);
  expect(probe).toHaveBeenCalledTimes(2);
  const close = vi.spyOn(model, 'close');
  bridge.release();
  expect(close).toHaveBeenCalledOnce();
  await expect(bridge.ensure()).rejects.toThrow();
  vi.restoreAllMocks();
});
