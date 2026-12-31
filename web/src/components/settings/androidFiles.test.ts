// @vitest-environment happy-dom
import { IDBFactory } from 'fake-indexeddb';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import * as image from '../../api/imageGen';
import * as feedback from '../../composables/useFeedback';
import { imageGenFixture } from '../../api/imageGen.test-helpers';
import { studioHost } from '../../extensions/studio/studio.test-helpers';
import { pickPluginMedia } from '../../extensions/picker';
import PluginMediaPicker from '../extensions/picker/PluginMediaPicker.vue';
import PluginStudio from '../extensions/studio/PluginStudio.vue';
import ImageGenGeekTab from './ImageGenGeekTab.vue';

vi.mock('../../platform', async importOriginal => ({
  ...await importOriginal<typeof import('../../platform')>(),
  isAndroid: true, isAndroidTauri: true,
}));

beforeEach(() => {
  setActivePinia(createPinia());
  vi.stubGlobal('indexedDB', new IDBFactory());
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it('Android 生图文件选择不传未注册扩展名，拒绝错误类型不发送内容', async () => {
  const readVibe = vi.spyOn(image, 'parseNaiVibeFile').mockResolvedValue([]);
  const analyze = vi.spyOn(image, 'analyzeComfyWorkflow');
  const toast = vi.spyOn(feedback, 'showToast').mockReturnValue(0);
  const w = mount(ImageGenGeekTab, { props: { draft: imageGenFixture() } });
  try {
    const inputs = w.findAll('input[type=file]');
    expect(inputs).toHaveLength(3);
    for (const input of [inputs[0], inputs[2]]) {
      expect(input.attributes('accept')).toBeUndefined();
      Object.defineProperty(input.element, 'files', { value: [new File(['{}'], 'wrong.txt')] });
      await input.trigger('change');
    }
    await flushPromises();
    expect(toast).toHaveBeenCalledTimes(2);
    expect(readVibe).not.toHaveBeenCalled();
    expect(analyze).not.toHaveBeenCalled();
  } finally {
    w.unmount();
  }
});

it('Android 插件资源添加不传扩展名筛选', async () => {
  const w = mount(PluginStudio, { props: { host: studioHost() }, attachTo: document.body });
  try {
    await flushPromises();
    const create = w.findAll('button').find(el => el.text() === '新建空白插件');
    if (!create) throw new Error('未找到新建入口');
    await create.trigger('click');
    await vi.waitFor(() => {
      const input = w.get('[aria-label="选择本机资源"]');
      expect(input.attributes('type')).toBe('file');
      expect(input.attributes('accept')).toBeUndefined();
    });
  } finally {
    w.unmount();
  }
});

it('Android 宿主媒体选择仅发送兼容的 MIME 筛选', async () => {
  const w = mount(PluginMediaPicker, { attachTo: document.body });
  const controller = new AbortController();
  try {
    for (const kind of ['image', 'audio'] as const) {
      const next = pickPluginMedia('示例', kind, controller.signal);
      await flushPromises();
      const input = w.get('input[type=file]');
      const hints = input.attributes('accept')?.split(',') ?? [];
      expect(hints.length).toBeGreaterThan(0);
      expect(hints.every(t => t.startsWith(kind + '/'))).toBe(true);
      await w.get('button').trigger('click');
      await expect(next).resolves.toBeNull();
    }
  } finally {
    controller.abort();
    w.unmount();
  }
});
