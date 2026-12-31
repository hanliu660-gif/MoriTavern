import { computed, inject, provide, ref, shallowRef, watch, type InjectionKey } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { safeModeActive } from '../../composables/useSafeMode';
import { useActiveScriptPreset } from '../../composables/useActiveScriptPreset';
import { declaresMvuActions } from '../../composables/scriptShortcuts';
import {
  enabledGlobalScripts, ensureGlobalScriptsLoaded, type ScriptPanelTarget,
} from '../../composables/useGlobalTavernScripts';
import { enabledCardScriptsOf, presetScriptsOf } from '../../cardScripts';
import { analyzeTavernScriptCapabilities } from '../../utils/tavernScriptDetect';

// 画布与快捷栏必须识别同一批可显示面板的脚本；调用方保留各自的排列和来源顺序。
export function scriptPanelsOf(
  list: ReturnType<typeof presetScriptsOf>,
  scope: ScriptPanelTarget['scope'],
  fromShortcut = false,
): ScriptPanelTarget[] {
  return list.filter(item => item.enabled && item.content.trim() &&
    analyzeTavernScriptCapabilities(item.content, item.buttons?.filter(button => button.visible).length ?? 0).hasPanelUi,
  ).map(item => ({ ...item, scope, ...(fromShortcut ? { fromShortcut } : {}) }));
}

// 在阅读器创建一次来源，快捷栏、面板抽屉和卡片正文共用有效预设。
function createSource() {
  const store = useAppStore();
  const { currentCharacterId, currentScriptAuthorized, currentScriptHash, promptInject } = storeToRefs(store);
  const preset = useActiveScriptPreset(currentCharacterId, promptInject);
  const card = shallowRef<ReturnType<typeof enabledCardScriptsOf>>([]);
  const pendingMvu = ref(false);
  const loading = ref(false);
  const failed = ref(false);

  // 切卡、撤销授权或脚本变化时立即撤下旧入口。列表本身不运行脚本。
  watch([currentCharacterId, currentScriptAuthorized, currentScriptHash, safeModeActive],
    async ([id, authorized, hash, safe], _, cleanup) => {
      let stale = false;
      cleanup(() => { stale = true; });
      card.value = [];
      pendingMvu.value = false;
      failed.value = false;
      loading.value = !safe;
      if (safe) return;
      try {
        await ensureGlobalScriptsLoaded();
        if (stale || !hash || !id) return;
        const detail = await store.fetchCharacterDetail(id);
        if (stale || detail?.id !== id) return;
        const scripts = enabledCardScriptsOf(detail);
        if (authorized) card.value = scripts;
        else pendingMvu.value = scripts.some(declaresMvuActions);
      } catch {
        if (!stale) failed.value = true;
      } finally {
        if (!stale) loading.value = false;
      }
    }, { immediate: true, flush: 'sync' });

  const panels = computed(() => {
    if (safeModeActive.value) return [];
    return [
      ...(currentScriptAuthorized.value ? scriptPanelsOf(card.value, 'character', true) : []),
      ...scriptPanelsOf(presetScriptsOf(preset.value), 'preset', true),
      ...scriptPanelsOf(enabledGlobalScripts.value, 'global', true),
    ];
  });
  return { preset, panels, loading, failed, pendingMvu, hasCardScripts: computed(() => card.value.length > 0) };
}

const sourceKey: InjectionKey<ReturnType<typeof createSource>> = Symbol('reader-script-panels');
export function provideReaderScriptPanels() {
  const source = createSource();
  provide(sourceKey, source);
  return source;
}
export function useReaderScriptPanels() {
  return inject(sourceKey, null);
}
export function usePanelList() {
  return useReaderScriptPanels() ?? createSource();
}
