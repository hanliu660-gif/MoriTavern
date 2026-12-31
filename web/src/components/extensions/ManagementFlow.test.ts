// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { pluginApi } from '../../extensions/api';
import { createPluginBridge, PLUGINS } from '../../extensions/bootstrap';
import type { PluginInfo } from '../../extensions/contract';
import ExtensionManager from './ExtensionManager.vue';
import StudioRoom from './StudioRoom.vue';

const guard = vi.hoisted(() => vi.fn());
vi.mock('./studio/PluginStudio.vue', () => ({
  default: { template: '<section>工作台内容</section>', setup(_: unknown, context: { expose: (x: object) => void }) {
    context.expose({ requestClose: guard });
  } },
}));
vi.mock('../../extensions/api', async original => ({ ...await original<typeof import('../../extensions/api')>(), pluginApi: {
  library: vi.fn(), uninstall: vi.fn(), saveSettings: vi.fn(), source: vi.fn(),
} }));
const api = vi.mocked(pluginApi);
const item: PluginInfo = {
  manifest: { apiVersion: 1, id: 'mori.a', author: '作者', version: '1.0.0', minHostVersion: '0.5.5',
    entry: 'main.js', name: '语句摘录', assets: [], types: ['story'], permissions: ['settings'], settings: {
      greeting: { type: 'text', label: '开场', default: '早安' },
      on: { type: 'boolean', label: '开启', default: true },
      scheme: { type: 'select', label: '偏好', default: 'A', options: ['A', 'B'] },
      count: { type: 'number', label: '数量', min: 1, max: 5, default: 2 },
    } },
  revision: 'r', digest: 'd', failures: 0, lastError: null, previous: null, enabled: false,
  settings: { greeting: '早安', on: true, scheme: 'A', count: 2 },
};
beforeEach(() => {
  setActivePinia(createPinia());
  vi.clearAllMocks();
  api.library.mockResolvedValue({ libraryId: 'lib', safeMode: false, retained: [], items: [item] });
});
async function open() {
  const bridge = createPluginBridge(useAppStore());
  await bridge.ensure();
  const options = { global: { provide: { [PLUGINS as symbol]: bridge } }, attachTo: document.body };
  const view = mount(ExtensionManager, options);
  await flushPromises();
  return { view, bridge, options };
}
it('真正的入口、四类设置、取消及保存，按插件代次发送整表', async () => {
  const { view, bridge } = await open();
  expect(view.text()).toContain('语句摘录');
  expect(view.text()).toContain('导入插件');
  expect(view.text()).toContain('制作插件');
  await view.get('[data-configure]').trigger('click');
  await view.get('input[type=text]').setValue('新开场');
  await view.get('[data-reset]').trigger('click');
  expect(api.saveSettings).not.toHaveBeenCalled();
  expect((view.get('input[type=text]').element as HTMLInputElement).value).toBe('早安');
  await view.get('input[type=number]').setValue(4);
  await view.get('select').setValue('B');
  await view.get('form').trigger('submit');
  await flushPromises();
  expect(api.saveSettings).toHaveBeenCalledWith({ libraryId: 'lib', id: 'mori.a', revision: 'r' },
    { greeting: '早安', count: 4, scheme: 'B', on: true });
  view.unmount();
  bridge.release();
});
it('父页和系统返回都等待草稿离开确认，拒绝时留在工作台', async () => {
  const { view, bridge, options } = await open();
  await view.get('[data-studio]').trigger('click');
  await vi.waitFor(() => expect(bridge.editor.value).toBeDefined());
  const room = mount(StudioRoom, options);
  await vi.waitFor(() => expect(room.text()).toContain('工作台内容'));
  guard.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  await room.get('[data-studio-back]').trigger('click');
  await flushPromises();
  expect(bridge.editor.value).toBeDefined();
  expect(await bridge.leaveEditor()).toBe(true);
  expect(bridge.editor.value).toBeUndefined();
  room.unmount();
  view.unmount();
  bridge.release();
});

it('刷新失败、恢复或启用代次变化时保留同包设置草稿，另一处写入同字段必须确认', async () => {
  const { view, bridge } = await open();
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
  await view.get('[data-configure]').trigger('click');
  await view.get('input[type=text]').setValue('暂存文字');
  const host = await bridge.ensure();
  api.library.mockRejectedValueOnce(new Error('临时断开'));
  await host.refresh();
  await flushPromises();
  expect(view.text()).toContain('临时断开');
  api.library.mockResolvedValue({ libraryId: 'lib', safeMode: false, retained: [], items: [{ ...item, revision: 'r2' }] });
  await host.refresh();
  await flushPromises();
  const text = () => (view.get('input[type=text]').element as HTMLInputElement).value;
  expect(text()).toBe('暂存文字');
  const settings = { ...item.settings, greeting: '另一个窗口', count: 3 };
  api.library.mockResolvedValue({ libraryId: 'lib', safeMode: false, retained: [], items: [{ ...item, revision: 'r3', settings }] });
  await host.refresh();
  await flushPromises();
  expect(text()).toBe('暂存文字');
  expect((view.get('input[type=number]').element as HTMLInputElement).value).toBe('3');
  await view.get('form').trigger('submit');
  await flushPromises();
  expect(confirm).toHaveBeenCalled();
  expect(api.saveSettings).not.toHaveBeenCalled();
  confirm.mockRestore();
  view.unmount();
  bridge.release();
});
