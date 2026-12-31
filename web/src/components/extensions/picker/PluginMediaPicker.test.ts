// @vitest-environment jsdom
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { nextTick } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import { requestTopDialogClose } from '../../../composables/useDialogFocus';
import { pickPluginMedia } from '../../../extensions/picker';
import PluginMediaPicker from './PluginMediaPicker.vue';

const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRcoAAAAASUVORK5CYII=';
const imageBytes = () => Uint8Array.from(atob(png), c => c.charCodeAt(0));
const mounted = new Set<VueWrapper>();
afterEach(() => {
  for (const vm of mounted) vm.unmount();
  mounted.clear();
  vi.restoreAllMocks();
});

function open(kind: 'image' | 'audio' = 'image') {
  const wrapper = mount(PluginMediaPicker, { attachTo: document.body });
  mounted.add(wrapper);
  const controller = new AbortController();
  const promise = pickPluginMedia('画笺 <i>示例</i>', kind, controller.signal);
  const button = () => wrapper.get<HTMLButtonElement>('[data-picker-submit]');
  const choose = async (file: File) => {
    await nextTick();
    const input = wrapper.get<HTMLInputElement>('input[type="file"]');
    Object.defineProperty(input.element, 'files', { value: [file], configurable: true });
    await input.trigger('change');
    await flushPromises();
  };
  return { wrapper, controller, promise, button, choose };
}
function media(name: string, mime: string, data = imageBytes(), read?: () => Promise<ArrayBuffer>): File {
  const file = new File([data], name, { type: mime });
  Object.defineProperty(file, 'arrayBuffer', { value: read ?? (async () => data.buffer) });
  return file;
}

it('显示插件名、范围、格式与本次授权，选取后仍需独立确认，不带系统位置', async () => {
  const { wrapper, button, choose, promise } = open();
  await flushPromises();
  expect(wrapper.text()).toContain('画笺 <i>示例</i>');
  expect(wrapper.find('i').exists()).toBe(false);
  expect(wrapper.text()).toMatch(/图片[\s\S]*1 MiB/);
  expect(wrapper.text()).toContain('仅本次');
  expect(wrapper.text()).toContain('文件名和内容');
  expect(document.activeElement?.textContent).toBe('取消');
  expect(button().element.disabled).toBe(true);
  let settled = false;
  void promise.then(() => { settled = true; });
  await choose(media('风景 (2).PNG', 'image/png'));
  expect(settled).toBe(false);
  expect(wrapper.text()).toContain('风景 (2).PNG');
  expect(button().text()).toBe('交给插件');
  await button().trigger('click');
  expect(await promise).toEqual({ name: '风景 (2).PNG', mime: 'image/png', base64: png });
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false);
});

it('拒绝文件名中路径、文本、超上限、类型错误和伪造文件头，失败清除之前的选择', async () => {
  const { wrapper, button, choose, promise } = open();
  await choose(media('合格.png', 'image/png'));
  for (const input of [
    media('目录/图片.png', 'image/png'), media('目录\\图片.png', 'image/png'), media('.照片.png', 'image/png'),
    media('照片.txt', 'image/png'), media('照片.png', 'image/jpeg'), media('照片.png', 'audio/mpeg'),
    media('照片.jpg', 'image/jpeg'), media('照片.webp', 'image/webp'),
    media('照片.png', 'image/png', new Uint8Array(1024 * 1024 + 1)),
    media('空.png', 'image/png', new Uint8Array()), media('曲目.mp3', 'audio/mpeg'),
    media('读取.png', 'image/png', imageBytes(), async () => { throw new Error('错误详情不应回显'); }),
  ]) {
    await choose(input);
    expect(wrapper.get('[role="alert"]').text()).not.toContain('错误详情不应回显');
    expect(button().element.disabled).toBe(true);
  }
  await wrapper.get('[data-dialog-initial]').trigger('click');
  expect(await promise).toBeNull();
});

it('音频只按音频类型接收，支持 WAV，拒绝只有 ID3 标签的数据', async () => {
  const { wrapper, button, choose, promise } = open('audio');
  await nextTick();
  expect(wrapper.text()).toContain('音频');
  expect(wrapper.get('input').attributes('accept')).not.toContain('image');
  await choose(media('风景.png', 'image/png'));
  expect(button().element.disabled).toBe(true);
  await choose(media('音轨.mp3', 'audio/mpeg', new TextEncoder().encode('ID3header')));
  expect(button().element.disabled).toBe(true);
  const data = Uint8Array.from(atob('UklGRiYAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQIAAACAgA=='), c => c.charCodeAt(0));
  await choose(media('点击.wav', 'audio/x-wav', data));
  await button().trigger('click');
  expect(await promise).toMatchObject({ name: '点击.wav', mime: 'audio/wav' });
});

it('重复调用不替换当前请求，系统返回、Esc、信号中止和组件卸载均返回空', async () => {
  expect(await pickPluginMedia('未挂载', 'image', new AbortController().signal)).toBeNull();
  const { wrapper, controller, promise } = open();
  await nextTick();
  const another = () => pickPluginMedia('第二个', 'audio', controller.signal);
  expect(await another()).toBeNull();
  expect(wrapper.text()).not.toContain('第二个');
  expect(requestTopDialogClose()).toBe(true);
  expect(await promise).toBeNull();
  const escaped = another();
  await nextTick();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  expect(await escaped).toBeNull();
  const cancelled = another();
  controller.abort();
  expect(await cancelled).toBeNull();
  expect(await another()).toBeNull();
  const detached = pickPluginMedia('组件关闭', 'image', new AbortController().signal);
  wrapper.unmount();
  mounted.delete(wrapper);
  expect(await detached).toBeNull();
});

it('等待文件读取时中止，迟到的第一个文件不能交给第二个请求', async () => {
  const { wrapper, button, choose, controller, promise } = open();
  let done: (data: ArrayBuffer) => void = () => { throw new Error('未进入读取'); };
  const waiting = new Promise<ArrayBuffer>(resolve => { done = resolve; });
  await choose(media('之前.png', 'image/png', imageBytes(), () => waiting));
  expect(button().element.disabled).toBe(true);
  controller.abort();
  expect(await promise).toBeNull();
  const current = pickPluginMedia('新的插件', 'image', new AbortController().signal);
  await nextTick();
  done(imageBytes().buffer);
  await flushPromises();
  expect(wrapper.text()).not.toContain('之前.png');
  expect(button().element.disabled).toBe(true);
  await choose(media('之后.png', 'image/png'));
  await button().trigger('click');
  expect(await current).toMatchObject({ name: '之后.png' });
});

it('系统选择窗口关闭时即使旧 input 迟到触发 change，也不接收为新插件授权', async () => {
  const { wrapper, controller, button, promise } = open();
  await nextTick();
  const previous = wrapper.get<HTMLInputElement>('input[type="file"]').element;
  Object.defineProperty(previous, 'files', { value: [media('上次选择.png', 'image/png')] });
  controller.abort();
  const next = pickPluginMedia('新的请求', 'image', new AbortController().signal);
  previous.dispatchEvent(new Event('change', { bubbles: true }));
  await flushPromises();
  expect(await promise).toBeNull();
  expect(button().element.disabled).toBe(true);
  expect(wrapper.text()).not.toContain('上次选择.png');
  await wrapper.get('[data-dialog-initial]').trigger('click');
  expect(await next).toBeNull();
});

it('JPEG、WebP 和带有效帧头的 MP3 可选择，每次只给出一份内容，包含 1 MiB 边界', async () => {
  const { wrapper, choose, button, promise } = open();
  const jpeg = new Uint8Array(1024 * 1024);
  jpeg.set([255, 216, 255, 224]);
  jpeg.set([255, 217], jpeg.length - 2);
  await choose(media('边界.jpeg', 'image/jpeg', jpeg));
  await button().trigger('click');
  expect(await promise).toMatchObject({ name: '边界.jpeg', mime: 'image/jpeg' });
  const second = pickPluginMedia('照片', 'image', new AbortController().signal);
  const webp = Uint8Array.from(atob('UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA'), c => c.charCodeAt(0));
  await choose(media('图片.webp', 'image/webp', webp));
  expect(button().element.disabled).toBe(false);
  await button().trigger('click');
  expect(await second).toMatchObject({ name: '图片.webp', mime: 'image/webp' });
  const third = pickPluginMedia('音频', 'audio', new AbortController().signal);
  const frame = new Uint8Array(427);
  frame.set([73, 68, 51, 4, 0, 0, 0, 0, 0, 0, 255, 251, 144, 0]);
  await choose(media('片段.mp3', 'audio/mpeg', frame));
  expect(button().element.disabled).toBe(false);
  await button().trigger('click');
  expect(await third).toMatchObject({ name: '片段.mp3', mime: 'audio/mpeg' });
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false);
});
