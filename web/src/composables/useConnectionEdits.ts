import { CONNECTION_EXIT } from './connectionExit';
import { computed, hasInjectionContext, inject, onScopeDispose, ref, watch, type Ref } from 'vue';
import { useAppStore } from '../store';
import {
  getAuxApiConfig, getConnectionFallbacks, saveAuxApiConfig, saveConnectionFallbacks,
  type AuxApiConfig, type ConnectionFallbacksMap,
} from '../api/auxApi';
import { withConnectionLock, type useConnectionProfiles } from './useConnectionProfiles';
import { askConfirm, showToast } from './useFeedback';

function normalizeAux(v: AuxApiConfig): AuxApiConfig {
  const enabled = v.apply_preset_framing !== false && v.preset_id !== '__none__';
  return { connection_id: v.connection_id ?? '', model_override: v.model_override ?? '',
    apply_preset_framing: enabled, preset_id: enabled ? (v.preset_id ?? '') : '__none__' };
}

const asText = (map: ConnectionFallbacksMap) => Object.fromEntries(
  Object.entries(map).map(([id, lines]) => [id, lines.join('\n')]),
);
const same = (a: AuxApiConfig, b: AuxApiConfig) => JSON.stringify(normalizeAux(a)) === JSON.stringify(normalizeAux(b));

export function useConnectionEdits(profile: ReturnType<typeof useConnectionProfiles>) {
  const auxConfig = ref(normalizeAux({ connection_id: '', model_override: '' }));
  const savedAux = ref<AuxApiConfig | null>(null);
  const savingAux = ref(false);
  const savingGroup = ref(false);
  const fallbackTextByConn = ref<Record<string, string>>({});
  const savedFallbacks = ref<Record<string, string> | null>(null);
  const auxDirty = computed(() => !!savedAux.value && !same(auxConfig.value, savedAux.value));
  const fallbackDirty = computed(() => !!savedFallbacks.value && profile.drafts.value.some(
    d => d.id && (fallbackTextByConn.value[d.id] ?? '') !== (savedFallbacks.value?.[d.id] ?? ''),
  ));
  const busy = computed(() => savingGroup.value || savingAux.value || profile.saving.value);
  const pendingGroups = computed(() => [
    ...(profile.dirty.value ? ['主连接'] : []),
    ...(fallbackDirty.value ? ['备用地址'] : []),
    ...(auxDirty.value ? ['副 API'] : []),
  ]);

  async function loadAuxConfig() {
    try {
      const result = normalizeAux(await getAuxApiConfig());
      savedAux.value = result;
      auxConfig.value = { ...result };
    } catch {
      showToast('副 API 加载失败，请重新打开设置后重试', 'error');
    }
  }

  async function onSaveAuxConfig() {
    if (!savedAux.value || savingAux.value) return;
    savingAux.value = true;
    const submitted = normalizeAux(auxConfig.value);
    try {
      const result = normalizeAux(await saveAuxApiConfig({ ...submitted, model_override: submitted.model_override.trim() }));
      if (same(auxConfig.value, submitted)) auxConfig.value = { ...result };
      savedAux.value = result;
      showToast(auxDirty.value ? '副 API 已保存，仍有新修改' : '已保存全局副 API', 'success');
    } catch {
      showToast('副 API 保存失败，输入已保留，请重试', 'error');
    } finally {
      savingAux.value = false;
    }
  }

  async function loadFallbacks() {
    try {
      const next = asText(await getConnectionFallbacks());
      savedFallbacks.value = next;
      fallbackTextByConn.value = { ...next };
    } catch {
      showToast('备用地址加载失败，请重新打开设置后重试', 'error');
    }
  }

  async function onSaveConnectionsAndFallbacks() {
    if (savingGroup.value || profile.saving.value || !profile.ready.value) return;
    const main = profile.dirty.value;
    const ids = profile.drafts.value.map(d => d.id).filter(Boolean);
    const submitted = { ...fallbackTextByConn.value };
    const before = savedFallbacks.value;
    const changed = ids.filter(id => before && (before[id] ?? '') !== (submitted[id] ?? ''));
    if (!main && !changed.length) return;
    savingGroup.value = true;
    try {
      if (main) {
        await profile.save();
        if (profile.feedback.value?.kind === 'err') return;
      }
      if (!changed.length) return;
      const saved = await withConnectionLock(async () => {
        const latest = await getConnectionFallbacks();
        for (const id of changed) {
          const lines = (submitted[id] ?? '').split(/\r?\n/).map(line => line.trim()).filter(Boolean);
          const remote = (latest[id] ?? []).join('\n');
          if (remote !== (before?.[id] ?? '') && remote !== lines.join('\n')) throw new Error('冲突');
          if (lines.length) latest[id] = lines;
          else delete latest[id];
        }
        return asText(await saveConnectionFallbacks(latest));
      });
      const next = { ...saved };
      for (const id of ids) {
        const current = fallbackTextByConn.value[id] ?? '';
        if (current !== (submitted[id] ?? '')) next[id] = current;
      }
      fallbackTextByConn.value = next;
      savedFallbacks.value = saved;
      profile.feedback.value = { kind: 'ok', text: main ? '主连接和备用地址已保存' : '备用地址已保存' };
    } catch (e) {
      const reason = e instanceof Error && e.message === '冲突' ? '与另一窗口的修改冲突' : '保存失败';
      profile.feedback.value = { kind: 'err', text: `${main ? '主连接已保存，' : ''}备用地址${reason}，输入已保留` };
    } finally {
      savingGroup.value = false;
    }
  }

  return { auxConfig, savedAux, savedFallbacks, savingAux, savingGroup, fallbackTextByConn, pendingGroups,
    busy, loadAuxConfig, loadFallbacks, onSaveAuxConfig, onSaveConnectionsAndFallbacks };
}

// 所有关闭路径都会修改同一个开关，在组件卸载前保留当前编辑页面。
export function guardConnectionExit(pending: Ref<string[]>, busy: Ref<boolean>) {
  const store = useAppStore();
  let asking = false;
  let confirmed = false;
  let active = true;
  async function decide(nested: boolean): Promise<'return' | 'discard' | 'stay'> {
    if (!active || asking) return 'stay';
    if (busy.value) {
      showToast('正在处理修改，请稍候再关闭', 'info');
      return 'stay';
    }
    if (!pending.value.length) return 'return';
    asking = true;
    try {
      const discard = await askConfirm({
        title: '放弃未保存的修改？',
        message: pending.value.join('、') + (nested ? '尚未保存。返回后将放弃这些修改。' : '尚未保存，关闭后将丢失本次修改。'),
        confirmText: nested ? '放弃并返回' : '放弃并关闭', cancelText: '继续编辑', danger: true,
      });
      if (!discard || !active || busy.value) return 'stay';
      if (!nested) {
        confirmed = true;
        store.settingsOpen = false;
      }
      return 'discard';
    } finally {
      asking = false;
    }
  }
  const register = hasInjectionContext() ? inject(CONNECTION_EXIT, null) : null;
  const unregister = register?.(() => decide(true));
  onScopeDispose(() => { active = false; unregister?.(); });
  watch(() => store.settingsOpen, open => {
    if (open || confirmed || (!pending.value.length && !busy.value)) return;
    store.settingsOpen = true;
    void decide(false);
  }, { flush: 'sync' });
  const beforeUnload = (event: BeforeUnloadEvent) => {
    if (pending.value.length || busy.value) {
      event.preventDefault();
      event.returnValue = true;
    }
  };
  if (typeof window !== 'undefined') {
    window.addEventListener('beforeunload', beforeUnload);
    onScopeDispose(() => window.removeEventListener('beforeunload', beforeUnload));
  }
}
