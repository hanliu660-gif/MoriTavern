<script setup lang="ts">
import { askConfirm } from '../composables/useFeedback';
import { useCompactionJob } from '../composables/useCompactionJob';
// 会话压缩面板：对标社区最佳实践（Summaryception 分层归档 + Amily2 副 API + 可视可编辑纠偏 + 前缀保缓存）。
// 挂入「记忆库 → 会话压缩」分页，与长期记忆、结构化记忆表格统一收口。
import { computed, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../store';
import { getSettings, refreshModels } from '../api/settings';
import { getAuxApiConfig, saveAuxApiConfig, type AuxApiConfig } from '../api/auxApi';
import { listPresets, type PresetLibraryMeta } from '../api/presets';
import { filterModelOptions, getCachedModels, setCachedModels } from '../utils/modelListCache';
import ModelPicker from './ModelPicker.vue';
import {
  clearCompaction,
  consolidateCompaction,
  getCompactionStatus,
  rollbackCompaction,
  saveCompactionPrefs,
  updateCompactionSummary,
  type CompactionPrefs,
  type CompactionStatus,
} from '../api/compaction';

const props = defineProps<{
  sessionId: string | null;
  openRules?: () => void;
}>();

const store = useAppStore();
interface ConnItem {
  id: string;
  name: string;
  model: string;
  base_url: string;
  connector_type: string;
  api_style: string;
}
const connections = ref<ConnItem[]>([]);
const activeConnId = ref('');
const auxConfig = ref<AuxApiConfig>({
  connection_id: '',
  model_override: '',
  apply_preset_framing: true,
  preset_id: '',
});
const presetList = ref<PresetLibraryMeta[]>([]);
const activePresetName = ref('');
const cachedModelsByConn = ref<Record<string, string[]>>({});
const loadingModels = ref(false);
const manualModelInput = ref(false);

const loading = ref(false);
const readFailed = ref(false);
const saving = ref(false);
const editingSession = ref(props.sessionId);
const sessionChanged = computed(() => editingSession.value !== props.sessionId);
const { start, progress, running } = useCompactionJob(() => editingSession.value, ({ message, failed, changed }) => {
  setNotice(message, failed);
  if (changed) void loadStatus(message);
});
const busy = computed(() => saving.value || running.value);
const showAdvanced = ref(false);
const showHistory = ref(false);
const feedback = ref('');
const feedbackErr = ref(false);

const status = ref<CompactionStatus | null>(null);
const draftSummary = ref('');
const summaryDirty = ref(false);
const draftLocked = computed(() => busy.value || loading.value || readFailed.value || summaryDirty.value);
const summaryLocked = computed(() => draftLocked.value || sessionChanged.value);

const prefs = ref<CompactionPrefs>({
  connection_id: '',
  model_override: '',
  context_window: 0,
  custom_prompt: '',
  consolidate_prompt: '',
  disable_rp_snip: true,
  strip_tags: true,
  auto_consolidate_segments: 6,
});

const localMode = ref<'off' | 'manual' | 'auto'>('off');
const localKeepRecent = ref(12);
const localThreshold = ref(0.8);

const needConsolidateHint = computed(() => {
  const segs = status.value?.latest?.segment_count ?? 0;
  const lim = prefs.value.auto_consolidate_segments;
  return lim > 0 && segs >= lim;
});

function setNotice(text: string, isErr = false): void {
  feedback.value = text;
  feedbackErr.value = isErr;
}

let statusSequence = 0;
async function loadStatus(confirmed = ''): Promise<void> {
  const sequence = ++statusSequence;
  loading.value = true;
  try {
    const res = await getCompactionStatus(editingSession.value ?? '');
    if (sequence !== statusSequence) return;
    if (readFailed.value) setNotice('');
    readFailed.value = false;
    const keepDraft = strategyDirty.value;
    status.value = { ...res, prefs: { ...res.prefs } };
    draftSummary.value = res.latest?.summary ?? '';
    summaryDirty.value = false;
    if (!keepDraft) {
      prefs.value = { context_window: 0, ...res.prefs };
      localMode.value = res.mode;
      localKeepRecent.value = res.keep_recent;
      localThreshold.value = res.threshold;
    }
  } catch (e) {
    if (sequence !== statusSequence) return;
    readFailed.value = true;
    setNotice(`${confirmed ? confirmed + '。' : ''}加载压缩状态失败，${(e as Error).message}`, true);
  } finally {
    if (sequence === statusSequence) loading.value = false;
  }
}

function onCompactNow(): void {
  if (!props.sessionId || summaryLocked.value || routeDirty.value) return;
  setNotice('');
  start(localKeepRecent.value);
}

// 只有发起写入的会话仍在显示时，才允许提示结果和刷新摘要。
async function changeSummary(id: string, action: () => Promise<string>, failure: string): Promise<void> {
  const sequence = statusSequence;
  saving.value = true;
  setNotice('');
  try {
    const message = await action();
    if (editingSession.value !== id || sequence !== statusSequence) return;
    summaryDirty.value = false;
    if (sessionChanged.value) return;
    setNotice(message);
    await loadStatus(message);
  } catch (e) {
    if (editingSession.value === id && sequence === statusSequence) {
      setNotice(`${failure}，${(e as Error).message}`, true);
    }
  } finally {
    saving.value = false;
  }
}

async function onSaveEditedSummary(): Promise<void> {
  const id = editingSession.value;
  if (!id || busy.value || loading.value || readFailed.value || !summaryDirty.value) return;
  await changeSummary(id, async () => {
    await updateCompactionSummary(id, draftSummary.value, status.value?.latest ?? undefined);
    return '已保存人工修订的摘要正文，下轮对话将立即生效';
  }, '保存摘要失败');
}

async function onRestoreDraft(): Promise<void> {
  const sequence = statusSequence;
  const original = status.value?.latest?.summary;
  const submitted = draftSummary.value;
  if (original === undefined || busy.value || loading.value || !summaryDirty.value) return;
  if (!await askConfirm({
    title: '放弃本次摘要修订？',
    message: '将还原到上次读取的摘要，未保存的修改会丢失。',
    confirmText: '还原草稿',
    danger: true,
  }) || sequence !== statusSequence || busy.value || submitted !== draftSummary.value) return;
  draftSummary.value = original;
  summaryDirty.value = false;
  setNotice('');
}

async function onConsolidate(): Promise<void> {
  const id = props.sessionId;
  if (!id || summaryLocked.value || routeDirty.value) return;
  await changeSummary(id, async () => {
    await consolidateCompaction(id);
    return '大总结归档完成，已将多段小总结合并提炼为紧凑章节档案';
  }, '大总结归档失败');
}

async function onRollback(): Promise<void> {
  const id = props.sessionId;
  if (!id || summaryLocked.value) return;
  await changeSummary(id, async () => {
    const res = await rollbackCompaction(id);
    if (res.index_only) return '已撤销原文索引，摘要未变';
    return res.rolled_back ? '已回退至上一次压缩快照' : '当前没有可回退的压缩快照';
  }, '回退失败');
}

async function onClearAll(): Promise<void> {
  const id = props.sessionId;
  const sequence = statusSequence;
  if (!id || summaryLocked.value) return;
  if (!await askConfirm({
    title: '清除本会话的摘要？',
    message: '所有摘要、撤销记录和校订副本都会删除，无法撤销。原始消息保留。',
    confirmText: '清除摘要及校订副本',
    danger: true,
  }) || props.sessionId !== id || sequence !== statusSequence || summaryLocked.value) return;
  await changeSummary(id, async () => {
    const res = await clearCompaction(id);
    return res.cleared ? '已清除摘要和校订副本，原始消息不变' : '当前无压缩摘要，无需恢复';
  }, '清除摘要失败');
}

/** 压缩实际生效的目标连接（压缩专属覆盖 > 全局默认副 API > 主聊天连接） */
const effectiveConn = computed<ConnItem | null>(() => {
  const own = prefs.value.connection_id.trim() || prefs.value.model_override.trim();
  const id = (own ? prefs.value.connection_id : auxConfig.value.connection_id).trim();
  if (id) return connections.value.find((c) => c.id === id) ?? null;
  return connections.value.find((c) => c.id === activeConnId.value) ?? connections.value[0] ?? null;
});

const effectiveRouteSource = computed(() => {
  if (prefs.value.connection_id.trim() || prefs.value.model_override.trim()) return '压缩专属覆盖';
  if (auxConfig.value.connection_id.trim() || auxConfig.value.model_override.trim()) return '继承全局副 API';
  return '跟随当前主连接';
});

const effectiveModelName = computed(() => {
  const m =
    prefs.value.model_override.trim() ||
    (!prefs.value.connection_id.trim() ? auxConfig.value.model_override.trim() : '') ||
    effectiveConn.value?.model ||
    store.model ||
    '未指定模型';
  return m;
});

function presetValue(cfg: AuxApiConfig): string {
  return cfg.apply_preset_framing === false || cfg.preset_id === '__none__' ? '__none__' : cfg.preset_id ?? '';
}

const auxPresetSelectValue = computed<string>({
  get() {
    return presetValue(auxConfig.value);
  },
  set(v: string) {
    if (v === '__none__') {
      auxConfig.value.apply_preset_framing = false;
      auxConfig.value.preset_id = '__none__';
    } else {
      auxConfig.value.apply_preset_framing = true;
      auxConfig.value.preset_id = v;
    }
  },
});

const savedPreset = ref<string | null>(null);
const auxError = ref('');
const auxLoading = ref(false);
async function loadAuxiliary(): Promise<void> {
  if (auxLoading.value || savedPreset.value !== null) return;
  auxLoading.value = true;
  auxError.value = '';
  try {
    const cfg = await getAuxApiConfig();
    auxConfig.value = { ...cfg };
    savedPreset.value = presetValue(cfg);
  } catch (e) {
    auxError.value = '读取副 API 失败，' + (e as Error).message;
  } finally {
    auxLoading.value = false;
  }
}

const prefsDirty = computed(() => {
  const previous = status.value?.prefs;
  if (!previous) return false;
  return (Object.keys(prefs.value) as Array<keyof CompactionPrefs>).some(key =>
    prefs.value[key] !== (key === 'context_window' ? previous[key] ?? 0 : previous[key]));
});
const presetDirty = computed(() => savedPreset.value !== null && auxPresetSelectValue.value !== savedPreset.value);
const modeDirty = computed(() => !!status.value && (
  localMode.value !== status.value.mode || localKeepRecent.value !== status.value.keep_recent ||
  localThreshold.value !== status.value.threshold
));
const strategyDirty = computed(() => prefsDirty.value || presetDirty.value || modeDirty.value);
const routeDirty = computed(() => savedPreset.value === null || strategyDirty.value);
const strategyLocked = computed(() => draftLocked.value || !status.value || savedPreset.value === null);
const dirty = computed(() => summaryDirty.value || strategyDirty.value);
defineExpose({ dirty, busy });

const effectivePresetLabel = computed(() => {
  const v = auxPresetSelectValue.value;
  if (v === '__none__') return '已关闭（不套用预设）';
  if (!v) return activePresetName.value ? `跟随当前激活（${activePresetName.value}）` : '跟随当前预设';
  const found = presetList.value.find((p) => p.id === v);
  return found ? `指定预设：${found.name}` : `指定预设（${v}）`;
});

const inheritOptionLabel = computed(() => {
  if (auxConfig.value.connection_id || auxConfig.value.model_override) {
    const c = connections.value.find((x) => x.id === auxConfig.value.connection_id);
    const cname = c?.name || (auxConfig.value.connection_id ? '连接不可用' : '主连接');
    const mname = auxConfig.value.model_override || c?.model || '默认模型';
    return `继承全局默认副 API（${cname} · ${mname}）`;
  }
  const main = connections.value.find((x) => x.id === activeConnId.value);
  return `继承全局默认副 API（当前跟随主连接：${main?.name || '默认'}）`;
});

const availableModels = computed<string[]>(() => {
  const c = effectiveConn.value;
  if (!c) return [];
  const list = cachedModelsByConn.value[c.id] ?? getCachedModels(c.id, c.base_url);
  return filterModelOptions(list, prefs.value.model_override, '');
});
const useModelSelect = computed(() => availableModels.value.length > 0 && !manualModelInput.value);

async function onRefreshCompactionModels(): Promise<void> {
  const c = effectiveConn.value;
  if (!c || loadingModels.value) return;
  loadingModels.value = true;
  try {
    const res = await refreshModels({
      connection_id: c.id,
      connection: {
        connector_type: c.connector_type,
        base_url: c.base_url,
        api_style: c.api_style,
        model: c.model,
      },
    });
    if (res.models.length > 0) {
      const saved = setCachedModels(c.id, c.base_url, res.models);
      cachedModelsByConn.value = { ...cachedModelsByConn.value, [c.id]: saved };
      manualModelInput.value = false;
      setNotice(`已拉取并缓存 ${saved.length} 个可选副模型`);
    } else {
      setNotice(res.message || '该连接未返回模型列表，可直接手填模型名', true);
    }
  } catch (e) {
    setNotice(`拉取模型列表失败：${(e as Error).message}`, true);
  } finally {
    loadingModels.value = false;
  }
}

async function onSaveStrategy(): Promise<void> {
  const current = status.value;
  if (!current || strategyLocked.value || !strategyDirty.value) return;
  saving.value = true;
  setNotice('');
  const written: string[] = [];
  const preset = auxPresetSelectValue.value;
  const requested = { ...prefs.value };
  const mode = localMode.value;
  const keep = Math.max(2, Math.min(200, Math.round(localKeepRecent.value || 12)));
  const threshold = Math.max(0.5, Math.min(0.95, Number(localThreshold.value) || 0.8));
  try {
    if (prefsDirty.value) {
      const saved = await saveCompactionPrefs(requested);
      current.prefs = { ...saved };
      prefs.value = { context_window: 0, ...saved };
      written.push('压缩偏好');
    }
    if (presetDirty.value) {
      // 此处只能编辑预设。复读最新连接，避免用打开面板时的旧连接覆盖全局设置。
      const latest = await getAuxApiConfig();
      const existing = presetValue(latest);
      if (existing !== savedPreset.value && existing !== preset) {
        savedPreset.value = existing;
        throw new Error('其他窗口已更改副 API 预设，请核对后再保存。');
      }
      const saved = existing === preset ? latest : await saveAuxApiConfig({
        ...latest, apply_preset_framing: preset !== '__none__', preset_id: preset,
      });
      if (presetValue(saved) !== preset) throw new Error('副 API 预设与回执不符，请核对后重试。');
      auxConfig.value = { ...saved };
      savedPreset.value = preset;
      written.push('副 API 预设');
    }
    if (modeDirty.value) {
      const saved = await store.saveSettingsAndRead({
        compaction_mode: mode, compaction_keep_recent: keep, compaction_threshold: threshold,
      });
      if (saved.compaction_mode !== mode || saved.compaction_keep_recent !== keep ||
          Math.abs(saved.compaction_threshold - threshold) > 1e-6 || !Number.isFinite(saved.compaction_threshold)) {
        throw new Error('压缩策略与回执不符，请核对后重试。');
      }
      current.mode = mode;
      current.keep_recent = localKeepRecent.value = keep;
      current.threshold = localThreshold.value = saved.compaction_threshold;
      written.push('压缩策略');
    }
    setNotice(written.join('、') + '已保存。');
  } catch (e) {
    const partial = written.length ? written.join('、') + '已保存。' : '';
    setNotice(partial + '保存未完成，' + (e as Error).message, true);
  } finally {
    saving.value = false;
  }
}

function applyKeepPreset(n: number): void {
  localKeepRecent.value = n;
}

onMounted(() => {
  void getSettings()
    .then((s) => {
      activeConnId.value = s.active_connection_id ?? '';
      connections.value = (s.connections ?? []).filter((c) => c.enabled !== false).map((c) => ({
        id: c.id,
        name: c.name || c.id,
        model: c.model || '',
        base_url: c.base_url || '',
        connector_type: c.connector_type || 'openai-compatible',
        api_style: c.api_style || 'chat-completions',
      }));
      const cacheMap: Record<string, string[]> = {};
      for (const c of connections.value) {
        const cached = getCachedModels(c.id, c.base_url);
        if (cached.length > 0) cacheMap[c.id] = cached;
      }
      cachedModelsByConn.value = cacheMap;
    })
    .catch(() => {});
  void loadAuxiliary();
  void listPresets()
    .then((res) => {
      presetList.value = res.presets ?? [];
      const active = presetList.value.find((p) => p.id === res.active_id || p.is_active);
      activePresetName.value = active?.name ?? '';
    })
    .catch(() => {});
});

// 外部切换角色时，未保存的摘要和策略仍归属当前面板，禁止将草稿带到新会话。
watch(
  [() => props.sessionId, dirty, saving],
  ([id, unsaved, writing]) => {
    if (unsaved || writing || (statusSequence && editingSession.value === id)) return;
    editingSession.value = id;
    setNotice('');
    readFailed.value = false;
    status.value = null;
    draftSummary.value = '';
    summaryDirty.value = false;
    void loadStatus();
  },
  { immediate: true },
);
</script>

<template>
  <div class="kd-cmp-wrap">
    <p v-if="sessionChanged" class="sv-feedback info" role="status">
      会话已切换。这里仍显示原会话，摘要修订只会保存到原会话。完成保存或还原草稿后，将自动显示当前会话。
    </p>
    <div v-if="openRules" class="kd-cmp-actions">
      <span v-if="status" class="sv-note">
        {{ localMode === 'auto' ? '自动压缩 · 上下文达到 ' + Math.round(localThreshold * 100) + '%' : localMode === 'manual' ? '手动压缩' : '不自动压缩' }}
        · 保留最近 {{ localKeepRecent }} 条消息
      </span>
      <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="openRules()">规则设置</button>
    </div>
    <!-- 顶部楼层覆盖概览 -->
    <div class="kd-cmp-stats">
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">会话总楼层</span>
        <strong class="sv-tnum">{{ status?.total_messages ?? 0 }}</strong>
      </div>
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">已折入摘要</span>
        <strong class="sv-tnum">{{ status?.compacted_messages ?? 0 }}</strong>
      </div>
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">保留原文</span>
        <strong class="sv-tnum">{{ status?.kept_messages ?? 0 }}</strong>
      </div>
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">待可压缩</span>
        <strong class="sv-tnum">{{ status?.pending_compactable ?? 0 }}</strong>
      </div>
    </div>

    <!-- 当前生效执行路由条：一眼看懂压缩请求发给谁、套了什么破限 -->
    <div class="kd-cmp-route-bar">
      <span v-if="!effectiveConn" role="alert">压缩连接不可用，请检查所选连接或全局副 API 设置。</span>
      <span v-else>
        压缩目标为 <b>{{ effectiveConn.name }}</b> · <code>{{ effectiveModelName }}</code>
        （{{ effectiveRouteSource }}）｜ 破限：<b>{{ effectivePresetLabel }}</b>
      </span>
    </div>

    <div v-if="auxError" class="sv-feedback err" role="alert">
      {{ auxError }}
      <button type="button" class="sv-btn ghost" @click="loadAuxiliary">重试读取副 API</button>
    </div>
    <p v-if="strategyDirty" class="sv-note">压缩设置有未保存的改动，请先保存再执行压缩或归档。</p>
    <div v-if="needConsolidateHint" class="sv-feedback info">
      当前已累积 {{ status?.latest?.segment_count }} 段小总结（约 {{ status?.latest?.char_count }} 字），建议执行一次「大总结归档」压缩重复琐事，保持上下文清爽。
    </div>

    <p v-if="summaryDirty" class="sv-note">摘要有未保存的改动，请先保存修订或还原草稿，再执行其他操作。</p>
    <!-- 核心操作行 -->
    <div class="kd-cmp-actions">
      <button
        type="button"
        class="sv-btn primary sv-btn-sm"
        :disabled="summaryLocked || !status || !props.sessionId || !effectiveConn || routeDirty"
        @click="onCompactNow"
      >{{ running ? '压缩中…' : '一键压缩' }}</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :disabled="summaryLocked || !status?.latest || !effectiveConn || routeDirty"
        title="把多段累积的小总结提炼成紧凑的编年体章节大总结（Summaryception 归档思路）"
        @click="onConsolidate"
      >大总结归档</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :disabled="summaryLocked || !status?.latest"
        title="撤销最近一次摘要变更或单独补建的原文索引"
        @click="onRollback"
      >回退上一版</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :disabled="summaryLocked || (!status?.latest && !status?.edit_backups?.length)"
        title="清除全部摘要、撤销记录和校订副本，原始消息不变"
        @click="onClearAll"
      >清除摘要及校订副本</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm kd-cmp-cfg-toggle"
        @click="showAdvanced = !showAdvanced"
      >{{ showAdvanced ? '收起策略与副 API ▴' : '副 API 与压缩策略 ▾' }}</button>
    </div>

    <p v-if="running" class="sv-feedback info" role="status">{{ progress || '正在处理压缩请求…' }}</p>
    <div v-else-if="feedback" class="sv-feedback" :class="feedbackErr ? 'err' : 'ok'" role="status">
      {{ feedback }}
    </div>

    <button
      v-if="readFailed"
      type="button"
      class="sv-btn ghost sv-btn-sm"
      :disabled="busy || loading"
      @click="loadStatus()"
    >重试读取压缩状态</button>

    <!-- 可视可编辑摘要区（彻底告别黑盒） -->
    <section class="kd-cmp-card">
      <div class="kd-cmp-card-head">
        <strong>{{ sessionChanged ? '原会话的剧情摘要' : '当前注入的剧情摘要（可直接手动修订纠偏）' }}</strong>
        <span v-if="status?.latest" class="kd-cmp-meta">
          {{ status.latest.segment_count }} 段 · {{ status.latest.char_count }} 字 · 模型：{{ status.latest.model || '默认' }}
        </span>
      </div>

      <template v-if="status?.latest">
        <textarea
          v-model="draftSummary"
          rows="8"
          class="sv-textarea kd-cmp-editor"
          :readonly="busy || loading || readFailed || (sessionChanged && !summaryDirty)"
          placeholder="这里展示模型可见的历史压缩摘要，发现错漏可直接修改并保存…"
          @input="summaryDirty = ($event.target as HTMLTextAreaElement).value !== status.latest.summary"
        />
        <div class="kd-cmp-editor-foot">
          <span class="sv-note">
            一键压缩只为新增内容生成摘要，同时为已压缩的原文建立索引。原文保留。
          </span>
          <button
            v-if="summaryDirty"
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="busy || loading"
            @click="onRestoreDraft"
          >还原草稿</button>
          <button
            type="button"
            class="sv-btn primary sv-btn-sm"
            :disabled="busy || loading || readFailed || !summaryDirty"
            @click="onSaveEditedSummary"
          >{{ summaryDirty ? (sessionChanged ? '保存修订到原会话' : '保存修订') : '已同步' }}</button>
        </div>
      </template>
      <div v-else class="kd-cmp-empty">
        <p v-if="!props.sessionId">打开一个角色会话后，可在此查看、编辑或增量压缩该会话的历史摘要。</p>
        <p v-else>当前会话有 {{ status?.total_messages ?? 0 }} 条原文，尚无摘要。点击「一键压缩」即可整理较早的消息并建立原文索引，无需更改模式。</p>
      </div>
    </section>

    <details v-if="status?.edit_backups?.length" class="kd-cmp-card">
      <summary>原文改动前的人工校订（{{ status.edit_backups.length }}）</summary>
      <p class="sv-note">仅供核对和复制，不会发给模型。最多保留 20 份，清除摘要时一并删除。</p>
      <div v-for="(copy, i) in status.edit_backups" :key="i">
        <p>原截止消息 #{{ copy.upto_message_id }} · {{ copy.created_at }}</p>
        <textarea class="kd-cmp-editor" readonly :value="copy.summary" aria-label="原文改动前的人工校订" />
      </div>
    </details>

    <!-- 历史快照回溯 -->
    <section v-if="(status?.history.length ?? 0) > 0" class="kd-cmp-card">
      <button
        type="button"
        class="kd-cmp-collapse-btn"
        @click="showHistory = !showHistory"
      >
        <strong>历史压缩快照（{{ status?.history.length }}）</strong>
        <span>{{ showHistory ? '收起 ▴' : '展开 ▾' }}</span>
      </button>
      <div v-if="showHistory" class="kd-cmp-hist-list">
        <div v-for="(item, index) in status?.history" :key="index" class="kd-cmp-hist-row">
          <span>截止消息 #{{ item.upto_message_id }}</span>
          <span>{{ item.segment_count }} 段 · {{ item.char_count }} 字</span>
          <span>{{ item.model || '默认' }}</span>
          <span class="sv-note">{{ item.created_at ? new Date(item.created_at).toLocaleString('zh-CN', { hour12: false }) : '' }}</span>
        </div>
      </div>
    </section>

    <!-- 副 API 与压缩策略抽屉 -->
    <fieldset v-if="showAdvanced" class="kd-cmp-card kd-cmp-adv" :disabled="busy || loading || readFailed || !status || savedPreset === null">
      <div class="kd-cmp-card-head">
        <strong>副 API 与压缩策略</strong>
        <span class="sv-note">建议指定便宜快速的副模型（如 Flash / DeepSeek），省主模型额度且不拖慢聊天</span>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">副 API 连接</label>
        <select v-model="prefs.connection_id" class="sv-select">
          <option value="">{{ prefs.model_override.trim() ? '主连接（仅覆盖模型）' : inheritOptionLabel }}</option>
          <option v-if="prefs.connection_id && !effectiveConn" disabled :value="prefs.connection_id">所选连接已失效，请重新选择</option>
          <option v-for="c in connections" :key="c.id" :value="c.id">
            单独指定：{{ c.name || c.id }}（{{ c.model || '未填模型' }}）
          </option>
        </select>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag" for="compact-window">压缩模型窗口</label>
        <input
id="compact-window" v-model.number="prefs.context_window" type="number"
          min="0" max="2097152" step="1" class="sv-input" />
        <p class="sv-note">填 0 沿用主窗口。副模型窗口较小时请填写实际值（4096 至 2097152），长历史会自动分段。</p>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">副模型覆盖</label>
        <ModelPicker
          v-if="useModelSelect"
          :model-value="prefs.model_override"
          :models="availableModels"
          allow-empty
          empty-label="留空（使用所选连接默认模型）"
          placement="auto"
          form-field
          @select="(m) => { prefs.model_override = m; }"
        />
        <input
          v-else
          v-model="prefs.model_override"
          type="text"
          class="sv-input"
          placeholder="留空用所选连接默认模型；或点右侧「拉取模型」直接点选"
          spellcheck="false"
        />
        <button
          v-if="availableModels.length > 0"
          type="button"
          class="sv-btn ghost sv-btn-sm shrink-0"
          @click="manualModelInput = !manualModelInput"
        >{{ useModelSelect ? '手填' : '列表' }}</button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm shrink-0"
          :disabled="loadingModels || !effectiveConn"
          title="拉取并缓存当前副 API 连接下的全部可选模型"
          @click="onRefreshCompactionModels"
        >{{ loadingModels ? '拉取中…' : '拉取模型' }}</button>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">后台破限预设</label>
        <select v-model="auxPresetSelectValue" class="sv-select">
          <option value="">
            跟随当前预设{{ activePresetName ? `（${activePresetName}）` : '' }}
          </option>
          <option value="__none__">关闭（不套用预设，适合 DeepSeek 等非审核模型）</option>
          <option v-for="p in presetList" :key="`cmp-p-${p.id}`" :value="p.id">
            指定预设：{{ p.name }}
          </option>
        </select>
      </div>

      <template v-if="!openRules">
        <div class="sv-inp-row">
          <label class="sv-inp-tag">触发方式</label>
          <select v-model="localMode" class="sv-select">
            <option value="off">仅按需手动点击（默认）</option>
            <option value="manual">手动模式（同按需点击）</option>
            <option value="auto">自动模式（上下文达阈值自动增量压缩）</option>
          </select>
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">保留最近楼层</label>
          <input
            v-model.number="localKeepRecent"
            type="number"
            min="2"
            max="200"
            class="sv-input inject-num"
          />
          <div class="kd-cmp-presets">
            <button type="button" class="kd-cmp-chip" @click="applyKeepPreset(6)">6 条</button>
            <button type="button" class="kd-cmp-chip" @click="applyKeepPreset(12)">12 条（推荐 RP）</button>
            <button type="button" class="kd-cmp-chip" @click="applyKeepPreset(20)">20 条</button>
          </div>
        </div>

        <div v-if="localMode === 'auto'" class="sv-inp-row">
          <label class="sv-inp-tag">自动触发水位</label>
          <input
            v-model.number="localThreshold"
            type="range"
            min="0.5"
            max="0.95"
            step="0.05"
            class="sv-range"
          />
          <output class="sv-tnum">{{ Math.round(localThreshold * 100) }}%</output>
        </div>
      </template>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">归档提醒段数</label>
        <input
          v-model.number="prefs.auto_consolidate_segments"
          type="number"
          min="0"
          max="50"
          class="sv-input inject-num"
        />
        <span class="sv-note">累积满多少段小总结后提示「大总结归档」（0 = 不提醒）</span>
      </div>

      <label class="kd-cmp-check">
        <input v-model="prefs.disable_rp_snip" type="checkbox" />
        <span>保护角色扮演长文：禁用 60% 水位暴力字符裁剪（防止长文正文被静默替换成 `[该消息已裁剪]`）</span>
      </label>

      <label class="kd-cmp-check">
        <input v-model="prefs.strip_tags" type="checkbox" />
        <span>总结前自动清洗 &lt;think&gt;、折叠块、生图标签与状态栏 HTML，并使用真实面具名与角色名</span>
      </label>

      <div class="kd-cmp-prompt-field">
        <label class="sv-note">自定义小总结提示词（留空使用内置 RP 优化模板）</label>
        <textarea
          v-model="prefs.custom_prompt"
          rows="3"
          class="sv-textarea"
          placeholder="留空即用默认模板：保留人物关系、关键事件因果、当前情境、未完成伏笔与约定…"
        />
      </div>

      <div class="kd-cmp-prompt-field">
        <label class="sv-note">自定义大总结归档提示词（留空使用内置编年体章节归档模板）</label>
        <textarea
          v-model="prefs.consolidate_prompt"
          rows="3"
          class="sv-textarea"
          placeholder="留空即用默认归档模板：将多段小总结精炼压缩 40%~60%，保留核心因果与最新状态…"
        />
      </div>

      <div class="sv-btn-row">
        <button type="button" class="sv-btn primary sv-btn-sm" :disabled="strategyLocked || !strategyDirty" @click="onSaveStrategy">
          保存副 API 与策略
        </button>
      </div>
    </fieldset>
  </div>
</template>

<style scoped>
.kd-cmp-adv { min-width: 0; margin: 0; }
.kd-cmp-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-cmp-stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--space-2);
}
@media (max-width: 560px) {
  .kd-cmp-stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.kd-cmp-stat {
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.kd-cmp-k {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-cmp-stat strong {
  font-size: var(--text-base);
  color: var(--sv-ink);
}
.kd-cmp-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.kd-cmp-cfg-toggle {
  margin-left: auto;
}
.kd-cmp-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-cmp-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink);
}
.kd-cmp-meta {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-cmp-editor {
  width: 100%;
  min-height: 150px;
  font-size: var(--text-xs);
  line-height: 1.7;
  resize: vertical;
}
.kd-cmp-editor-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.kd-cmp-empty {
  padding: var(--space-3) var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.7;
}
.kd-cmp-collapse-btn {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}
.kd-cmp-hist-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-cmp-hist-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2-5);
  padding: var(--space-1-5) var(--space-2);
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-bg);
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
}
.kd-cmp-presets {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}
.kd-cmp-chip {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-cmp-chip:hover {
  border-color: var(--sv-pink-deep);
  color: var(--sv-pink-deep);
}
.kd-cmp-check {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.5;
  cursor: pointer;
}
.kd-cmp-check input {
  margin-top: calc(var(--space-1) / 2);
  flex-shrink: 0;
}
.kd-cmp-prompt-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.kd-cmp-route-bar {
  padding: var(--space-1-5) var(--space-2-5);
  border: var(--bw-thin) solid var(--sv-line);
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-bg);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.5;
}
</style>
