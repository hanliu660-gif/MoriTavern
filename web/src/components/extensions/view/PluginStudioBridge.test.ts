// @vitest-environment happy-dom
import { runExample } from './exampleBridge.test-helpers';
import { IDBFactory } from 'fake-indexeddb';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { RuntimeInput } from '../../../extensions/contract';
import { officialExamples } from '../../../extensions/examples';
import { createStudioHost } from '../../../extensions/studioHost';
import { pluginApi } from '../../../extensions/api';
import { readManifest } from '../../../extensions/studio/files';
import { listQuickBarRuntimeActions } from '../../../utils/quickBar';
import PluginStudio from '../studio/PluginStudio.vue';
import PluginPreview from './PluginPreview.vue';

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

/** 只执行仓库中的两份内置源码。模拟主机绝不执行请求中携带的文件。 */
async function openExample(id: 'mori.paper' | 'mori.journal') {
  vi.stubGlobal('indexedDB', new IDBFactory());
  const host = createStudioHost('preview-only', () => true, vi.fn(async () => false));
  vi.spyOn(host, 'preview');
  vi.spyOn(host, 'install').mockRejectedValue(new Error('此场景不应安装插件'));
  vi.spyOn(host, 'propose').mockRejectedValue(new Error('此场景不应调用模型'));
  const demo = officialExamples().find(ex => ex.id === id);
  if (!demo) throw new Error('示例入口缺失');
  const manifest = readManifest(demo.files);
  vi.spyOn(pluginApi, 'inspect').mockResolvedValue({ files: demo.files, manifest, digest: 'local' });
  vi.spyOn(pluginApi, 'preview').mockImplementation(async (files, event, context, storage, settings) => {
    expect(files).toEqual(demo.files);
    const input: RuntimeInput = {
      manifest, preview: true, hostVersion: manifest.minHostVersion, event, storage, settings, context,
    };
    const result = runExample(input);
    return { ...result, elapsedMs: 2, revision: 'preview' };
  });
  const wrapper = mount(PluginStudio, { props: { host }, attachTo: document.body });
  const click = async (label: string) => {
    const button = wrapper.findAll('button').find(btn => (btn.attributes('aria-label') || btn.text()).trim() === label);
    if (!button) throw new Error('找不到操作 ' + label);
    await button.trigger('click');
  };
  try {
    await flushPromises();
    await click('打开示例 ' + demo.name);
    await vi.waitFor(() => expect(wrapper.find('.ms-code').exists()).toBe(true));
    await click('运行预览');
    await vi.waitFor(() => expect(wrapper.findComponent(PluginPreview).exists()).toBe(true));
    return { wrapper, host, click };
  } catch (e) { wrapper.unmount(); throw e; }
}

it('工作台 → 内置纸面 → 真实接口桥 → 工作台预览，底纹随包且不会覆盖已安装主题', async () => {
  const before = document.documentElement.style.cssText;
  const { wrapper, host, click } = await openExample('mori.paper');
  try {
    const sample = wrapper.get('[data-mori-sample]');
    expect(sample.attributes('style')).toContain('data:image/png;base64,');
    expect(sample.attributes('style')).toContain('#E9EFDF');
    expect(wrapper.find('[data-mori-preview-toggle]').exists()).toBe(false);
    await click('模拟夜间');
    // 工作台先切换显示色，再异步重跑入口，等待本轮模拟完成后核对两者。
    await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(2));
    await flushPromises();
    expect(sample.attributes('style')).toContain('#102426');
    expect(vi.mocked(host.preview).mock.calls[1][0].appearance?.dark).toBe(true);
    expect(document.documentElement.style.cssText).toBe(before);
    expect(host.install).not.toHaveBeenCalled();
  } finally { wrapper.unmount(); }
});

it('工作台 → 内置札记 → 真实接口桥 → 弹窗与摘录回传仅留在预览，重置后恢复初始状态', async () => {
  const before = listQuickBarRuntimeActions();
  const { wrapper, host, click } = await openExample('mori.journal');
  const sample = () => wrapper.getComponent(PluginPreview);
  try {
    expect(sample().text()).toContain('2 条');
    await sample().get('[data-mori-action="open"]').trigger('click');
    await vi.waitFor(() => expect(sample().findAll('[data-mori-action="mark"]')).toHaveLength(2));
    await sample().findAll('[data-mori-action="mark"]')[1].trigger('click');
    await vi.waitFor(() => expect(sample().text()).toContain('我的摘录'));
    await click('模拟新消息');
    await vi.waitFor(() => expect(host.preview).toHaveBeenCalledTimes(4));
    await flushPromises();
    expect(sample().text()).toContain('3 条');
    expect(sample().text()).toContain('我的摘录');
    await click('模拟切换会话');
    await vi.waitFor(() => expect(sample().text()).not.toContain('我的摘录'));
    const calls = vi.mocked(pluginApi.preview).mock.calls;
    const other = calls.at(-1)?.[2].session?.id;
    expect(other).toBeTruthy();
    expect(other).not.toBe(calls[0][2].session?.id);
    await sample().get('[data-mori-action="mark"]').trigger('click');
    await vi.waitFor(() => expect(sample().text()).toContain('我的摘录'));
    expect(calls.at(-1)?.[2].session?.id).toBe(other);
    await click('重置预览');
    await vi.waitFor(() => expect(sample().text()).not.toContain('我的摘录'));
    expect(calls.at(-1)?.[2].session?.id).toBe(calls[0][2].session?.id);
    expect(listQuickBarRuntimeActions()).toEqual(before);
    expect(document.querySelector('[role="dialog"][aria-labelledby="mp-title"]')).toBeNull();
    expect(host.propose).not.toHaveBeenCalled();
    expect(host.install).not.toHaveBeenCalled();
  } finally { wrapper.unmount(); }
});
