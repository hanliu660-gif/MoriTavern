// @vitest-environment jsdom
import { IDBFactory } from 'fake-indexeddb';
import { createPinia, setActivePinia } from 'pinia';
import { defineComponent, h, nextTick } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useAppStore } from '../../../store';
import { createPluginBridge, PLUGINS } from '../../../extensions/bootstrap';
import { requestTopDialogClose } from '../../../composables/useDialogFocus';
import { pickPluginMedia } from '../../../extensions/picker';
import { draftBook } from '../../../extensions/studio/drafts';
import { blankProject } from '../../../extensions/studio/files';
import ExtensionManager from '../ExtensionManager.vue';
import PluginMediaPicker from '../picker/PluginMediaPicker.vue';
import StudioRoom from '../StudioRoom.vue';
import PluginStudio from './PluginStudio.vue';

vi.mock('../../../extensions/api', async original => ({
  ...await original<typeof import('../../../extensions/api')>(),
  pluginApi: {
    library: vi.fn(async () => ({ libraryId: 'synthetic', safeMode: false, retained: [], items: [] })),
  },
}));

beforeEach(() => {
  vi.stubGlobal('indexedDB', new IDBFactory());
  setActivePinia(createPinia());
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function open() {
  const bridge = createPluginBridge(useAppStore());
  await bridge.ensure();
  const shell = mount(defineComponent({
    setup() {
      return () => h('div', [
        h(ExtensionManager),
        ...(bridge.editor.value ? [h(StudioRoom)] : []),
        h(PluginMediaPicker),
      ]);
    },
  }), { attachTo: document.body, global: { provide: { [PLUGINS as symbol]: bridge } } });
  const close = () => { shell.unmount(); bridge.release(); };
  await flushPromises();
  const click = async (name: string) => {
    const button = shell.findAll('button').find(el => (el.attributes('aria-label') ?? el.text()).trim() === name);
    if (!button) throw new Error('缺少操作 ' + name);
    await button.trigger('click');
  };
  async function launch() {
    await shell.get('[data-studio]').trigger('click');
    await vi.waitFor(() => expect(shell.findComponent(PluginStudio).exists()).toBe(true));
    await flushPromises();
  }
  const editor = () => shell.get<HTMLTextAreaElement>('[aria-label="文件正文"]');
  return { shell, bridge, launch, editor, click, close };
}

it('真实扩展管理和工作台之间返回，重复返回不重入，保存失败原地保留，重试后能从入口重新打开', async () => {
  const { shell, bridge, editor, launch, click, close } = await open();
  try {
    await launch();
    await click('新建空白插件');
    await vi.waitFor(() => expect(shell.find('[aria-label="文件正文"]').exists()).toBe(true));
    await editor().setValue('const typed = 33;');
    await shell.get('[aria-label="草稿名称"]').setValue('小路');
    await shell.get('[data-studio-back]').trigger('click');
    expect(shell.get('[role="alertdialog"]').text()).toContain('未保存');
    expect(await bridge.leaveEditor()).toBe(false);
    expect(requestTopDialogClose()).toBe(true);
    await flushPromises();
    expect(shell.find('[role="alertdialog"]').exists()).toBe(false);
    expect(editor().element.value).toBe('const typed = 33;');
    vi.spyOn(indexedDB, 'open').mockImplementationOnce(() => { throw new Error('暂时无法写入'); });
    expect(requestTopDialogClose()).toBe(true);
    await nextTick();
    await click('保存并离开');
    await vi.waitFor(() => expect(shell.text()).toContain('暂时无法写入'));
    expect(editor().element.value).toBe('const typed = 33;');
    await click('返回扩展管理');
    await click('保存并离开');
    await vi.waitFor(() => expect(bridge.editor.value === undefined).toBe(true));
    expect(await draftBook('synthetic').list()).toHaveLength(1);
    await launch();
    await vi.waitFor(() => expect(shell.find('[aria-label="打开草稿 小路"]').exists()).toBe(true));
    await click('打开草稿 小路');
    await vi.waitFor(() => expect(editor().element.value).toBe('const typed = 33;'));
    await click('返回扩展管理');
    await flushPromises();
    expect(shell.findComponent(StudioRoom).exists()).toBe(false);
  } finally { close(); }
});

it('媒体请求和确认层逐层响应返回，已安装传入的副本及已有本机草稿均不会被静默替换', async () => {
  const { bridge, shell, editor, click, close } = await open();
  try {
    const sample = blankProject();
    const saved = { ...blankProject(), instruction: '', history: [] };
    await draftBook('synthetic').save('id', null, saved, '版本一');
    await bridge.openEditor(sample);
    await vi.waitFor(() => expect(shell.find('[aria-label="文件正文"]').exists()).toBe(true));
    await vi.waitFor(() => expect(shell.findComponent(PluginStudio).exists()).toBe(true));
    await editor().setValue('const copy = true;');
    const shared = pickPluginMedia('示例插件', 'image', new AbortController().signal);
    await nextTick();
    expect(shell.text()).toContain('交给插件');
    expect(requestTopDialogClose()).toBe(true);
    expect(await shared).toBeNull();
    await flushPromises();
    expect(editor().element.value).toBe('const copy = true;');
    expect(shell.find('[role="alertdialog"]').exists()).toBe(false);
    expect(requestTopDialogClose()).toBe(true);
    await nextTick();
    await click('保存并离开');
    await vi.waitFor(() => expect(bridge.editor.value === undefined).toBe(true));
    expect(await draftBook('synthetic').list()).toHaveLength(2);
    expect((await draftBook('synthetic').load('id')).work).toEqual(saved);
    expect(sample.files.find(f => f.path === 'main.js')?.text).not.toContain('const copy');
  } finally { close(); }
});
