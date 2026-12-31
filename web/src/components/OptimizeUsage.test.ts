// @vitest-environment happy-dom
import { expect, it } from 'vitest';
import { nextTick } from 'vue';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import type { CacheDiagnostics } from '../api';
import { useAppStore } from '../store';
import OptimizeModal from './OptimizeModal.vue';
import CacheHealthPanel from './CacheHealthPanel.vue';

it('近期请求用量只取当前会话，切换与空窗口均移除上一份记录', async () => {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.currentSessionId = 'A';
  const panel = mount(OptimizeModal, {
    props: { reader: true },
    global: { stubs: { CacheHealthPanel: true, MemoryPanel: true, CompactionPanel: true } },
  });
  const report = async (sid: string | null, count: number) => {
    const entries = count ? [{ session_id: sid, prompt_tokens: count, completion_tokens: 1, hit: 1, miss: 1 }] : [];
    panel.getComponent(CacheHealthPanel).vm.$emit('loaded', { session_id: sid, entries } as CacheDiagnostics);
    await nextTick();
  };
  await report('A', 91);
  expect(panel.text()).toContain('输入 91');
  store.currentSessionId = 'B';
  await nextTick();
  expect(panel.text()).not.toContain('上次请求');
  await report('A', 93);
  expect(panel.text()).not.toContain('上次请求');
  await report('B', 97);
  expect(panel.text()).toContain('输入 97');
  await report('B', 0);
  expect(panel.text()).not.toContain('上次请求');
  store.currentSessionId = null;
  await nextTick();
  await report(null, 99);
  expect(panel.text()).not.toContain('上次请求');
  panel.unmount();
});
