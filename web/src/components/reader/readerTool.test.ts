// @vitest-environment happy-dom
import { expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import { readerPage, useReaderTool } from './readerTool';

it('阅读器工具只在需要时取用，失败可重试，同批请求不重复载入，成功后保持原组件', async () => {
  const panel = defineComponent(() => () => h('section', '诊断'));
  let broken = true;
  const load = vi.fn(async () => {
    if (broken) throw new Error('模拟暂时缺少资源');
    return { default: panel };
  });
  const tool = useReaderTool(load);
  expect(load).not.toHaveBeenCalled();
  await Promise.all([tool.load(), tool.load()]);
  expect(load).toHaveBeenCalledOnce();
  expect(tool.failed.value).toBe(true);
  expect(tool.component.value).toBeUndefined();

  broken = false;
  const next = tool.load();
  expect(tool.failed.value).toBe(false);
  await next;
  expect(tool.component.value).toBe(panel);
  await tool.load();
  expect(load).toHaveBeenCalledTimes(2);
});

it('抽屉子页载入失败可在当前层重试，成功后仍能访问子页的退出保护', async () => {
  const page = defineComponent({
    setup(_props, { expose }) {
      expose({ dirty: true });
      return () => h('p', '回复参数已载入');
    },
  });
  let broken = true;
  const load = vi.fn(async () => {
    if (broken) throw new Error('模拟离线状态');
    return { default: page };
  });
  const section = readerPage(load);
  const form = { dirty: false };
  const wrapper = mount(defineComponent(() => () => h(section, {
    ref: (child: unknown) => {
      form.dirty = !!(child && typeof child === 'object' && 'dirty' in child && child.dirty);
    },
  })));
  await flushPromises();
  expect(wrapper.get('[role="alert"]').text()).toContain('暂时无法打开');
  broken = false;
  await wrapper.get('button').trigger('click');
  await flushPromises();
  expect(load).toHaveBeenCalledTimes(2);
  expect(wrapper.text()).toContain('回复参数已载入');
  expect(form.dirty).toBe(true);
  wrapper.unmount();
});
