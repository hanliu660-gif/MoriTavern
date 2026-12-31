// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { expect, it, vi } from 'vitest';
import { useAppStore } from '../../store';
import { useImageGenStore, type ActiveImageJob } from '../../stores/imageGen';
import MessageExtras from './MessageExtras.vue';

function setup() {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.currentSessionId = 'a';
  const images = useImageGenStore();
  const job = (jobId: string, sessionId: string): ActiveImageJob => ({
    jobId, sessionId, messageId: 11, slotId: jobId, aspect: '2:3', phase: 'generating',
  });
  images.activeJobs = {
    other: job('other','b'), first: job('first','a'), second: job('second','a'),
    earlier: { ...job('earlier','a'), messageId: 10 },
  };
  const cancel = vi.spyOn(images, 'cancelJob').mockResolvedValue();
  const wrapper = mount(MessageExtras, { props: {
    speaker: '角色', busy: true, retry: false, message: { id: 11, role: 'assistant', content: '落日', extra: {} },
  } });
  return { store, images, cancel, wrapper };
}

it('只展示同一会话和楼层的配图任务，可在发送等待中逐项取消', async () => {
  const { store, wrapper, cancel } = setup();
  try {
    expect(wrapper.findAll('.readerImageJob')).toHaveLength(2);
    expect(wrapper.text()).toContain('生成配图');
    expect(wrapper.text()).not.toContain('查看配图进度');
    await wrapper.findAll('.readerImageJob button')[1].trigger('click');
    expect(cancel).toHaveBeenCalledExactlyOnceWith('second');
    store.currentSessionId = 'b';
    await nextTick();
    expect(wrapper.findAll('.readerImageJob')).toHaveLength(1);
    await wrapper.get('.readerImageJob button').trigger('click');
    expect(cancel).toHaveBeenLastCalledWith('other');
    store.currentSessionId = null;
    await nextTick();
    expect(wrapper.find('.readerImageJob').exists()).toBe(false);
  } finally { wrapper.unmount(); vi.restoreAllMocks(); }
});

it('取消等待时禁用重复请求，未确认状态提供真实重试，结束即移除', async () => {
  const { wrapper, images, cancel } = setup();
  try {
    images.activeJobs.first.cancelState = 'pending';
    images.activeJobs.second.cancelState = 'unknown';
    await nextTick();
    const [first, second] = wrapper.findAll('.readerImageJob button');
    expect(first.attributes('disabled')).toBeDefined();
    await first.trigger('click');
    expect(cancel).not.toHaveBeenCalled();
    expect(second.text()).toContain('重试取消');
    await second.trigger('click');
    expect(cancel).toHaveBeenCalledExactlyOnceWith('second');
    images.activeJobs = {};
    await nextTick();
    expect(wrapper.find('.readerImageJob').exists()).toBe(false);
  } finally { wrapper.unmount(); vi.restoreAllMocks(); }
});
