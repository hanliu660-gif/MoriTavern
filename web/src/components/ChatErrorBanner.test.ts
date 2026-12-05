// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it } from 'vitest';
import ChatErrorBanner from './ChatErrorBanner.vue';
import { useAppStore } from '../store';

describe('ChatErrorBanner', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it('shows human diagnosis and one-click lower-reasoning button on 524 timeout', async () => {
    const store = useAppStore();
    store.setReasoningEffort('high');

    const wrapper = mount(ChatErrorBanner, {
      props: {
        error: {
          code: 'http_524',
          message: 'OpenAI 兼容接口返回 524: timeout',
          retryable: true,
          rejected: false,
        },
        canRetry: true,
        generating: false,
        hasSession: true,
      },
    });

    expect(wrapper.text()).toContain('首字或传输超时');
    const actBtn = wrapper.find('.sv-chat-diag-act');
    expect(actBtn.exists()).toBe(true);
    await actBtn.trigger('click');
    expect(store.reasoningEffort).toBe('low');
  });
});
