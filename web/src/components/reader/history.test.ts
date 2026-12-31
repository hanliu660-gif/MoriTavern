// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { expect, it, vi } from 'vitest';
import { useAppStore } from '../../store';
import { useVolume } from './library';
import Pages from './Pages.vue';

function historyPage(page = 'sessions') {
  setActivePinia(createPinia());
  const store = useAppStore();
  const stamp = (n: number) => new Date(n * 60000).toISOString();
  store.sessions = Array.from({ length: 101 }, (_, n) => ({
    id: String(n), title: n ? '会话 ' + n : '早期 Notes', character_id: 'c', created_at: stamp(0), updated_at: stamp(n),
  }));
  store.currentSessionId = '100';
  const change = vi.spyOn(store, 'switchSession').mockResolvedValue();
  const pane = mount(Pages, { attachTo: document.body, props: {
    page, covered: false, searchText: '', nested: true, editing: false, book: useVolume(),
    chat: { store } as InstanceType<typeof Pages>['$props']['chat'], input: {} as InstanceType<typeof Pages>['$props']['input'], items: {},
  } });
  return { pane, store, change, rows: () => pane.findAll('button.sess') };
}

it('历史会话只挂载首批，按更新时间排序，逐批可达且不重复加载当前会话', async () => {
  const { pane, rows, change } = historyPage();
  expect(rows()).toHaveLength(40);
  expect(rows()[0].classes()).toContain('selected');
  await rows()[0].trigger('click');
  expect(change).not.toHaveBeenCalled();
  await pane.get('.moreSessions').trigger('click');
  expect(rows()).toHaveLength(80);
  await pane.get('.moreSessions').trigger('click');
  expect(rows()).toHaveLength(101);
  expect(pane.find('.moreSessions').exists()).toBe(false);
  await rows()[100].trigger('click');
  expect(change).toHaveBeenCalledExactlyOnceWith('0');
  pane.unmount();
});

it('历史与全局搜索覆盖未显示的会话，清空搜索重置批次，生成时禁用切换', async () => {
  for (const page of ['sessions', 'search']) {
    const { pane, rows, store, change } = historyPage(page);
    await pane.get('.moreSessions').trigger('click');
    const search = pane.get('.search');
    await search.setValue('  notes ');
    expect(rows()).toHaveLength(1);
    expect(rows()[0].text()).toContain('早期 Notes');
    store.generating = true;
    await search.setValue('');
    expect(rows()).toHaveLength(40);
    expect(rows()[0].attributes('disabled')).toBeDefined();
    expect(change).not.toHaveBeenCalled();
    pane.unmount();
  }
});

it('会话搜索可一键清空，焦点回到搜索框并重新显示首批', async () => {
  for (const page of ['sessions', 'search']) {
    const { pane, rows } = historyPage(page);
    const search = pane.get('input.search');
    expect(pane.find('[aria-label="清空搜索"]').exists()).toBe(false);
    await search.setValue('notes');
    expect(rows()).toHaveLength(1);
    await pane.get('[aria-label="清空搜索"]').trigger('click');
    expect((search.element as HTMLInputElement).value).toBe('');
    expect(document.activeElement).toBe(search.element);
    expect(rows()).toHaveLength(40);
    expect(pane.find('[aria-label="清空搜索"]').exists()).toBe(false);
    pane.unmount();
  }
});

it('长聊天保留末尾和编辑中的消息，滚到旧消息后挂载，切换会话清除旧位置', async () => {
  const { default: ReaderRows } = await import('./ReaderRows.vue');
  const { nextTick } = await import('vue');
  const stream = document.createElement('section');
  let report!: (entries: Partial<IntersectionObserverEntry>[]) => void;
  const disconnect = vi.fn();
  vi.stubGlobal('IntersectionObserver', class {
    constructor(callback: typeof report, options: IntersectionObserverInit) {
      expect(options.root).toBe(stream);
      report = callback;
    }
    observe() {}
    unobserve() {}
    disconnect = disconnect;
  });
  try {
    const messages = Array.from({ length: 200 }, (_, i) => ({
      id: i + 1, role: 'assistant' as const, content: String(i + 1), extra: {},
    }));
    const view = mount(ReaderRows, { props: { messages, stream, editing: 7, session: 'a', name: '', avatar: '' } });
    expect(view.findAll('article')).toHaveLength(31);
    expect(view.get('[data-kd-vm-id="n:7"]').element.tagName).toBe('ARTICLE');
    expect(view.get('[data-kd-vm-id="n:200"]').element.tagName).toBe('ARTICLE');
    const early = '[data-kd-vm-id="n:1"]';
    expect(view.get(early).element.tagName).toBe('DIV');
    report([{ target: view.get(early).element, isIntersecting: true }]);
    await nextTick();
    expect(view.get(early).element.tagName).toBe('ARTICLE');
    await view.setProps({ session: 'b', editing: 0 });
    expect(view.findAll('article')).toHaveLength(30);
    await view.setProps({ messages: messages.slice(0, 10) });
    expect(view.findAll('article')).toHaveLength(10);
    view.unmount();
    expect(disconnect).toHaveBeenCalled();
  } finally { vi.unstubAllGlobals(); }
});
