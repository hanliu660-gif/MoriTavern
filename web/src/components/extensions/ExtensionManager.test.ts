// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { PLUGINS, createPluginBridge } from '../../extensions/bootstrap';
import { pluginApi } from '../../extensions/api';
import ExtensionManager from './ExtensionManager.vue';

it('新库的扩展管理保留独立的安装列表与可读空态', async () => {
  setActivePinia(createPinia());
  const list = vi.spyOn(pluginApi, 'library').mockResolvedValue({ libraryId: 'lib', safeMode: false, items: [], retained: [] });
  const bridge = createPluginBridge(useAppStore());
  const view = mount(ExtensionManager, { global: { provide: { [PLUGINS as symbol]: bridge } } });
  expect(view.text()).toContain('正在读取插件列表');
  await bridge.ensure();
  await flushPromises();
  const region = view.get('[aria-label="扩展管理"]');
  expect(region.text()).toContain('已安装插件');
  expect(region.text()).toMatch(/没有.*插件/);
  expect(region.text()).not.toMatch(/工具插件|任务工作台/);
  expect(list).toHaveBeenCalledTimes(1);
  expect(region.text()).toContain('导入插件');
  expect(region.text()).toContain('制作插件');
  view.unmount();
  bridge.release();
  list.mockRestore();
});
