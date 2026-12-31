import { shallowReactive, watch } from 'vue';
import { showToast } from '../composables/useFeedback';
import { safeModeActive } from '../composables/useSafeMode';
import { paletteId, isDark } from '../theme';
import type { useAppStore } from '../store';
import type { PluginEvent, RunResult } from './contract';
import { createManagement } from './management';
import { bindPluginEvents } from './presentation';
import { createRuntime, type Intent, type Operation } from './runtime';

type Trace = Pick<RunResult, 'logs' | 'elapsedMs'>;

export function createPluginHost(app: ReturnType<typeof useAppStore>) {
  const failures = shallowReactive(new Map<string, string>());
  const stats = shallowReactive(new Map<string, Trace>());
  let closed = false;
  let reloadFaults = false;
  let detach: (() => void) | undefined;

  async function effect(op: Operation, intent: Intent): Promise<PluginEvent | undefined> {
    const { info, story, signal, live, authorized } = intent;
    const name = info.manifest.name;
    const type = op.type === 'media.pick' ? 'mediaResult' : op.type === 'model.generate' ? 'modelResult' : 'result';
    try {
      if (op.type === 'media.pick') {
        const { pickPluginMedia } = await import('./picker');
        if (!live()) return;
        const media = await pickPluginMedia(name, op.kind, signal);
        return media && await authorized() ? { type, ok: true, media } : { type, ok: false };
      }
      if (op.type === 'model.generate') {
        const { runModel } = await import('./model');
        const text = await runModel(name, op.prompt, op.maxTokens, live, signal, authorized);
        if (!await authorized()) return;
        return { type, ok: true, text };
      }
      if (op.type === 'plugin.uninstall') {
        if (await management.uninstall(info, false)) return;
        return { type: 'result', ok: false };
      }
      const { applyChange } = await import('./mutations');
      if (!live()) return;
      const ok = await applyChange(name, op, app, story, authorized);
      if (ok && live()) showToast(op.type === 'chat.draft' ? '已替换草稿，尚未发送。' : '已保存改动。', 'success');
      return { type: 'result', ok };
    } catch (cause) {
      if (live() && !(cause instanceof Error && cause.name === 'AbortError')) {
        showToast(cause instanceof Error ? cause.message : '插件操作未能完成。', 'error');
      }
      // Plugins only receive success or failure. Internal error messages stay in the trusted UI.
      return { type, ok: false };
    }
  }

  const runtime = createRuntime({
    state: app, effect,
    appearance: () => ({
      dark: isDark.value, theme: paletteId.value || 'default', mobile: typeof window !== 'undefined' && window.innerWidth < 760,
    }),
    trace(id, result) {
      stats.set(id, result);
      failures.delete(id);
    },
    fault(id, message) {
      failures.set(id, message);
      stats.delete(id);
      showToast('插件 ' + id + ' 运行中断，已移除其界面。可在扩展管理中检查。', 'error');
      reloadFaults = true;
      queueMicrotask(reconcile);
    },
  });
  const management = createManagement(runtime, () => safeModeActive.value);
  const { library, loading, busy } = management;

  function reconcile() {
    if (!reloadFaults || busy.value || loading.value || closed) return;
    reloadFaults = false;
    void management.refresh();
  }
  const stopReconcile = watch([loading, busy], reconcile);
  const stopSafe = watch(safeModeActive, enabled => {
    if (enabled) runtime.clear();
    else if (library.value) void management.refresh();
  }, { flush: 'sync' });
  const stopLibrary = watch([library, safeModeActive], ([lib, safe], [prior]) => {
    if (lib?.libraryId !== prior?.libraryId) {
      failures.clear();
      stats.clear();
    }
    const enabled = lib && !lib.safeMode && !safe ? lib.items.filter(p => p.enabled) : [];
    for (const id of [...stats.keys(), ...failures.keys()]) if (!enabled.some(p => p.manifest.id === id)) {
      stats.delete(id);
      failures.delete(id);
    }
    const needed = enabled.some(p => p.manifest.permissions.some(c => c === 'events' || c.includes('.')));
    if (needed && !detach) detach = bindPluginEvents(event => { void runtime.emit(event); });
    if (!needed && detach) {
      detach();
      detach = undefined;
    }
  }, { flush: 'sync' });

  function close() {
    closed = true;
    detach?.();
    stopSafe();
    stopReconcile();
    stopLibrary();
    management.close();
    failures.clear();
    stats.clear();
  }
  return { ...management, close, stats, failures };
}

export type PluginHost = ReturnType<typeof createPluginHost>;
