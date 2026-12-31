// @vitest-environment happy-dom
import { mount, flushPromises } from '@vue/test-utils';
import { nextTick } from 'vue';
import { afterEach, expect, it, vi } from 'vitest';
import { registerQuickBarAction, listQuickBarRuntimeActions } from '../../../utils/quickBar';
import { requestTopDialogClose } from '../../../composables/useDialogFocus';
import type { UiPresentation } from '../../../extensions/contract';
import { clearPluginUi, setPluginUi, showPluginDialog } from '../../../extensions/presentation/ui';
import PluginAccess from './PluginAccess.vue';
import PluginSurface from './PluginSurface.vue';

function make(id: string): UiPresentation {
  return { id, name: '札记', assets: {}, view: {
    panels: [{ id: 'today', title: '今日', text: '同名独立', buttons: [{ id: 'mark', label: '摘录' }] }],
    buttons: [{ id: 'mode', label: '统计' }], shortcuts: [{ id: 'open', label: '札记' }],
  } };
}
afterEach(() => {
  clearPluginUi();
  document.body.innerHTML = '';
});

it('两款同名插件各自注册，换版拒绝迟到点击，只清理自己的快捷项', () => {
  const old = vi.fn();
  const external = registerQuickBarAction({ id: 'foreign', label: '已有', onClick: old });
  const first = make('a.book');
  const second = make('b.book');
  const dispatch = vi.fn();
  try {
    setPluginUi([first, first, second], old);
    const expired = listQuickBarRuntimeActions().find(item => item.label === '札记');
    expect(expired).toBeDefined();
    setPluginUi([first, second], dispatch);
    setPluginUi([first, second], dispatch);
    expired?.onClick();
    expect(old).not.toHaveBeenCalled();
    const actions = listQuickBarRuntimeActions().filter(item => item.label === '札记');
    expect(actions).toHaveLength(2);
    for (const action of actions) action.onClick();
    expect(dispatch.mock.calls).toEqual([['a.book','open'], ['b.book','open']]);
    clearPluginUi('a.book');
    dispatch.mockClear();
    for (const action of actions) action.onClick();
    expect(dispatch.mock.calls).toEqual([['b.book','open']]);
    clearPluginUi();
    expect(listQuickBarRuntimeActions().map(item => item.id)).toEqual(['foreign']);
  } finally { external(); }
});

it('独立入口打开面板、当前动作只分发一次，系统返回与 Esc 后焦点回到来源', async () => {
  const item = make('mori.demo');
  const action = vi.fn();
  const access = mount(PluginAccess, { props: { id: item.id }, attachTo: document.body });
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    expect(access.find('button').exists()).toBe(false);
    setPluginUi([item], action);
    await nextTick();
    const opener = access.get('button[data-mori-panels]');
    (opener.element as HTMLButtonElement).focus();
    await opener.trigger('click');
    await flushPromises();
    expect(surface.get('[role="dialog"]').text()).toContain('同名独立');
    await surface.get('[data-mori-action="mark"]').trigger('click');
    expect(action.mock.calls).toEqual([[item.id, 'mark']]);
    expect(requestTopDialogClose()).toBe(true);
    await flushPromises();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    expect(document.activeElement).toBe(opener.element);
    await opener.trigger('click');
    await flushPromises();
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await flushPromises();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    await access.get('[data-mori-action="mode"]').trigger('click');
    expect(action).toHaveBeenLastCalledWith(item.id, 'mode');
    clearPluginUi(item.id);
    await nextTick();
    expect(access.find('button').exists()).toBe(false);
  } finally { access.unmount(); surface.unmount(); }
});

it('面板单独更新，弹窗按钮只按所属插件分发，清除后先前按钮和弹窗失效', async () => {
  const item = make('mori.demo');
  const action = vi.fn();
  const dialogAction = vi.fn();
  const surface = mount(PluginSurface, { attachTo: document.body });
  const panel = { id: 'ask', title: '摘录', text: '<script>只显示文本</script>', buttons: [{ id: 'pick', label: '选择' }] };
  try {
    setPluginUi([item], action);
    showPluginDialog(item, panel, dialogAction);
    await nextTick();
    expect(surface.text()).toContain(panel.text);
    expect(surface.find('script').exists()).toBe(false);
    await surface.get('[data-mori-action="pick"]').trigger('click');
    expect(dialogAction.mock.calls).toEqual([[item.id,'pick']]);
    expect(action).not.toHaveBeenCalled();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    showPluginDialog(item, panel, dialogAction);
    await nextTick();
    const stale = surface.get('[data-mori-action="pick"]');
    clearPluginUi(item.id);
    await stale.trigger('click');
    await nextTick();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    expect(dialogAction).toHaveBeenCalledOnce();
  } finally { surface.unmount(); }
});


it('页面更新前已经发出的点击不能误交给下一个同名操作，停用后拒绝迟到弹窗', async () => {
  const before = make('a.book');
  const after = make('b.book');
  const callback = vi.fn();
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    setPluginUi([before, after], callback);
    showPluginDialog(before, before.view.panels[0], callback);
    await nextTick();
    const stale = surface.get('[data-mori-action="mark"]');
    showPluginDialog(after, after.view.panels[0], callback);
    await stale.trigger('click');
    await nextTick();
    await stale.trigger('click');
    expect(callback).not.toHaveBeenCalled();
    await surface.get('[data-mori-action="mark"]').trigger('click');
    expect(callback.mock.calls).toEqual([['b.book', 'mark']]);
    clearPluginUi(after.id);
    showPluginDialog(after, after.view.panels[0], callback);
    await nextTick();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
  } finally { surface.unmount(); }
});

it('面板跟随同插件重绘，长文本完整显示。不相关插件更替不打断正在处理的提问', async () => {
  const first = make('a.book');
  const other = make('b.book');
  const callback = vi.fn();
  const access = mount(PluginAccess, { props: { id: first.id }, attachTo: document.body });
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    setPluginUi([first, other], callback);
    await nextTick();
    await access.get('[data-mori-panels]').trigger('click');
    const latest = make(first.id);
    latest.view.panels[0].text = '很长'.repeat(2048);
    setPluginUi([latest, other], callback);
    await nextTick();
    expect(surface.get('p').text()).toBe(latest.view.panels[0].text);
    showPluginDialog(latest, first.view.panels[0], callback);
    setPluginUi([latest, make(other.id)], callback);
    await nextTick();
    expect(surface.get('p').text()).toBe(first.view.panels[0].text);
    setPluginUi([other], callback);
    await nextTick();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
  } finally { access.unmount(); surface.unmount(); }
});


it('同一插件更新后，旧视图的迟到提问不得重新打开旧按钮', async () => {
  const old = make('mori.demo');
  const next = make(old.id);
  const dispatch = vi.fn();
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    setPluginUi([old], dispatch);
    setPluginUi([next], dispatch);
    showPluginDialog(old, old.view.panels[0], dispatch);
    await nextTick();
    expect(surface.find('[role="dialog"]').exists()).toBe(false);
    showPluginDialog(next, next.view.panels[0], dispatch);
    await nextTick();
    expect(surface.find('[role="dialog"]').exists()).toBe(true);
  } finally { surface.unmount(); }
});


it('插件与弹窗标题相同时，标题区只显示一次名称', async () => {
  const item = make('mori.book');
  const dispatch = vi.fn();
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    setPluginUi([item], dispatch);
    showPluginDialog(item, { ...item.view.panels[0], title: item.name }, dispatch);
    await nextTick();
    expect(surface.get('header').text().split(item.name)).toHaveLength(2);
    expect(surface.get('h2').text()).toBe(item.name);
  } finally { surface.unmount(); }
});


it('单个同名面板只显示一次标题，省去自身快捷入口并保留面板和通用操作', async () => {
  const item = make('mori.demo');
  item.view.panels[0].title = item.name;
  const access = mount(PluginAccess, { props: { id: item.id }, attachTo: document.body });
  const surface = mount(PluginSurface, { attachTo: document.body });
  try {
    setPluginUi([item], vi.fn());
    await nextTick();
    await access.get('button[data-mori-panels]').trigger('click');
    await flushPromises();
    expect(surface.findAll('h2, h3').map(h => h.text())).toEqual([item.name]);
    expect(surface.findAll('[data-mori-action]').map(b => b.attributes('data-mori-action'))).toEqual(['mark', 'mode']);
    expect(access.get('[data-mori-action="open"]').text()).toBe(item.name);
    expect(listQuickBarRuntimeActions().some(action => action.label === item.name)).toBe(true);
  } finally { surface.unmount(); access.unmount(); }
});
