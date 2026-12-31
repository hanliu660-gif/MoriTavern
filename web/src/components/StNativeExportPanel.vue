<script setup lang="ts">
// SillyTavern 7 类原生格式双向导出面板（导出的文件可直接放回 SillyTavern 使用）。
import { onMounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import * as api from '../api';
import type { PresetLibraryMeta, SessionWithCharacter } from '../api';
import { saveBlobFile } from '../exportFile';
import { reportExportSuccess } from '../composables/useExportFeedback';

const emit = defineEmits<{ busy: [value: boolean] }>();
const store = useAppStore();
const { characters, worldBooks, currentCharacterId, currentSessionId } = storeToRefs(store);

const presets = ref<PresetLibraryMeta[]>([]);
const sessions = ref<SessionWithCharacter[]>([]);
const selectedCharId = ref('');
const selectedSessionId = ref('');
const selectedWbId = ref('');
const selectedPresetId = ref('');
const busyKey = ref('');
const statusMsg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

async function loadOptions(): Promise<void> {
  const [presetRes, sessRes, chars, books] = await Promise.allSettled([
    api.listPresets(),
    api.listAllSessions(),
    characters.value.length ? undefined : store.loadCharacters(false),
    worldBooks.value.length ? undefined : store.loadWorldBooks(),
  ]);
  if ([presetRes, sessRes, chars, books].some(r => r.status === 'rejected')) {
    statusMsg.value = { kind: 'err', text: '部分内容加载失败，请重新打开单项导出。' };
  }
  if (presetRes.status === 'fulfilled') {
    presets.value = presetRes.value.presets;
    selectedPresetId.value = presetRes.value.active_id || presets.value[0]?.id || '';
  }
  if (sessRes.status === 'fulfilled') {
    sessions.value = sessRes.value;
  }
  selectedCharId.value = currentCharacterId.value || characters.value[0]?.id || '';
  selectedSessionId.value = sessions.value.find(s => s.id === currentSessionId.value)?.id || sessions.value[0]?.id || '';
  selectedWbId.value = worldBooks.value[0]?.id || '';
}

async function runDownload(
  key: string,
  label: string,
  fetcher: () => Promise<api.DownloadedAsset>,
): Promise<void> {
  if (busyKey.value) return;
  busyKey.value = key;
  emit('busy', true);
  statusMsg.value = null;
  try {
    const asset = await fetcher();
    const res = await saveBlobFile(asset.fileName, asset.blob);
    if (!res.saved) return;
    statusMsg.value = { kind: 'ok', text: reportExportSuccess(res, `已导出 ${label}`) };
  } catch (e) {
    statusMsg.value = { kind: 'err', text: `导出${label}失败：${(e as Error).message}` };
  } finally {
    busyKey.value = '';
    emit('busy', false);
  }
}

onMounted(() => {
  void loadOptions().catch(() => {
    statusMsg.value = { kind: 'err', text: '部分内容加载失败，请重新打开单项导出。' };
  });
});
</script>

<template>
  <div class="stx-root">
    <p class="sv-note">选择一项导出为酒馆兼容文件。会话的 JSONL 文件会保留备选回复。</p>
    <div v-if="statusMsg" class="sv-feedback" :class="statusMsg.kind === 'err' ? 'err' : 'ok'">
      {{ statusMsg.text }}
    </div>
    <div class="stx-grid">
      <!-- 1. 角色卡 -->
      <div class="stx-item">
        <b>角色卡</b>
        <select v-model="selectedCharId" aria-label="导出角色卡" class="sv-select sm">
          <option v-if="characters.length === 0" value="">暂无角色卡</option>
          <option v-for="c in characters" :key="c.id" :value="c.id">{{ c.chara_name || c.name }}</option>
        </select>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!selectedCharId || !!busyKey"
          @click="runDownload('char', '角色卡 PNG', () => api.exportCharacterStPng(selectedCharId))"
        >
          {{ busyKey === 'char' ? '导出中…' : '导出 PNG' }}
        </button>
      </div>

      <!-- 2. 聊天记录 -->
      <div class="stx-item">
        <b>会话</b>
        <select v-model="selectedSessionId" aria-label="导出会话" class="sv-select sm">
          <option v-if="sessions.length === 0" value="">暂无会话</option>
          <option v-for="s in sessions" :key="s.id" :value="s.id">
            {{ s.character_name || '角色' }} · {{ s.title || s.id.slice(0, 8) }}
          </option>
        </select>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!selectedSessionId || !!busyKey"
          @click="runDownload('chat', '聊天 .jsonl', () => api.exportChatStJsonl(selectedSessionId))"
        >
          {{ busyKey === 'chat' ? '导出中…' : '导出 JSONL' }}
        </button>
      </div>

      <!-- 3. 世界书 -->
      <div class="stx-item">
        <b>独立世界书</b>
        <select v-model="selectedWbId" aria-label="导出世界书" class="sv-select sm">
          <option v-if="worldBooks.length === 0" value="">暂无独立世界书</option>
          <option v-for="w in worldBooks" :key="w.id" :value="w.id">{{ w.name }}</option>
        </select>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!selectedWbId || !!busyKey"
          @click="runDownload('wb', '世界书 JSON', () => api.exportWorldBookStJson(selectedWbId))"
        >
          {{ busyKey === 'wb' ? '导出中…' : '导出 JSON' }}
        </button>
      </div>

      <!-- 4. ST 预设 -->
      <div class="stx-item">
        <b>预设</b>
        <select v-model="selectedPresetId" aria-label="导出预设" class="sv-select sm">
          <option v-if="presets.length === 0" value="">暂无预设</option>
          <option v-for="p in presets" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!selectedPresetId || !!busyKey"
          @click="runDownload('preset', '预设 JSON', () => api.exportPresetStJson(selectedPresetId))"
        >
          {{ busyKey === 'preset' ? '导出中…' : '导出 JSON' }}
        </button>
      </div>

      <!-- 5. 全局正则 -->
      <div class="stx-item">
        <b>全局正则</b>
        <span class="sv-note stx-zero-margin">全部全局正则脚本</span>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!!busyKey"
          @click="runDownload('regex', '全局正则 JSON', () => api.exportRegexScriptsStJson())"
        >
          {{ busyKey === 'regex' ? '导出中…' : '导出 JSON' }}
        </button>
      </div>

      <!-- 6. 快速回复 -->
      <div class="stx-item">
        <b>快速回复</b>
        <span class="sv-note stx-zero-margin">保留顺序及启用状态</span>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!!busyKey"
          @click="runDownload('qr', '快速回复 JSON', () => api.exportQuickRepliesStJson())"
        >
          {{ busyKey === 'qr' ? '导出中…' : '导出 JSON' }}
        </button>
      </div>

      <!-- 7. 人设面具 -->
      <div class="stx-item">
        <b>人设面具</b>
        <span class="sv-note stx-zero-margin">可在酒馆恢复人设面具</span>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!!busyKey"
          @click="runDownload('persona', '人设面具 JSON', () => api.exportUserPersonaStJson())"
        >
          {{ busyKey === 'persona' ? '导出中…' : '导出 JSON' }}
        </button>
      </div>
    </div>

  </div>
</template>
<style scoped>
.stx-root { display: grid; gap: 10px; }
.stx-grid { display: grid; grid-template-columns: minmax(0, 1fr); }
.stx-item { display: grid; align-items: center; grid-template-columns: 9em minmax(0, 1fr) 8em; gap: 10px; padding: 12px 0; border-bottom: 1px solid var(--sv-line); font-size: var(--text-sm); }
.stx-item select { min-width: 0; max-width: 100%; }
.stx-zero-margin, .sv-note { margin: 0; }
@media (max-width: 680px) {
  .stx-item { grid-template-columns: minmax(0,1fr) auto; gap: 6px; }
  .stx-item b { grid-column: 1 / -1; }
}
</style>
