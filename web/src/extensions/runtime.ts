import { pluginApi, targetOf, type Target } from './api';
import { createPresentation } from './assets';
import {
  captureStory, collectContext, storyCurrent, type StoryState, type StoryTarget,
} from './context';
import type {
  EventName, HostContext, PanelSpec, PluginAction, PluginEvent, PluginInfo, PluginLibrary, RunResult, UiPresentation,
} from './contract';
import { allowsButton, assertReply } from './permissions';
import { applyPluginTheme, clearPluginUi, setPluginUi, showPluginDialog } from './presentation';
import { showToast } from '../composables/useFeedback';

export type Operation = Exclude<PluginAction, { type: 'ui.dialog' | 'ui.toast' }>;
export interface Intent {
  info: PluginInfo;
  story: StoryTarget;
  signal: AbortSignal;
  live(): boolean;
  authorized(): Promise<boolean>;
}
interface Hooks {
  state: StoryState;
  appearance(): HostContext['appearance'];
  effect(op: Operation, intent: Intent): Promise<PluginEvent | undefined>;
  fault(id: string, message: string): void;
  trace(id: string, result: Pick<RunResult, 'logs' | 'elapsedMs'>): void;
}
interface Slot {
  info: PluginInfo;
  target: Target;
  queue: Map<EventName, PluginEvent>;
  subscriptions: EventName[];
  controller: AbortController;
  item?: UiPresentation;
  story?: StoryTarget;
  clicked?: StoryTarget;
  working?: Promise<void>;
  dialog?: PanelSpec;
  failed?: boolean;
}

// Reserve the next permit before waking a waiter. A slow confirmation must not block other plugins.
function limiter() {
  const waiting: (() => void)[] = [];
  let permits = 2;
  return async function limited<T>(fn: () => Promise<T>): Promise<T> {
    if (permits > 0) --permits;
    else await new Promise<void>(resolve => waiting.push(resolve));
    try { return await fn(); }
    finally {
      const wake = waiting.shift();
      if (wake) wake();
      else permits++;
    }
  };
}

const scoped = (slot: Slot) => slot.info.manifest.permissions.some(
  p => /^(?:chat|character|memory|worldbook|variables)\./.test(p),
);

export function createRuntime(hooks: Hooks) {
  const slots = new Map<string, Slot>();
  const limited = limiter();
  const owned = (slot: Slot) => slots.get(slot.target.id) === slot && !slot.failed && !slot.controller.signal.aborted;
  const dispatch = (id: string, key: string) => { void click(id, key); };
  function render() {
    const items: UiPresentation[] = [];
    for (const s of slots.values()) if (s.item && owned(s)) items.push(s.item);
    setPluginUi(items, dispatch);
    applyPluginTheme(items.find(p => p.view.theme) ?? null);
  }
  function discard(slot: Slot) {
    slot.controller.abort();
    slot.queue.clear();
    slots.delete(slot.target.id);
    clearPluginUi(slot.target.id);
  }
  function clear() {
    for (const slot of slots.values()) discard(slot);
    clearPluginUi();
    render();
  }
  function block(slot: Slot, error: unknown) {
    slot.failed = true;
    slot.item = undefined;
    slot.queue.clear();
    clearPluginUi(slot.target.id);
    render();
    hooks.fault(slot.target.id, error instanceof Error ? error.message : '插件运行中断。');
  }

  async function run(slot: Slot, event: PluginEvent) {
    const { target, info } = slot;
    const { manifest } = info;
    const story = captureStory(hooks.state);
    const signal = slot.controller.signal;
    const live = () => owned(slot) && !signal.aborted && storyCurrent(hooks.state, story);
    const authorized = async () => {
      if (!live()) return false;
      const lib = await pluginApi.library();
      const fresh = lib.items.find(p => p.manifest.id === target.id);
      return live() && !lib.safeMode && lib.libraryId === target.libraryId
        && !!fresh?.enabled && fresh.revision === target.revision && fresh.digest === info.digest;
    };
    const result = await limited(async () => {
      if (!live()) return;
      const snapshot = await collectContext(hooks.state, story, manifest.permissions, hooks.appearance());
      if (!live()) return;
      let item = slot.item;
      if (!item && manifest.assets.length) {
        const source = await pluginApi.source(target);
        if (!live()) return;
        if (source.digest !== info.digest || source.manifest.id !== target.id) throw new Error('插件资源已变更。');
        item = createPresentation(manifest, source.files, { panels: [], buttons: [], shortcuts: [] });
      }
      const reply = await pluginApi.run(target, event, snapshot, signal);
      if (!live()) return;
      assertReply(manifest, reply, target.revision, event.type);
      return { reply, assets: item?.assets ?? {} };
    });
    if (!result || !live()) return;
    const { reply, assets } = result;
    slot.story = story;
    slot.subscriptions = reply.subscriptions;
    slot.dialog = undefined;
    slot.item = { id: manifest.id, name: manifest.name, view: reply.view, assets };
    hooks.trace(manifest.id, { logs: reply.logs, elapsedMs: reply.elapsedMs });
    render();

    let pending: Operation | undefined;
    for (const op of reply.actions) {
      if (op.type === 'ui.toast') showToast(manifest.name + ' · ' + op.text.slice(0, 300));
      else if (op.type === 'ui.dialog') {
        const panel = op.panel;
        slot.dialog = panel;
        showPluginDialog(slot.item, panel, (id, key) => {
          if (slot.dialog === panel && owned(slot)) void click(id, key, panel);
        });
      } else pending = op;
    }
    if (!pending || !live()) return;
    if (!await authorized()) {
      if (live()) throw new Error('插件授权已失效。');
      return;
    }
    const response = await hooks.effect(pending, { info, story, signal, live, authorized });
    if (response && live()) slot.queue.set(response.type, response);
  }

  function schedule(slot: Slot, event: PluginEvent): Promise<void> {
    slot.queue.set(event.type, event);
    if (!slot.working) {
      slot.working = Promise.resolve().then(async () => {
        try {
          while (owned(slot) && slot.queue.size) {
            const event = slot.queue.values().next().value;
            if (!event) break;
            slot.queue.delete(event.type);
            if (event.type === 'action') {
              const clicked = slot.clicked;
              slot.clicked = undefined;
              if (!clicked || !storyCurrent(hooks.state, clicked)) continue;
            }
            const story = captureStory(hooks.state);
            try { await run(slot, event); }
            catch (error) {
              if (owned(slot) && storyCurrent(hooks.state, story)) block(slot, error);
            }
          }
        } finally { slot.working = undefined; }
      });
    }
    return slot.working;
  }

  async function click(id: string, key: string, dialog?: PanelSpec) {
    const slot = slots.get(id);
    if (!slot || !owned(slot) || slot.working || !slot.item || !slot.story) return;
    if (dialog && slot.dialog !== dialog) return;
    if (!allowsButton(slot.item.view, key, dialog)) return;
    if (scoped(slot) && (!storyCurrent(hooks.state, slot.story) || hooks.state.chatUnavailable || hooks.state.generating)) {
      showToast('会话正在变化，请等当前内容载入后再试。');
      return;
    }
    slot.dialog = undefined;
    slot.clicked = captureStory(hooks.state);
    await schedule(slot, { type: 'action', id: key });
  }
  async function emit(event: PluginEvent) {
    const jobs: Promise<void>[] = [];
    for (const slot of slots.values()) {
      if (!owned(slot)) continue;
      const selected = event.type === 'character' || event.type === 'session';
      const rebind = selected && scoped(slot) && (!slot.story || !storyCurrent(hooks.state, slot.story));
      if (rebind) {
        slot.controller.abort();
        slot.controller = new AbortController();
        slot.queue.delete('action');
        for (const type of ['modelResult', 'mediaResult', 'result'] as const) slot.queue.delete(type);
        slot.item = undefined;
        slot.dialog = undefined;
        render();
      }
      if (slot.subscriptions.includes(event.type)) {
        if (rebind) slot.queue.delete('start');
        jobs.push(schedule(slot, event));
      } else if ((rebind || !slot.story) && !slot.queue.has('session') && !slot.queue.has('character')) {
        jobs.push(schedule(slot, { type: 'start' }));
      }
    }
    await Promise.all(jobs);
  }
  async function sync(library: PluginLibrary, retry?: string, changed?: string) {
    const desired = library.safeMode ? [] : library.items.filter(p => p.enabled);
    for (const slot of slots.values()) {
      const current = desired.find(p => p.manifest.id === slot.target.id);
      if (!current || current.revision !== slot.target.revision || current.digest !== slot.info.digest
          || library.libraryId !== slot.target.libraryId || (retry === slot.target.id && slot.failed)) discard(slot);
    }
    const jobs: Promise<void>[] = [];
    for (const info of desired) {
      const id = info.manifest.id;
      if (slots.has(id)) continue;
      const slot: Slot = {
        info, target: targetOf(library.libraryId, info), queue: new Map(), subscriptions: [], controller: new AbortController(),
      };
      slots.set(id, slot);
      jobs.push(schedule(slot, { type: changed === id ? 'settings' : 'start' }));
    }
    render();
    await Promise.all(jobs);
  }
  async function stop(id: string) {
    const slot = slots.get(id);
    if (!slot) return;
    discard(slot);
    render();
    if (slot.failed || slot.working) return;
    // Never keep a broken plugin installed or enabled because its own stop hook threw.
    try { await limited(() => pluginApi.run(slot.target, { type: 'stop' }, { appearance: hooks.appearance() })); }
    catch { /* 下一次提交以服务端代次为准。 */ }
  }
  return { sync, emit, click, stop, clear };
}
