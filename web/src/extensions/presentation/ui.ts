import { shallowRef } from 'vue';
import { registerQuickBarAction } from '../../utils/quickBar';
import type { PanelSpec, UiPresentation } from '../contract';
import { availableButtons, distinctButtons } from './appearance';
import { removePluginTheme } from './theme';

type Dispatch = (pluginId: string, actionId: string) => void;
interface Entry {
  item: UiPresentation;
  dispatch: Dispatch;
  cleanup: (() => void)[];
}
interface OpenSurface {
  key: string | symbol;
  item: UiPresentation;
  dialog?: PanelSpec;
  action: (id: string) => void;
}
const entries = shallowRef(new Map<string, Entry>());
const surface = shallowRef<OpenSurface | null>(null);

function current(entry: Entry) {
  return entries.value.get(entry.item.id) === entry;
}

function bindShortcuts(entry: Entry) {
  const { item, dispatch } = entry;
  for (const button of distinctButtons(item.view.shortcuts)) {
    entry.cleanup.push(registerQuickBarAction({
      id: 'mori:' + item.id + ':' + button.id,
      label: button.label,
      title: item.name + ' · ' + button.label,
      onClick: () => { if (current(entry)) dispatch(item.id, button.id); },
    }));
  }
}

function openPanels(entry: Entry) {
  if (!current(entry) || !entry.item.view.panels.length) return;
  const { item, dispatch } = entry;
  const ids = new Set([
    ...availableButtons(item),
    ...item.view.panels.flatMap(panel => panel.buttons ?? []),
  ].map(button => button.id));
  const page: OpenSurface = {
    key: item.id,
    item,
    action(id) {
      if (surface.value === page && current(entry) && ids.has(id)) dispatch(item.id, id);
    },
  };
  surface.value = page;
}

/** 由管理器按插件 ID 查询，回调只绑定本次声明。 */
export function pluginAccess(id: string) {
  const entry = entries.value.get(id);
  if (!entry) return;
  const panels = entry.item.view.panels.length;
  const actions = availableButtons(entry.item).map(button => ({
    ...button,
    invoke() { if (current(entry)) entry.dispatch(id, button.id); },
  }));
  if (panels || actions.length) return { panels, actions, open: () => openPanels(entry) };
}

export function setPluginUi(items: UiPresentation[], dispatch: Dispatch): void {
  const previous = entries.value;
  const next = new Map<string, Entry>();
  for (const item of items) {
    const old = previous.get(item.id);
    next.set(item.id, old?.item === item && old.dispatch === dispatch
      ? old : { item, dispatch, cleanup: [] });
  }
  entries.value = next;
  for (const [id, entry] of previous) {
    if (next.get(id) !== entry) entry.cleanup.forEach(stop => stop());
  }
  for (const [id, entry] of next) {
    if (previous.get(id) !== entry) bindShortcuts(entry);
  }
  // 面板可跟随事件重绘。一次性询问只对发起它的那一轮有效。
  const view = surface.value;
  if (!view) return;
  const id = view.item.id;
  const entry = next.get(id);
  if (entry === previous.get(id)) return;
  if (!view.dialog && entry?.item.view.panels.length) openPanels(entry);
  else closePluginSurface();
}

export function showPluginDialog(owner: UiPresentation, panel: PanelSpec, dispatch: Dispatch): void {
  const entry = entries.value.get(owner.id);
  if (entry?.item !== owner) return;
  const page: OpenSurface = {
    // 两个询问即便动作同名，也必须重建节点和焦点，避免上个按钮受理下一次点击。
    key: Symbol('plugin-dialog'),
    item: owner,
    dialog: panel,
    action(id) {
      if (surface.value !== page || !current(entry) || !panel.buttons?.some(btn => btn.id === id)) return;
      closePluginSurface();
      dispatch(owner.id, id);
    },
  };
  surface.value = page;
}

export function pluginSurface() { return surface.value; }
export function closePluginSurface() { surface.value = null; }

export function clearPluginUi(id?: string): void {
  const previous = entries.value;
  const remaining = new Map(previous);
  if (id === undefined) remaining.clear();
  else remaining.delete(id);
  entries.value = remaining;
  if (id === undefined || id === surface.value?.item.id) closePluginSurface();
  for (const [key, entry] of previous) {
    if (!remaining.has(key)) entry.cleanup.forEach(stop => stop());
  }
  removePluginTheme(id);
}
