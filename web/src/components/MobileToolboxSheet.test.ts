// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import MobileToolboxSheet from './MobileToolboxSheet.vue';
import { useAppStore } from '../store';

describe('MobileToolboxSheet', () => {
  it('展示 6 项高频酒馆入口并能直达世界书与作者注事件', async () => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = '42';
    const onAuthorNote = vi.fn();
    window.addEventListener('kedai:open-author-note', onAuthorNote);

    const w = mount(MobileToolboxSheet, { props: { open: true } });
    const btns = w.findAll('.sv-tb-item');
    expect(btns).toHaveLength(14);
    const byLabel = (label: string) => {
      const btn = btns.find((b) => b.text().includes(label));
      if (!btn) throw new Error(`未找到快捷工具箱入口: ${label}`);
      return btn;
    };

    await byLabel('角色档案').trigger('click');
    expect(store.characterHubOpen).toBe(true);

    await byLabel('世界书').trigger('click');
    expect(store.worldBooksOpen).toBe(true);
    expect(w.emitted('close')).toHaveLength(2);

    await byLabel('作者注').trigger('click');
    expect(onAuthorNote).toHaveBeenCalledTimes(1);

    await byLabel('多角色群聊').trigger('click');
    expect(store.groupChatOpen).toBe(true);

    await byLabel('剧情小手机').trigger('click');
    expect(store.phoneSimOpen).toBe(true);
    window.removeEventListener('kedai:open-author-note', onAuthorNote);
  });
});
