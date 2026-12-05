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
    store.currentSessionId = '42';
    const onAuthorNote = vi.fn();
    window.addEventListener('kedai:open-author-note', onAuthorNote);

    const w = mount(MobileToolboxSheet, { props: { open: true } });
    const btns = w.findAll('.sv-tb-item');
    expect(btns).toHaveLength(10);

    await btns[0].trigger('click');
    expect(store.worldBooksOpen).toBe(true);
    expect(w.emitted('close')).toHaveLength(1);

    await btns[1].trigger('click');
    expect(onAuthorNote).toHaveBeenCalledTimes(1);

    await btns[8].trigger('click');
    expect(store.groupChatOpen).toBe(true);

    await btns[9].trigger('click');
    expect(store.phoneSimOpen).toBe(true);
    window.removeEventListener('kedai:open-author-note', onAuthorNote);
  });
});
