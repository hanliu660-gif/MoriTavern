import { shallowRef, watch, type Ref } from 'vue';
import { getPromptInject } from '../api/settings';
import type { PromptInjectConfig, StPresetDocument } from '../api/types';
import { useCharacterPresets } from '../stores/characterPresets';

// 脚本跟随发送时的有效预设。全局存储仍供设置页编辑，不能被角色绑定覆盖。
export function useActiveScriptPreset(cid: Ref<string | null>, global: Ref<PromptInjectConfig | null>) {
  const bindings = useCharacterPresets();
  const doc = shallowRef<(StPresetDocument & { libraryId?: string }) | null>(null);
  watch([cid, () => bindings.presetBindings[cid.value ?? ''], global], async ([id, binding, cfg], old, cleanup) => {
    let stale = false;
    cleanup(() => { stale = true; });
    if (id !== old[0] || binding !== old[1] || cfg?.active_preset_id !== old[2]?.active_preset_id) doc.value = null;
    try {
      const effective = id ? await getPromptInject(id) : cfg;
      if (!stale) doc.value = effective?.mode === 'st_preset' && effective.st_preset
        ? { ...effective.st_preset, libraryId: effective.active_preset_id ?? undefined }
        : null;
    } catch {
      // 无法确认绑定时不借用其他角色或全局预设中的脚本。
      if (!stale) doc.value = null;
    }
  }, { immediate: true, flush: 'sync' });
  return doc;
}
