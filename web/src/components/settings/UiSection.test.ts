// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { useAppStore } from '../../store';
import { useDataManager } from '../../composables/useDataManager';
import UiSection from './UiSection.vue';

describe('界面与工具', () => {
  it('快照设置在保存期间不可重复提交，失败后恢复到原值', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    let reject: (error: Error) => void = () => {};
    const save = vi.spyOn(store, 'saveSettings').mockImplementation(() => new Promise<void>((_resolve, fail) => {
      reject = fail;
    }));
    const wrapper = mount(UiSection, { props: { state: useDataManager() } });
    try {
      const button = wrapper.get('button[aria-label="工具回退快照"]');
      expect(button.attributes('aria-pressed')).toBe('true');
      await button.trigger('click');
      expect(button.attributes('disabled')).toBeDefined();
      await button.trigger('click');
      expect(save).toHaveBeenCalledOnce();
      expect(save).toHaveBeenCalledWith({ undo_enabled: false });
      expect(store.undoEnabled).toBe(true);
      reject(new Error('模拟失败'));
      await flushPromises();
      expect(button.attributes('aria-pressed')).toBe('true');
      expect(button.attributes('disabled')).toBeUndefined();
      expect(wrapper.text()).toContain('保存失败');
    } finally {
      wrapper.unmount();
      vi.restoreAllMocks();
    }
  });
});
