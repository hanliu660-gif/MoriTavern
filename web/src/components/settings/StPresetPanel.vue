<script setup lang="ts">
// SillyTavern 原生预设管理面板:多预设库 CRUD / 导入 / 一键切换 / 按需一键同步采样参数 /
// 完整 messages[] 装配预览 / prompt_order 顺序与 RELATIVE/ABSOLUTE 深度编辑。
import { ref, computed, watch, onMounted } from 'vue';
import * as api from '../../api';
import { askConfirm } from '../../composables/useFeedback';
import { openScriptPanel, upsertGlobalScriptsFromImport } from '../../composables/useGlobalTavernScripts';
import { isAndroid } from '../../platform';
import { useAppStore } from '../../store';
import { FLOOR_ROLE_LABELS } from '../../composables/usePromptInject';
import { summarizeStandaloneTavernScript } from '../../utils/tavernScriptDetect';

const PAGE_SIZE = 40;
const BUILTIN_DEFAULT_PRESET_ID = '__builtin_default__';

interface PresetOptionItem extends api.PresetLibraryMeta {
  is_builtin?: boolean;
}

const PINNED_IDS = new Set([
  'main',
  'worldInfoBefore',
  'worldInfoAfter',
  'charDescription',
  'charPersonality',
  'scenario',
  'personaDescription',
  'dialogueExamples',
  'chatHistory',
  'nsfw',
  'jailbreak',
  'enhanceDefinitions',
]);

const props = defineProps<{
  draft: api.PromptInjectConfig;
}>();

const emit = defineEmits<{
  (e: 'synced', config: api.PromptInjectConfig): void;
}>();

const store = useAppStore();
const presets = ref<api.PresetLibraryMeta[]>([]);
const selectedId = ref<string>('');
const busy = ref(false);
const feedback = ref('');
const feedbackErr = ref(false);
const editingId = ref<string | null>(null);
const previewOpen = ref(false);
const previewLoading = ref(false);
const previewList = ref<api.AssembledMessagePreview[]>([]);
const fileInput = ref<HTMLInputElement | null>(null);
const importPresetRegex = ref(true);
const filterQuery = ref('');
const onlyEnabled = ref(false);
const visibleLimit = ref(PAGE_SIZE);

const activeDoc = computed<api.StPresetDocument | null>(() => props.draft.st_preset ?? null);

const orderedRows = computed(() => {
  const doc = activeDoc.value;
  if (!doc) return [];
  const map = new Map<string, api.StPromptItem>();
  for (const item of doc.prompts) {
    map.set(item.identifier, item);
  }
  return doc.prompt_order
    .map((entry, index) => ({
      entry,
      item: map.get(entry.identifier) ?? null,
      index,
    }))
    .filter((row): row is { entry: api.StPromptOrderEntry; item: api.StPromptItem; index: number } =>
      row.item !== null,
    );
});

const filteredRows = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  return orderedRows.value.filter((row) => {
    if (onlyEnabled.value && !row.entry.enabled) return false;
    if (!q) return true;
    return (
      row.item.name.toLowerCase().includes(q) ||
      row.entry.identifier.toLowerCase().includes(q)
    );
  });
});

const visibleRows = computed(() => filteredRows.value.slice(0, visibleLimit.value));

watch([activeDoc, filterQuery, onlyEnabled], () => {
  visibleLimit.value = PAGE_SIZE;
});

const effectiveActiveId = computed<string>(() => {
  const draftId = props.draft.active_preset_id?.trim() ?? '';
  if (draftId && props.draft.st_preset && presets.value.some((p) => p.id === draftId)) {
    return draftId;
  }
  if (!props.draft.st_preset) {
    return BUILTIN_DEFAULT_PRESET_ID;
  }
  const serverActive = presets.value.find((p) => p.is_active)?.id;
  return serverActive ?? BUILTIN_DEFAULT_PRESET_ID;
});

const presetOptions = computed<PresetOptionItem[]>(() => {
  const activeId = effectiveActiveId.value;
  const builtin: PresetOptionItem = {
    id: BUILTIN_DEFAULT_PRESET_ID,
    name: '默认预设',
    updated_at: 0,
    prompt_count: 0,
    has_sampling: false,
    is_active: activeId === BUILTIN_DEFAULT_PRESET_ID,
    is_builtin: true,
  };
  const imported: PresetOptionItem[] = presets.value.map((p) => ({
    ...p,
    is_active: p.id === activeId,
  }));
  return [builtin, ...imported];
});

const selectedMeta = computed<PresetOptionItem | null>(
  () => presetOptions.value.find((p) => p.id === selectedId.value) ?? null,
);
const activePresetMeta = computed<PresetOptionItem | null>(
  () => presetOptions.value.find((p) => p.is_active) ?? null,
);
const isBuiltinSelected = computed(() => selectedId.value === BUILTIN_DEFAULT_PRESET_ID);

function setMsg(text: string, err = false): void {
  feedback.value = text;
  feedbackErr.value = err;
  if (!err) {
    setTimeout(() => {
      if (feedback.value === text) feedback.value = '';
    }, 3000);
  }
}

async function refreshList(): Promise<void> {
  try {
    const res = await api.listPresets();
    presets.value = res.presets;
    selectedId.value = effectiveActiveId.value;
  } catch (e) {
    selectedId.value = effectiveActiveId.value;
    setMsg(`加载预设库失败：${(e as Error).message}`, true);
  }
}

function triggerFilePick(): void {
  fileInput.value?.click();
}

async function onFilePicked(e: Event): Promise<void> {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  busy.value = true;
  try {
    // 智能识别：玩家常把独立的「酒馆助手脚本 JSON」（如卢克之光 V11.1，type:"script"、无 prompts/prompt_order）
    // 拖入预设导入框；直接给出清晰说明并支持一键转入「全局酒馆脚本」及打开独立控制面板。
    let parsedJson: unknown = null;
    try {
      parsedJson = JSON.parse(await file.text()) as unknown;
    } catch {
      parsedJson = null;
    }
    const detectedScript = parsedJson ? summarizeStandaloneTavernScript(parsedJson) : null;
    if (detectedScript) {
      const fetchNote = detectedScript.capabilities.hasFetchHook
        ? '\n\n注意：该脚本包含 ST 浏览器 fetch 发包劫持（拦截 chat-completions），MoriTavern 由 Rust 后端直连上游，该部分劫持不会生效；其控制面板与预设改写能力可在独立控制面板中使用。'
        : '\n\n导入后可在「脚本与正则 → 酒馆脚本」或聊天区脚本栏一键打开其独立控制面板。';
      const confirmed = await askConfirm({
        title: '检测到酒馆助手脚本（非标准预设）',
        message: `文件「${detectedScript.name}」是酒馆助手脚本（共 ${detectedScript.scriptCount} 项），不含标准预设的 prompts / prompt_order。${fetchNote}\n\n是否直接导入到「全局酒馆脚本」？`,
        confirmText: detectedScript.capabilities.hasPanelUi ? '导入并打开控制面板' : '导入全局脚本',
        cancelText: '取消',
      });
      if (!confirmed) {
        setMsg(`已取消：文件「${detectedScript.name}」是酒馆脚本，请前往「脚本与正则 → 酒馆脚本」导入`, true);
        return;
      }
      const { imported } = await upsertGlobalScriptsFromImport(parsedJson);
      const first = imported[0];
      if (first && detectedScript.capabilities.hasPanelUi) {
        openScriptPanel({
          id: first.id,
          name: first.name,
          content: first.content,
          info: first.info,
          buttons: first.button?.buttons,
          scope: 'global',
        });
      }
      setMsg(
        `已自动分流导入 ${imported.length} 个全局酒馆脚本「${detectedScript.name}」${
          detectedScript.capabilities.hasFetchHook ? '（ST 发包劫持不生效，面板与预设改写可用）' : ''
        }`,
      );
      return;
    }

    const res = await api.importPresetFile(file, {
      activate: true,
      importRegex: importPresetRegex.value ? 'append' : undefined,
    });
    presets.value = res.presets;
    selectedId.value = res.preset.id;
    if (res.config) {
      emit('synced', res.config);
    }
    if (res.imported_regex > 0) {
      await store.loadRegexScripts().catch(() => {});
    }
    void store.loadPresetRegexScripts(store.currentCharacterId);
    const regexNote = res.imported_regex > 0 ? `，同步导入 ${res.imported_regex} 条预设正则` : '';
    setMsg(`已导入并激活预设「${res.preset.name}」（采样参数未自动覆盖${regexNote}）`);
  } catch (err) {
    setMsg(`导入失败：${(err as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onActivateSelected(): Promise<void> {
  if (!selectedId.value || busy.value) return;
  busy.value = true;
  try {
    if (selectedId.value === BUILTIN_DEFAULT_PRESET_ID) {
      const nextCfg: api.PromptInjectConfig = {
        ...(JSON.parse(JSON.stringify(props.draft)) as api.PromptInjectConfig),
        mode: 'st_preset',
        active_preset_id: null,
        st_preset: null,
      };
      await store.savePromptInjectConfig(nextCfg);
      const synced = store.promptInject
        ? (JSON.parse(JSON.stringify(store.promptInject)) as api.PromptInjectConfig)
        : nextCfg;
      emit('synced', synced);
      void store.loadPresetRegexScripts(store.currentCharacterId);
      setMsg('已切换为「默认预设」（使用内置角色扮演提示词，已停用第三方预设正则与脚本）');
      return;
    }
    const res = await api.activatePreset(selectedId.value);
    presets.value = res.presets;
    emit('synced', res.config);
    if (typeof store.loadPromptInject === 'function') {
      void store.loadPromptInject().catch(() => {});
    }
    void store.loadPresetRegexScripts(store.currentCharacterId);
    setMsg(`已切换预设「${res.preset.name}」（未覆盖当前采样参数，已同步该预设专属正则）`);
  } catch (err) {
    setMsg(`切换失败：${(err as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onApplySampling(): Promise<void> {
  if (!selectedId.value || isBuiltinSelected.value || busy.value) return;
  busy.value = true;
  try {
    const res = await api.applyPresetSampling(selectedId.value);
    if (res.applied.length === 0) {
      setMsg('该预设未包含可同步的采样参数');
    } else {
      // 兼容旧版原生后端（v0.5.0 发送校验上限 1M）：若后端尚未升级到 2M 上限，自动钳至 1M 防发送报生成参数超限
      if (res.settings.max_context_tokens > 1_048_576) {
        try {
          await api.saveSettings({ max_context_tokens: res.settings.max_context_tokens });
        } catch {
          await api.saveSettings({ max_context_tokens: 1_048_576 }).catch(() => {});
        }
      }
      await store.loadSettings();
      setMsg(`已按需同步采样参数：${res.applied.join('、')}`);
    }
  } catch (err) {
    setMsg(`同步采样参数失败：${(err as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onDeleteSelected(): Promise<void> {
  if (!selectedId.value || isBuiltinSelected.value || busy.value) return;
  busy.value = true;
  try {
    const res = await api.deletePreset(selectedId.value);
    presets.value = res.presets;
    await store.loadPromptInject();
    void store.loadPresetRegexScripts(store.currentCharacterId);
    if (store.promptInject) {
      const base = JSON.parse(JSON.stringify(store.promptInject)) as api.PromptInjectConfig;
      const synced: api.PromptInjectConfig =
        !base.active_preset_id && !base.st_preset ? { ...base, mode: 'st_preset' } : base;
      emit('synced', synced);
    }
    selectedId.value = res.active_id ?? BUILTIN_DEFAULT_PRESET_ID;
    setMsg('已从预设库删除');
  } catch (err) {
    setMsg(`删除失败：${(err as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onSaveActivePreset(): Promise<void> {
  const doc = activeDoc.value;
  const id = props.draft.active_preset_id ?? selectedId.value;
  if (!doc || !id || busy.value) return;
  busy.value = true;
  try {
    const res = await api.updatePreset(id, { name: doc.name, document: doc });
    presets.value = res.presets;
    if (res.config) emit('synced', res.config);
    setMsg('当前预设已保存');
  } catch (err) {
    setMsg(`保存预设失败：${(err as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

function moveEntry(idx: number, dir: -1 | 1): void {
  const doc = activeDoc.value;
  if (!doc) return;
  const to = idx + dir;
  if (to < 0 || to >= doc.prompt_order.length) return;
  const arr = doc.prompt_order;
  [arr[idx], arr[to]] = [arr[to], arr[idx]];
}

function addCustomPrompt(): void {
  const doc = activeDoc.value;
  if (!doc) return;
  const id = `custom-${Date.now()}`;
  doc.prompts.push({
    identifier: id,
    name: '自定义条目',
    role: 'system',
    content: '',
    system_prompt: false,
    marker: false,
    enabled: true,
    injection_position: 0,
    injection_depth: null,
    injection_order: 100,
    forbid_overrides: false,
  });
  doc.prompt_order.push({ identifier: id, enabled: true });
  editingId.value = id;
}

function removeCustomPrompt(id: string): void {
  const doc = activeDoc.value;
  if (!doc || PINNED_IDS.has(id)) return;
  doc.prompts = doc.prompts.filter((p) => p.identifier !== id);
  doc.prompt_order = doc.prompt_order.filter((e) => e.identifier !== id);
  if (editingId.value === id) editingId.value = null;
}

async function loadPreview(): Promise<void> {
  previewOpen.value = true;
  previewLoading.value = true;
  try {
    if (isBuiltinSelected.value) {
      const res = await api.getPromptPreview(
        store.currentSessionId ?? undefined,
        store.currentCharacterId ?? undefined,
        'roleplay',
      );
      previewList.value = (res.layers ?? []).map((layer, idx) => ({
        index: idx,
        role: layer.role,
        source_id: layer.source,
        source_name: layer.source,
        kind: 'relative',
        content: layer.content,
      }));
      return;
    }
    const res = await api.previewPresetMessages({
      sessionId: store.currentSessionId,
      characterId: store.currentCharacterId,
      presetId: selectedId.value || undefined,
    });
    previewList.value = res.messages;
  } catch (err) {
    setMsg(`预览失败：${(err as Error).message}`, true);
  } finally {
    previewLoading.value = false;
  }
}

onMounted(() => {
  void refreshList();
});
</script>

<template>
  <div class="sv-stack">
    <!-- 首屏高亮：当前生效预设状态 + 切换器 -->
    <div class="st-active-banner">
      <div class="st-active-banner-head">
        <span class="st-active-title">当前生效预设</span>
        <span class="sv-tag st-active-tag" :class="{ 'sv-tag-on': Boolean(activePresetMeta) }">
          {{ activePresetMeta ? activePresetMeta.name : '未激活' }}
        </span>
      </div>
      <div class="sv-inp-row st-preset-picker-row">
        <label class="sv-inp-tag">预设库</label>
        <select v-model="selectedId" aria-label="预设库" class="sv-select st-preset-select" :disabled="busy">
          <option v-for="p in presetOptions" :key="p.id" :value="p.id">
            {{
              p.is_builtin
                ? `${p.name}（${p.is_active ? '当前 · 内置' : '内置'}）`
                : `${p.name}${p.is_active ? '（当前）' : ''}（${p.prompt_count} 项）`
            }}
          </option>
        </select>
        <input
          ref="fileInput"
          type="file"
          :accept="isAndroid ? undefined : '.json,application/json'"
          class="st-hidden-input"
          @change="onFilePicked"
        />
      </div>
      <div class="st-preset-actions-row">
        <button
          type="button"
          class="sv-btn"
          :class="selectedId && !selectedMeta?.is_active ? 'primary' : 'ghost'"
          :disabled="busy || !selectedId || selectedMeta?.is_active"
          @click="onActivateSelected"
        >
          切换激活
        </button>
        <button type="button" class="sv-btn ghost" :disabled="busy" @click="triggerFilePick">导入预设</button>
      </div>
      <label class="st-regex-toggle">
        <input v-model="importPresetRegex" type="checkbox" :disabled="busy" />
        <span>导入预设时同步导入附带正则（思维链折叠、面板渲染、对 AI 隐藏等，按名称去重）</span>
      </label>
    </div>

    <p class="sv-note" style="margin: 0">
      原生兼容 SillyTavern 预设：切换预设不覆盖采样参数，如需同步请点「同步采样参数」。
    </p>

    <div class="sv-btn-row st-util-btn-row">
      <button
        type="button"
        class="sv-btn ghost"
        :disabled="busy || !selectedMeta?.has_sampling"
        title="仅按需把预设里的 temperature/top_p/max_tokens 应用到设置"
        @click="onApplySampling"
      >
        同步采样参数
      </button>
      <button type="button" class="sv-btn ghost" :disabled="previewLoading" @click="loadPreview">
        {{ previewLoading ? '生成预览中…' : '预览完整消息' }}
      </button>
      <button
        type="button"
        class="sv-btn ghost"
        :disabled="busy || !activeDoc"
        @click="onSaveActivePreset"
      >
        保存预设改动
      </button>
      <button
        type="button"
        class="sv-btn danger"
        :disabled="busy || !selectedId || isBuiltinSelected"
        :title="isBuiltinSelected ? '自带的默认预设不可删除' : '从预设库删除选中预设'"
        @click="onDeleteSelected"
      >
        删除预设
      </button>
    </div>

    <div v-if="feedback" class="sv-feedback" :class="feedbackErr ? 'err' : 'ok'">{{ feedback }}</div>

    <!-- 完整 messages[] 装配预览 -->
    <div v-if="previewOpen" class="st-preview-box">
      <div class="st-preview-head">
        <span>完整 messages[] 预览（共 {{ previewList.length }} 条）</span>
        <button type="button" class="sv-btn ghost sv-btn-sm" @click="previewOpen = false">收起</button>
      </div>
      <div v-if="!previewList.length" class="sv-note">暂无可输出消息条目。</div>
      <div v-for="m in previewList" :key="m.index" class="st-preview-row">
        <span class="st-badge">{{ m.role }}</span>
        <span class="st-badge muted">{{ m.source_name || m.source_id }}</span>
        <span v-if="m.depth !== undefined && m.depth !== null" class="st-badge depth">@D{{ m.depth }}</span>
        <pre class="st-preview-content">{{ m.content }}</pre>
      </div>
    </div>

    <!-- 当前激活预设条目列表 -->
    <template v-if="activeDoc">
      <div class="sv-inp-row">
        <label class="sv-inp-tag">预设名</label>
        <input v-model="activeDoc.name" type="text" class="sv-input" spellcheck="false" />
      </div>

      <div class="sv-inp-row">
        <input
          v-model="filterQuery"
          type="text"
          class="sv-input"
          placeholder="搜索条目名称或标识"
          spellcheck="false"
        />
        <button
          type="button"
          class="sv-btn ghost"
          :class="{ 'sv-btn-on': onlyEnabled }"
          @click="onlyEnabled = !onlyEnabled"
        >
          仅看已启用
        </button>
        <span class="st-count-note">显示 {{ visibleRows.length }} / {{ filteredRows.length }}（共 {{ orderedRows.length }} 项）</span>
      </div>

      <div
        v-for="row in visibleRows"
        :key="row.entry.identifier"
        class="floor-row st-prompt-row"
        :class="{ 'st-history-divider': row.entry.identifier === 'chatHistory' }"
      >
        <div class="st-prompt-main">
          <button
            type="button"
            class="sv-btn ghost st-prompt-toggle"
            :class="{ 'sv-btn-on': row.entry.enabled }"
            @click="row.entry.enabled = !row.entry.enabled"
          >
            {{ row.entry.enabled ? '开' : '关' }}
          </button>
          <span class="st-item-name" :class="{ 'st-item-off': !row.entry.enabled }" :title="row.entry.identifier">
            {{ row.item.name || row.entry.identifier }}
          </span>
          <span v-if="PINNED_IDS.has(row.entry.identifier)" class="st-badge muted">锚点</span>
          <span v-if="row.item.injection_position === 1" class="st-badge depth">
            @D{{ row.item.injection_depth ?? 0 }}
          </span>
        </div>
        <div class="st-prompt-ctrl">
          <select v-model="row.item.role" class="sv-select floor-select" title="消息角色">
            <option v-for="(label, val) in FLOOR_ROLE_LABELS" :key="val" :value="val">{{ label }}</option>
          </select>
          <div class="floor-actions">
            <button type="button" class="sv-btn ghost sv-btn-square" title="上移" @click="moveEntry(row.index, -1)">↑</button>
            <button type="button" class="sv-btn ghost sv-btn-square" title="下移" @click="moveEntry(row.index, 1)">↓</button>
            <button
              type="button"
              class="sv-btn ghost sv-btn-square"
              :title="editingId === row.entry.identifier ? '收起' : '编辑'"
              @click="editingId = editingId === row.entry.identifier ? null : row.entry.identifier"
            >
              ✎
            </button>
            <button
              type="button"
              class="sv-btn danger sv-btn-square"
              :disabled="PINNED_IDS.has(row.entry.identifier)"
              :title="PINNED_IDS.has(row.entry.identifier) ? '内建锚点不可删除' : '删除条目'"
              @click="removeCustomPrompt(row.entry.identifier)"
            >
              ✕
            </button>
          </div>
        </div>

        <div v-if="editingId === row.entry.identifier" class="st-item-editor">
          <div class="sv-inp-row st-editor-pos-row">
            <label class="sv-inp-tag">位置</label>
            <select v-model.number="row.item.injection_position" class="sv-select st-editor-pos-select">
              <option :value="0">相对顺序（RELATIVE）</option>
              <option :value="1">聊天流深度（ABSOLUTE）</option>
            </select>
          </div>
          <div v-if="row.item.injection_position === 1" class="sv-inp-row st-editor-depth-row">
            <label class="sv-inp-tag">深度</label>
            <input v-model.number="row.item.injection_depth" type="number" min="0" max="999" class="sv-input inject-num" />
            <label class="sv-inp-tag">顺序</label>
            <input v-model.number="row.item.injection_order" type="number" class="sv-input inject-num" />
          </div>
          <textarea
            v-model="row.item.content"
            rows="4"
            class="sv-input floor-content"
            placeholder="提示词内容，支持完整 ST 宏与条件分支"
            spellcheck="false"
          />
        </div>
      </div>

      <div v-if="visibleRows.length < filteredRows.length" class="sv-btn-row">
        <button type="button" class="sv-btn ghost sv-btn-fill" @click="visibleLimit += PAGE_SIZE">
          展开更多（剩余 {{ filteredRows.length - visibleRows.length }} 项）
        </button>
        <button type="button" class="sv-btn ghost" @click="visibleLimit = filteredRows.length">
          全部显示
        </button>
      </div>

      <div class="sv-btn-row st-util-btn-row">
        <button type="button" class="sv-btn ghost sv-btn-fill" @click="addCustomPrompt">+ 新增预设条目</button>
      </div>
    </template>
    <div v-else class="sv-note inject-empty">
      当前正在使用森屿酒馆自带的「默认预设」（内置角色扮演系统提示词 + 角色设定 + 世界书 + 对话历史，不叠加第三方预设正则与脚本）。点击上方「预览完整消息」可查看完整提示词，或点「导入预设」导入外部预设并随时切回。
    </div>
  </div>
</template>

<style scoped>
.st-active-banner {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-pink-deep);
  background: var(--sv-surface);
}
.st-active-banner-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.st-active-title {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink);
  flex-shrink: 0;
}
.st-active-tag {
  min-width: 0;
  max-width: 68%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.st-preset-picker-row {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  min-width: 0;
}
.st-preset-picker-row .sv-inp-tag {
  flex-shrink: 0;
}
.st-preset-actions-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.st-preset-actions-row > .sv-btn {
  flex: 1 1 0;
}
.st-item-off {
  text-decoration: line-through;
  opacity: 0.55;
}
.st-hidden-input {
  display: none;
}
.st-preset-select {
  flex: 1 1 0;
  width: 100%;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
@media (max-width: 560px) {
  .st-util-btn-row {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .st-util-btn-row > .sv-btn {
    width: 100%;
    justify-content: center;
  }
}
.st-regex-toggle {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  cursor: pointer;
}
.st-count-note {
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  white-space: nowrap;
}
.st-prompt-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.st-prompt-main {
  flex: 1 1 240px;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
}
.st-prompt-toggle {
  flex: 0 0 auto;
  white-space: nowrap;
}
.st-prompt-ctrl {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  gap: var(--space-1-5);
  margin-left: auto;
}
.st-item-name {
  flex: 1 1 0;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-sm);
  line-height: 1.4;
}
.st-badge {
  flex: 0 0 auto;
  font-size: var(--text-xs);
  padding: 0 var(--space-2);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  white-space: nowrap;
}
.st-badge.muted {
  color: var(--sv-ink-soft);
}
.st-badge.depth {
  border-color: var(--sv-pink-deep);
  color: var(--sv-pink-deep);
}
.st-history-divider {
  border-color: var(--sv-pink-deep);
}
.st-item-editor {
  flex: 1 1 100%;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.st-editor-pos-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.st-editor-pos-select {
  flex: 1 1 0;
  min-width: 0;
}
.st-editor-depth-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
@media (max-width: 767px) {
  .floor-row.st-prompt-row {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
  }
  .floor-row.st-prompt-row .st-prompt-main {
    flex: 0 0 auto;
    width: 100%;
    align-items: center;
    gap: var(--space-2);
  }
  .floor-row.st-prompt-row .st-item-name {
    white-space: normal;
    word-break: break-word;
    overflow: visible;
    text-overflow: clip;
    font-weight: 600;
  }
  .floor-row.st-prompt-row .st-prompt-ctrl {
    width: 100%;
    margin-left: 0;
    justify-content: space-between;
  }
  .floor-row.st-prompt-row .st-prompt-ctrl > .floor-select {
    flex: 1 1 0;
    min-width: 0;
  }
}
.st-preview-box {
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  padding: var(--space-3);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  max-height: 360px;
  overflow-y: auto;
}
.st-preview-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-weight: 600;
}
.st-preview-row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  align-items: flex-start;
  border-top: 1px solid var(--sv-line-strong);
  padding-top: var(--space-2);
}
.st-preview-content {
  width: 100%;
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: var(--text-xs);
}
</style>
