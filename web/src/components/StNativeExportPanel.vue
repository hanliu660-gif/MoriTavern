<script setup lang="ts">
// SillyTavern 7 类原生格式双向导出面板（导出的文件可直接放回 SillyTavern 使用）。
import { onMounted, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import * as api from '../api';
import type { PresetLibraryMeta, SessionWithCharacter } from '../api';
import { saveBlobFile } from '../exportFile';
import { reportExportSuccess } from '../composables/useExportFeedback';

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
  if (characters.value.length === 0) await store.loadCharacters(false);
  if (worldBooks.value.length === 0) await store.loadWorldBooks();
  const [presetRes, sessRes] = await Promise.allSettled([
    api.listPresets(),
    api.listAllSessions(),
  ]);
  if (presetRes.status === 'fulfilled') {
    presets.value = presetRes.value.presets;
    selectedPresetId.value = presetRes.value.active_id || presets.value[0]?.id || '';
  }
  if (sessRes.status === 'fulfilled') {
    sessions.value = sessRes.value;
  }
  selectedCharId.value = currentCharacterId.value || characters.value[0]?.id || '';
  selectedSessionId.value = currentSessionId.value || sessions.value[0]?.id || '';
  selectedWbId.value = worldBooks.value[0]?.id || '';
}

async function runDownload(
  key: string,
  label: string,
  fetcher: () => Promise<api.DownloadedAsset>,
): Promise<void> {
  if (busyKey.value) return;
  busyKey.value = key;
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
  }
}

onMounted(() => {
  void loadOptions();
});
</script>

<template>
  <div class="stx-root">
    <div class="sv-field-label">
      <span class="sv-supreme yellow" /> SillyTavern 原生格式导出（可直接迁回酒馆）
    </div>
    <p class="sv-note stx-zero-margin">
      以下 7 类导出均严格对齐 SillyTavern 原生格式：PNG 双写 V2/V3、.jsonl 保留 swipes、预设保留 12 锚点、Persona 绝不写入失效的 user-default.png。
    </p>

    <div class="stx-grid">
      <!-- 1. 角色卡 -->
      <div class="stx-item">
        <b>角色卡（PNG V2/V3）</b>
        <select v-model="selectedCharId" class="sv-select sm">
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
        <b>聊天记录（.jsonl）</b>
        <select v-model="selectedSessionId" class="sv-select sm">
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
          {{ busyKey === 'chat' ? '导出中…' : '导出 .jsonl' }}
        </button>
      </div>

      <!-- 3. 世界书 -->
      <div class="stx-item">
        <b>独立世界书（JSON）</b>
        <select v-model="selectedWbId" class="sv-select sm">
          <option v-if="worldBooks.length === 0" value="">暂无独立世界书</option>
          <option v-for="w in worldBooks" :key="w.id" :value="w.id">{{ w.name }}</option>
        </select>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!selectedWbId || !!busyKey"
          @click="runDownload('wb', '世界书 JSON', () => api.exportWorldBookStJson(selectedWbId))"
        >
          {{ busyKey === 'wb' ? '导出中…' : '导出世界书' }}
        </button>
      </div>

      <!-- 4. ST 预设 -->
      <div class="stx-item">
        <b>ST 原生预设（OpenAI Settings）</b>
        <select v-model="selectedPresetId" class="sv-select sm">
          <option v-if="presets.length === 0" value="">暂无原生 ST 预设</option>
          <option v-for="p in presets" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!selectedPresetId || !!busyKey"
          @click="runDownload('preset', 'ST 预设 JSON', () => api.exportPresetStJson(selectedPresetId))"
        >
          {{ busyKey === 'preset' ? '导出中…' : '导出预设' }}
        </button>
      </div>

      <!-- 5. 全局正则 -->
      <div class="stx-item">
        <b>全局正则（ST 驼峰数组）</b>
        <span class="sv-note stx-zero-margin">可直接导入酒馆「正则扩展」</span>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!!busyKey"
          @click="runDownload('regex', '全局正则 JSON', () => api.exportRegexScriptsStJson())"
        >
          {{ busyKey === 'regex' ? '导出中…' : '导出正则' }}
        </button>
      </div>

      <!-- 6. 快速回复 -->
      <div class="stx-item">
        <b>快速回复（QR v2 JSON）</b>
        <span class="sv-note stx-zero-margin">含完整 qrList 结构与开关状态</span>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!!busyKey"
          @click="runDownload('qr', '快速回复 JSON', () => api.exportQuickRepliesStJson())"
        >
          {{ busyKey === 'qr' ? '导出中…' : '导出 QR' }}
        </button>
      </div>

      <!-- 7. 人设面具 -->
      <div class="stx-item">
        <b>人设面具（Persona JSON）</b>
        <span class="sv-note stx-zero-margin">支持酒馆 Persona Management 直接 Restore</span>
        <button
          type="button"
          class="sv-btn ghost sm"
          :disabled="!!busyKey"
          @click="runDownload('persona', '人设面具 JSON', () => api.exportUserPersonaStJson())"
        >
          {{ busyKey === 'persona' ? '导出中…' : '导出 Persona' }}
        </button>
      </div>
    </div>

    <div v-if="statusMsg" class="sv-feedback" :class="statusMsg.kind === 'err' ? 'err' : 'ok'">
      {{ statusMsg.text }}
    </div>
  </div>
</template>

<style scoped>
.stx-root { display: flex; flex-direction: column; gap: var(--space-2-5); border-top: var(--bw-thin) solid var(--sv-line); padding-top: var(--space-3); }
.stx-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: var(--space-2); }
.stx-item { border: var(--bw-thin) solid var(--sv-line); border-radius: var(--radius-md); padding: var(--space-2-5); background: var(--sv-white); display: flex; flex-direction: column; gap: var(--space-2); font-size: var(--text-xs); }
.stx-zero-margin { margin: 0; }
</style>
