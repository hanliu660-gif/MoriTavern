import { shallowRef, type InjectionKey } from 'vue';
import type { useAppStore } from '../store';
import { pluginApi } from './api';
import type { PluginHost } from './host';
import type { StudioSource, StudioHandle, StudioHost } from './studio-contract';
import type { PluginLibrary } from './contract';

export const PLUGINS: InjectionKey<ReturnType<typeof createPluginBridge>> = Symbol('mori-plugins');

/** The reader never waits for startup of extensions, the editor or the examples. */
export function createPluginBridge(
  app: ReturnType<typeof useAppStore>,
  loadEditor?: () => Promise<unknown>,
) {
  const host = shallowRef<PluginHost>();
  let pending: Promise<PluginHost> | undefined;
  let disposed = false;
  const editor = shallowRef<{ host: StudioHost; initial?: StudioSource }>();
  let guard: StudioHandle | undefined;
  let asking = false;
  function mountEditor(instance: StudioHandle | undefined) { guard = instance; }
  let opening: (() => boolean) | undefined;
  async function openEditor(initial?: StudioSource, active: () => boolean = () => true) {
    if (disposed || editor.value || opening?.() || !active()) return;
    const current = () => !disposed && active();
    opening = current;
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const system = await ensure();
      const library = system.library.value;
      if (!library || !current() || opening !== current) return;
      const available = () => current() && opening === current && system.library.value === library && !editor.value;
      // The manager owns navigation until the room itself can mount its close handler.
      // A failed view import must never leave a hidden editor blocking Back.
      const deadline = new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(new Error('timeout')), 10_000);
      });
      const modules = await Promise.race([
        Promise.all([import('./studioHost'), loadEditor?.()]),
        deadline,
      ]).catch(() => {
        if (available()) throw new Error('插件工作台加载失败，请重新打开。');
      });
      if (!modules || !available()) return;
      const id = library.libraryId;
      const live = (): boolean => !disposed && editor.value?.host === studio && system.library.value?.libraryId === id;
      const studio = modules[0].createStudioHost(id, live, files => system.install({ files }, live));
      editor.value = { host: studio, initial };
    } finally {
      if (timer !== undefined) clearTimeout(timer);
      if (opening === current) opening = undefined;
    }
  }
  async function leaveEditor(): Promise<boolean> {
    const active = editor.value;
    if (!active) return true;
    if (asking || !guard) return false;
    asking = true;
    try {
      if (!await guard.requestClose() || editor.value !== active) return false;
      guard = undefined;
      editor.value = undefined;
      return true;
    } finally { asking = false; }
  }
  async function ensure(seed?: PluginLibrary): Promise<PluginHost> {
    if (disposed) throw new Error('应用已关闭。');
    if (pending) return pending;
    if (host.value) return host.value;
    pending = (async () => {
      const { createPluginHost } = await import('./host');
      if (disposed) throw new Error('应用已关闭。');
      const instance = createPluginHost(app);
      host.value = instance;
      await instance.refresh(undefined, undefined, seed);
      return instance;
    })();
    try { return await pending; }
    finally { pending = undefined; }
  }
  async function afterReady() {
    if (disposed || pending || host.value) return;
    try {
      const lib = await pluginApi.library();
      if (!disposed && lib?.items?.some(p => p.enabled) && !lib.safeMode) await ensure(lib);
    } catch {
      // A transient bootstrap failure must not take down reading. The manager has explicit retry.
      if (!disposed) console.warn('扩展初始化未完成，可在扩展管理中重试。');
    }
  }
  function release() {
    disposed = true;
    opening = undefined;
    editor.value = undefined;
    guard = undefined;
    host.value?.close();
    host.value = undefined;
  }
  return { host, ensure, afterReady, release, editor, openEditor, mountEditor, leaveEditor };
}
