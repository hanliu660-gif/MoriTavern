// @vitest-environment happy-dom
import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ref, nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { menuActions, searchableActions, settingsGroups, type Chat } from './menu';
import ReaderSection from './ReaderSection.vue';
import { registerQuickBarAction, useQuickBar } from '../../utils/quickBar';
enableAutoUnmount(afterEach);
beforeEach(() => {
  localStorage.clear();
  setActivePinia(createPinia());
});
function reader() {
  const store = useAppStore();
  const items = menuActions({store, renderHtml: ref(false), currentScriptAuthorized: ref(false)} as Chat, vi.fn(), vi.fn(), vi.fn());
  const open = () => mount(ReaderSection, {props:{items}, global:{stubs:{SettingsModal:true}}});
  return {store,items,open};
}
it('正式阅读器的设置目录与搜索都能直达教程、扩展和生图', async () => {
  const {items, open, store} = reader();
  for (const id of ['imageGen','tutorial','extensions','embedding'] as const) {
    expect(settingsGroups.flatMap(group=>group.ids)).toContain(id);
    expect(searchableActions(items)).toContain(id);
    items[id].run();
    const host = open();
    await nextTick();
    expect(host.get('[role=dialog]').attributes('data-section')).toBe(id);
    expect(host.get('h2').text()).toContain(items[id].label);
    expect(store.settingsNav).toBeNull();
    expect(store.settingsOpen).toBe(true);
    host.unmount();
  }
});

it('教程的旧提示词定位只转到预设选择', async () => {
  const {store,open} = reader();
  store.openSettingsAt('about');
  const host = open();
  store.openSettingsAt('prompt');
  await nextTick();
  expect(host.emitted('preset')).toHaveLength(1);
  expect(store.settingsOpen).toBe(false);
  expect(store.settingsNav).toBeNull();
});

it('扩展重载后，过期的注销回调不删除新版同名按钮', () => {
  const action = {id:'story:show',label:'查看剧情',onClick:vi.fn()};
  const removeFirst = registerQuickBarAction(action);
  const removeSecond = registerQuickBarAction(action);
  const bar = useQuickBar();
  removeFirst();
  expect(bar.runtimeActions.value.filter(item => item.id===action.id)).toHaveLength(1);
  removeSecond();
  expect(bar.runtimeActions.value.filter(item => item.id===action.id)).toHaveLength(0);
});


it('目录按用途去重。身份、连接、回复分别只有一个入口，排查工具不挤占目录', () => {
  const {items} = reader();
  const all = settingsGroups.flatMap(g => g.ids);
  expect(new Set(all).size).toBe(all.length);
  expect(all).toEqual(expect.arrayContaining(['mask','connections','quickReplies','about','tutorial','updates','diagnostics']));
  for (const id of ['masks','advanced','params','routeGuard','permission','macros','events','trace']) {
    expect(all).not.toContain(id);
    expect(searchableActions(items)).not.toContain(id);
  }
  const data = settingsGroups.find(g => g.ids.includes('data'))!.ids;
  expect(data.slice(data.indexOf('memory'),data.indexOf('memory')+2)).toEqual(['memory','embedding']);
});

it('进入回复设置与连接后同层切换，返回不重复经过两个表单', async () => {
  const {items, open, store} = reader();
  items.params.run();
  const view = open();
  expect(view.get('[role=dialog]').attributes('data-section')).toBe('api');
  await view.get('[data-model-tab="connections"]').trigger('click');
  expect(view.get('[role=dialog]').attributes('data-section')).toBe('connections');
  await view.get('[aria-label="上一级"]').trigger('click');
  expect(store.settingsOpen).toBe(false);
});

it('面具与快速回复直接打开整页，旧面具入口兼容同一表单', async () => {
  for (const id of ['mask', 'masks', 'quickReplies'] as const) {
    const {items, open, store} = reader();
    items[id].run();
    const view = open();
    expect(view.get('[role=dialog]').attributes('data-section')).toBe(id === 'quickReplies' ? id : 'userPersona');
    expect(store.quickRepliesOpen).toBe(false);
    view.unmount();
    store.requestSettingsClose();
  }
});
