// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { defineAsyncComponent, defineComponent, h } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import app from '../App.vue?raw';
import ReaderEntrance from './ReaderEntrance.vue';

afterEach(() => { vi.useRealTimers(); });

it('阅读页始终走错误边界，快捷栏首次点击前不拉取管理器，重开保留草稿组件', () => {
  expect(app).toMatch(/<ReaderEntrance\b[^>]*:ready="readerMounted"[^>]*>\s*<Volume /);
  expect(app).toContain('<QuickBarManagerModal v-if="quickBarVisited" :key="quickBarAttempt" :open="quickBarManagerOpen"');
  expect(app).toContain('const quickBarVisited = ref(false)');
  expect(app).toContain('quickBarVisited.value = true');
  expect(app).not.toContain('quickBarVisited.value = false');
});

it('加载失败提供重试，重试只重建阅读页，不向读者显示内部错误详情', async () => {
  let attempts = 0;
  const load = async () => {
    if (++attempts === 1) throw new Error('LOCAL_IMPORT_DETAIL');
    return defineComponent({ render: () => h('textarea', { value: '原有草稿' }) });
  };
  const part = defineAsyncComponent(load);
  const view = mount(ReaderEntrance, { props: { ready: false }, slots: { default: () => h(part) } });
  await flushPromises();
  expect(view.get('[role="alert"]').text()).toContain('阅读页');
  expect(view.text()).not.toContain('LOCAL_IMPORT_DETAIL');
  expect(view.emitted('blocked')).toEqual([[true]]);
  await view.get('[data-reader-retry]').trigger('click');
  await flushPromises();
  expect((view.get('textarea').element as HTMLTextAreaElement).value).toBe('原有草稿');
  expect(view.find('[role="alert"]').exists()).toBe(false);
  expect(view.emitted('blocked')).toEqual([[true], [false]]);
  expect(attempts).toBe(2);
  view.unmount();
});

it('已挂载的会话发生局部异常时交给原有错误处理，不拆除阅读界面', async () => {
  const onError = vi.fn();
  const page = () => h('button', { onClick() { throw new Error('故障'); } }, '保留');
  const view = mount(ReaderEntrance, {
    global: { config: { errorHandler: onError } },
    props: { ready: true }, slots: { default: () => h(page) },
  });
  await view.get('button').trigger('click');
  expect(view.find('[role="alert"]').exists()).toBe(false);
  expect(onError).toHaveBeenCalledOnce();
  expect(view.text()).toBe('保留');
  view.unmount();
});

it('网络迟迟无回执时显示等待提示，迟到的成功回执仍可恢复', async () => {
  vi.useFakeTimers();
  const view = mount(ReaderEntrance, { props: { ready: false }, slots: { default: () => h('span', '阅读页') } });
  expect(view.find('[role="status"]').exists()).toBe(false);
  await vi.advanceTimersByTimeAsync(15_001);
  expect(view.get('[role="status"]').text()).toContain('加载');
  expect(view.find('span').exists()).toBe(true);
  await view.setProps({ ready: true });
  expect(view.find('[role="status"]').exists()).toBe(false);
  view.unmount();
  expect(vi.getTimerCount()).toBe(0);
});
