// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { mount, flushPromises } from '@vue/test-utils';
import { useAppStore } from '../store';
import DataLoadNotice from './DataLoadNotice.vue';

beforeEach(() => setActivePinia(createPinia()));

it('重试交给失败目标，等待中不抹掉提示或重复提交', async () => {
  const app = useAppStore();
  expect(app.retryDataLoad).toBeTypeOf('function');
  app.dataLoadError = '历史加载失败';
  let finish!: () => void;
  const retry = vi.spyOn(app, 'retryDataLoad').mockImplementation(
    () => new Promise<void>(resolve => { finish = resolve; }),
  );
  const view = mount(DataLoadNotice);
  const button = view.get('button');
  await button.trigger('click');
  await button.trigger('click');
  expect(retry).toHaveBeenCalledOnce();
  expect(view.text()).toContain('历史加载失败');
  expect(button.attributes('disabled')).toBeDefined();
  finish();
  await flushPromises();
  expect(button.attributes('disabled')).toBeUndefined();
  await view.findAll('button')[1].trigger('click');
  expect(app.dataLoadError).toBeNull();
  view.unmount();
});
it('较早的重试出错不能覆盖切换后的错误', async () => {
  const app = useAppStore();
  app.dataLoadError = '历史加载失败';
  vi.spyOn(app, 'retryDataLoad').mockImplementation(async () => {
    app.dataLoadError = '另一个会话加载失败';
    throw new Error('先前错误');
  });
  const view = mount(DataLoadNotice);
  await view.get('button').trigger('click');
  await flushPromises();
  expect(view.text()).toContain('另一个会话加载失败');
  view.unmount();
});
