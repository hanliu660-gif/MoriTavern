// MoriTavern 统一开放宿主 SDK（window.MoriTavern v1 契约）。
// - 保留现有 window.KedaiUI 别名完全兼容；
// - 暴露稳定、声明式、安全的公共命名空间：version / capabilities / themes / events / ui / extensions；
// - 启动及工坊变更时自动把所有已启用的第三方主题包注册到 themeRegistry（安全模式下全部自动卸载）。
import { themeRegistry, type ThemeDefinition } from '../theme/registry';
import { showToast } from '../composables/useFeedback';
import { listExtensions, type InstalledExtensionRecord } from '../api/extensions';
import {
  listQuickBarRuntimeActions,
  openQuickBarManager,
  registerQuickBarAction,
  unregisterQuickBarAction,
  type QuickBarRuntimeAction,
} from '../utils/quickBar';

export const MORI_API_VERSION = 1;

export type MoriEventHandler = (payload?: unknown) => void;

const eventBus = new Map<string, Set<MoriEventHandler>>();
const registeredExtThemeIds = new Set<string>();

export function emitMoriEvent(event: string, payload?: unknown): void {
  const listeners = eventBus.get(event);
  if (!listeners) return;
  for (const fn of listeners) {
    try {
      fn(payload);
    } catch {
      /* 隔离第三方监听器异常，不影响宿主主流程 */
    }
  }
}

export function onMoriEvent(event: string, handler: MoriEventHandler): () => void {
  if (typeof handler !== 'function') return () => {};
  let set = eventBus.get(event);
  if (!set) {
    set = new Set();
    eventBus.set(event, set);
  }
  set.add(handler);
  return () => {
    set?.delete(handler);
  };
}

/** 同步后端已安装且启用的第三方皮肤包到前端 ThemeRegistry；安全模式下全部卸载。 */
export function applyInstalledThemeRecords(
  records: InstalledExtensionRecord[],
  safeMode: boolean,
): string[] {
  const desired = new Map<string, ThemeDefinition>();
  if (!safeMode) {
    for (const rec of records) {
      if (rec.kind === 'theme' && rec.enabled && rec.theme_payload) {
        const tp = rec.theme_payload;
        desired.set(tp.id, {
          id: tp.id,
          name: tp.name,
          description: tp.description || rec.description || '社区皮肤包',
          tokens: tp.tokens,
          css: tp.css || undefined,
          className: tp.class_name || undefined,
        });
      }
    }
  }

  for (const oldId of [...registeredExtThemeIds]) {
    if (!desired.has(oldId)) {
      themeRegistry.unregister(oldId);
      registeredExtThemeIds.delete(oldId);
    }
  }

  const activeIds: string[] = [];
  for (const [id, def] of desired.entries()) {
    if (registeredExtThemeIds.has(id)) {
      themeRegistry.unregister(id);
    }
    if (themeRegistry.register(def)) {
      registeredExtThemeIds.add(id);
      activeIds.push(id);
    }
  }
  emitMoriEvent('extensions:themes-synced', { ids: activeIds, safeMode });
  return activeIds;
}

export async function syncInstalledThemeExtensions(): Promise<string[]> {
  try {
    const res = await listExtensions();
    return applyInstalledThemeRecords(res.extensions ?? [], Boolean(res.safe_mode));
  } catch {
    return [];
  }
}

export interface MoriTavernPublicApi {
  readonly apiVersion: number;
  readonly capabilities: Readonly<{
    themes: boolean;
    widgets: boolean;
    promptInspector: boolean;
    quickBar: boolean;
    nativeDialects: readonly string[];
    tavernHelperSandbox: boolean;
  }>;
  readonly themes: Readonly<{
    register: (def: ThemeDefinition) => boolean;
    unregister: (id: string) => boolean;
    list: typeof themeRegistry.list;
    apply: typeof themeRegistry.apply;
    getActive: typeof themeRegistry.getActive;
  }>;
  readonly events: Readonly<{
    on: typeof onMoriEvent;
    emit: typeof emitMoriEvent;
  }>;
  readonly ui: Readonly<{
    toast: (message: string, kind?: 'info' | 'success' | 'error') => void;
  }>;
  readonly extensions: Readonly<{
    syncThemes: typeof syncInstalledThemeExtensions;
  }>;
  readonly quickBar: Readonly<{
    register: (action: QuickBarRuntimeAction) => () => void;
    unregister: (id: string) => boolean;
    list: () => QuickBarRuntimeAction[];
    openManager: () => void;
  }>;
}

export function buildMoriPublicApi(): MoriTavernPublicApi {
  return Object.freeze({
    apiVersion: MORI_API_VERSION,
    capabilities: Object.freeze({
      themes: true,
      widgets: true,
      promptInspector: true,
      quickBar: true,
      nativeDialects: Object.freeze(['chat-completions', 'responses', 'anthropic', 'gemini']),
      tavernHelperSandbox: true,
    }),
    themes: Object.freeze({
      register: (def: ThemeDefinition) => themeRegistry.register(def),
      unregister: (id: string) => themeRegistry.unregister(id),
      list: () => themeRegistry.list(),
      apply: (id: string, opts?: { persist?: boolean; suppressTransitions?: boolean }) =>
        themeRegistry.apply(id, opts),
      getActive: () => themeRegistry.getActive(),
    }),
    events: Object.freeze({
      on: onMoriEvent,
      emit: emitMoriEvent,
    }),
    ui: Object.freeze({
      toast: (message: string, kind: 'info' | 'success' | 'error' = 'info') =>
        showToast(String(message ?? ''), kind),
    }),
    extensions: Object.freeze({
      syncThemes: syncInstalledThemeExtensions,
    }),
    quickBar: Object.freeze({
      register: registerQuickBarAction,
      unregister: unregisterQuickBarAction,
      list: listQuickBarRuntimeActions,
      openManager: openQuickBarManager,
    }),
  });
}

declare global {
  interface Window {
    MoriTavern?: MoriTavernPublicApi;
  }
}

export function installMoriPublicApi(): MoriTavernPublicApi {
  const api = buildMoriPublicApi();
  if (typeof window !== 'undefined') {
    window.MoriTavern = api;
    try {
      window.dispatchEvent(new CustomEvent('mori:ready', { detail: { apiVersion: MORI_API_VERSION } }));
    } catch {
      /* 忽略极端环境下 CustomEvent 不可用 */
    }
  }
  return api;
}
