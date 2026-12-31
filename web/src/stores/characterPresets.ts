import { defineStore } from 'pinia';
import { ref } from 'vue';
import { bindCharacterPreset, listPresets, type PresetLibraryMeta } from '../api/presets';

// 档案和聊天顶栏共用同一份绑定；早于写入发出的列表请求不能覆盖写入结果。
export const useCharacterPresets = defineStore('characterPresets', () => {
  const presetList = ref<PresetLibraryMeta[]>([]);
  const presetBindings = ref<Record<string, string>>({});
  let revision = 0;
  let writes = 0;

  async function refresh() {
    const version = ++revision;
    const result = await listPresets();
    if (version !== revision) return;
    presetList.value = result.presets ?? [];
    if (!writes) presetBindings.value = result.character_bindings ?? {};
  }

  async function bind(cid: string, id: string | null) {
    writes++;
    try {
      const result = await bindCharacterPreset(cid, id);
      revision++;
      const next = { ...presetBindings.value };
      const value = result.character_bindings?.[cid];
      if (value) next[cid] = value;
      else delete next[cid];
      presetBindings.value = next;
    } finally {
      writes--;
    }
  }
  return { presetList, presetBindings, refresh, bind };
});
