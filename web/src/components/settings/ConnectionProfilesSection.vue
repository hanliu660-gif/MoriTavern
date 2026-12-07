<script setup lang="ts">
// 设置区:连接配置(顶部「默认连接与模型」速览 + 折叠多连接卡片 + 现代 ModelPicker 搜索选模 +
// 低频项收纳 + 吸底保存条;任务模式默认连接 TM-SET-1 与全局默认副 API 同屏收口)。
import { computed, onMounted, ref, watch } from 'vue';
import {
  API_STYLE_LABELS,
  API_STYLE_ORDER,
  CONNECTION_CAPABILITIES,
  CONNECTOR_TYPE_LABELS,
  CONNECTOR_TYPE_ORDER,
} from '../../api/labels';
import { useConnectionProfiles, type ConnectionDraft } from '../../composables/useConnectionProfiles';
import SkeletonBlock from '../SkeletonBlock.vue';
import ModelPicker from '../ModelPicker.vue';
import { askConfirm, showToast } from '../../composables/useFeedback';
import {
  getAuxApiConfig,
  getConnectionFallbacks,
  saveAuxApiConfig,
  saveConnectionFallbacks,
  type AuxApiConfig,
} from '../../api/auxApi';
import { listPresets, type PresetLibraryMeta } from '../../api/presets';
import { getCachedModels } from '../../utils/modelListCache';

const props = withDefaults(
  defineProps<{
    /** 可选外部注入的 useConnectionProfiles 实例（单测桩用）；未传时由本分区自行创建 */
    state?: ReturnType<typeof useConnectionProfiles>;
    /** 是否显示(embedded 模式按 activeSection 切换;standalone 恒 true) */
    show?: boolean;
    /** 外部 API 设置保存时递增，触发本页重新载入避免吃旧值 */
    refreshTick?: number;
  }>(),
  {
    state: undefined,
    show: true,
    refreshTick: 0,
  },
);

const emit = defineEmits<{ saved: [] }>();
const profileState = props.state ?? useConnectionProfiles({ onSaved: () => emit('saved') });

const {
  drafts,
  activeIndex,
  loading,
  saving,
  feedback,
  load,
  addDraft,
  requestRemove,
  setActive,
  save,
  taskDefaultConnectionId,
  isTaskMode,
  saveTaskDefaultConnection,
  rowKey,
  testing,
  loadingModels,
  modelsByConn,
  testFeedback,
  testConnection,
  refreshModelsFor,
} = profileState;

const typeLabel = (t: string): string => CONNECTOR_TYPE_LABELS[t] ?? t;
const apiStyleLabel = (s: string): string => API_STYLE_LABELS[s] ?? s;

const keyPlaceholder = (d: ConnectionDraft): string => {
  if (d.clearApiKey) return '将清除已配置密钥 · 保存后生效';
  return d.has_api_key ? `已配置 ${d.api_key_masked} · 留空保持现有` : '粘贴 API Key';
};

async function requestClearKey(d: ConnectionDraft): Promise<void> {
  if (d.clearApiKey) {
    d.clearApiKey = false;
    return;
  }
  const ok = await askConfirm({
    title: '清除 API 密钥',
    message: `确定清除连接「${d.name}」已保存的 API 密钥？该连接将无法鉴权；若它是默认连接，保存后立即影响聊天与任务。`,
    confirmText: '清除',
    danger: true,
  });
  if (!ok) return;
  d.clearApiKey = true;
}

// ===== 折叠状态管理：默认展开当前默认连接与新建草稿，多连接时一屏看清全部 =====
const expandedKeys = ref<Record<string, boolean>>({});
const initializedExpand = ref(false);

function isRowExpanded(i: number): boolean {
  if (drafts.value.length <= 1) return true;
  const key = rowKey(i);
  if (key in expandedKeys.value) return Boolean(expandedKeys.value[key]);
  const d = drafts.value[i];
  if (!d?.id) return true;
  return activeIndex.value === i;
}

function toggleRowExpand(i: number): void {
  const key = rowKey(i);
  expandedKeys.value = { ...expandedKeys.value, [key]: !isRowExpanded(i) };
}

function setAllExpanded(open: boolean): void {
  const next: Record<string, boolean> = {};
  drafts.value.forEach((_, idx) => {
    next[rowKey(idx)] = open;
  });
  expandedKeys.value = next;
}

const allExpanded = computed(() =>
  drafts.value.length > 0 && drafts.value.every((_, idx) => isRowExpanded(idx)),
);

function onAddDraft(): void {
  addDraft();
  const idx = drafts.value.length - 1;
  if (idx >= 0) {
    expandedKeys.value = { ...expandedKeys.value, [rowKey(idx)]: true };
  }
}

function onSelectDefaultIndex(idx: number): void {
  const target = drafts.value[idx];
  if (!target || !target.enabled) return;
  setActive(idx);
  expandedKeys.value = { ...expandedKeys.value, [rowKey(idx)]: true };
}

// ===== 顶部「当前默认连接与模型」速览卡 =====
const resolvedDefaultIndex = computed<number>(() => {
  if (activeIndex.value != null && drafts.value[activeIndex.value]) {
    return activeIndex.value;
  }
  return drafts.value.findIndex((d) => d.enabled);
});

const defaultDraft = computed<ConnectionDraft | null>(() => {
  const idx = resolvedDefaultIndex.value;
  return idx >= 0 ? (drafts.value[idx] ?? null) : null;
});

function onHeroDefaultConnChange(e: Event): void {
  const idx = Number((e.target as HTMLSelectElement).value);
  if (Number.isInteger(idx) && idx >= 0) onSelectDefaultIndex(idx);
}

// ===== 模型列表与 ModelPicker =====
const rowModels = (i: number): string[] => modelsByConn.value[rowKey(i)] ?? [];
const manualModelRows = ref<Record<string, boolean>>({});
const useModelSelect = (i: number): boolean =>
  rowModels(i).length > 0 && !manualModelRows.value[rowKey(i)];

function toggleManualModel(i: number): void {
  const key = rowKey(i);
  manualModelRows.value = { ...manualModelRows.value, [key]: !manualModelRows.value[key] };
}

async function onRefreshModels(i: number): Promise<void> {
  await refreshModelsFor(i);
  if (rowModels(i).length > 0) {
    const key = rowKey(i);
    manualModelRows.value = { ...manualModelRows.value, [key]: false };
  }
}

// ===== 高级区摘要（折叠时一眼看清是否配置了备用地址/特殊协议/能力位） =====
function fallbackCount(d: ConnectionDraft): number {
  if (!d.id) return 0;
  return (fallbackTextByConn.value[d.id] ?? '')
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean).length;
}

function advancedSummary(d: ConnectionDraft): string {
  const parts: string[] = [typeLabel(d.connector_type), apiStyleLabel(d.api_style)];
  const fb = fallbackCount(d);
  if (fb > 0) parts.push(`备用 ${fb} 条`);
  const caps = CONNECTION_CAPABILITIES.filter((c) => d[c.key]).map((c) => c.label);
  if (caps.length > 0) parts.push(caps.slice(0, 2).join('/') + (caps.length > 2 ? ` +${caps.length - 2}` : ''));
  return parts.join(' · ');
}

/** 任务默认连接引用悬空(已不存在/停用) */
const taskDefaultDangling = computed(() =>
  !!taskDefaultConnectionId.value
  && !drafts.value.some((d) => d.id === taskDefaultConnectionId.value && d.enabled),
);

function onTaskDefaultChange(e: Event): void {
  void saveTaskDefaultConnection((e.target as HTMLSelectElement).value);
}

// ===== 全局默认副 API（记忆表 / 会话压缩 / 小手机 / 生图提词统一继承） =====
const auxConfig = ref<AuxApiConfig>({
  connection_id: '',
  model_override: '',
  apply_preset_framing: true,
  preset_id: '',
});
const savingAux = ref(false);
const auxManualModel = ref(false);
const presetList = ref<PresetLibraryMeta[]>([]);
const activePresetName = ref('');
const presetDisplayLabel = (p: PresetLibraryMeta): string => {
  const dupCount = presetList.value.filter((x) => x.name === p.name).length;
  if (dupCount <= 1) return p.name;
  const tag = p.is_active ? '当前启用' : `#${p.id.slice(0, 6)}`;
  return `${p.name}（${tag}）`;
};
const auxDangling = computed(
  () =>
    !!auxConfig.value.connection_id
    && !drafts.value.some((d) => d.id === auxConfig.value.connection_id && d.enabled),
);

const auxTargetConnIndex = computed<number>(() => {
  if (auxConfig.value.connection_id) {
    return drafts.value.findIndex((d) => d.id === auxConfig.value.connection_id);
  }
  return activeIndex.value ?? drafts.value.findIndex((d) => d.enabled);
});

const auxModelOptions = computed<string[]>(() => {
  const idx = auxTargetConnIndex.value;
  if (idx < 0) return [];
  const d = drafts.value[idx];
  const fromMem = modelsByConn.value[rowKey(idx)] ?? [];
  const fromCache = d?.id ? getCachedModels(d.id, d.base_url) : [];
  return fromMem.length > 0 ? fromMem : fromCache;
});
const useAuxModelSelect = computed(() => auxModelOptions.value.length > 0 && !auxManualModel.value);

async function refreshAuxModels(): Promise<void> {
  const idx = auxTargetConnIndex.value;
  if (idx < 0) return;
  await onRefreshModels(idx);
  auxManualModel.value = false;
}

const auxPresetSelectValue = computed<string>({
  get() {
    if (auxConfig.value.apply_preset_framing === false || auxConfig.value.preset_id === '__none__') {
      return '__none__';
    }
    return auxConfig.value.preset_id ?? '';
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

async function loadPresetChoices(): Promise<void> {
  try {
    const res = await listPresets();
    presetList.value = res.presets ?? [];
    const active = presetList.value.find((p) => p.id === res.active_id || p.is_active);
    activePresetName.value = active?.name ?? '';
  } catch {
    // 独立单测或无预设库时忽略
  }
}

async function loadAuxConfig(): Promise<void> {
  try {
    const loaded = await getAuxApiConfig();
    auxConfig.value = {
      connection_id: loaded.connection_id ?? '',
      model_override: loaded.model_override ?? '',
      apply_preset_framing: loaded.apply_preset_framing ?? true,
      preset_id: loaded.preset_id ?? '',
    };
  } catch {
    // 独立单测或旧后端忽略
  }
}

async function onSaveAuxConfig(): Promise<void> {
  savingAux.value = true;
  try {
    const presetId = auxPresetSelectValue.value;
    auxConfig.value = await saveAuxApiConfig({
      connection_id: auxConfig.value.connection_id,
      model_override: auxConfig.value.model_override.trim(),
      apply_preset_framing: presetId !== '__none__',
      preset_id: presetId,
    });
    showToast('已保存全局副 API，记忆表/压缩/小手机/生图将自动继承', 'success');
  } catch (e: unknown) {
    showToast(`保存副 API 失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  } finally {
    savingAux.value = false;
  }
}

// ===== 备用镜像地址 & 未保存脏态检测 =====
const fallbackTextByConn = ref<Record<string, string>>({});
const savedSnapshot = ref('');

function buildSnapshot(): string {
  return JSON.stringify({
    activeIndex: activeIndex.value,
    drafts: drafts.value,
    fallbacks: fallbackTextByConn.value,
  });
}

function captureSnapshot(): void {
  savedSnapshot.value = buildSnapshot();
}

const isDirty = computed(() => savedSnapshot.value !== '' && savedSnapshot.value !== buildSnapshot());

async function loadFallbacks(): Promise<void> {
  try {
    const map = await getConnectionFallbacks();
    const next: Record<string, string> = {};
    for (const [cid, list] of Object.entries(map)) {
      next[cid] = list.join('\n');
    }
    fallbackTextByConn.value = next;
  } catch {
    // 独立单测或旧后端忽略
  }
}

function getFallbackText(connId: string): string {
  return connId ? (fallbackTextByConn.value[connId] ?? '') : '';
}

function setFallbackText(connId: string, val: string): void {
  if (!connId) return;
  fallbackTextByConn.value = { ...fallbackTextByConn.value, [connId]: val };
}

async function onSaveConnectionsAndFallbacks(): Promise<void> {
  await save();
  const payload: Record<string, string[]> = {};
  for (const d of drafts.value) {
    if (!d.id) continue;
    const lines = (fallbackTextByConn.value[d.id] ?? '')
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (lines.length > 0) payload[d.id] = lines;
  }
  try {
    await saveConnectionFallbacks(payload);
  } catch {
    // 主连接已保存成功，备用域名保存失败不阻塞主流程
  }
  if (feedback.value?.kind !== 'err') {
    captureSnapshot();
  }
}

async function loadAll(): Promise<void> {
  await Promise.all([load(), loadFallbacks()]);
  if (!initializedExpand.value && drafts.value.length > 0) {
    initializedExpand.value = true;
    const defIdx = resolvedDefaultIndex.value;
    if (defIdx >= 0) {
      expandedKeys.value = { [rowKey(defIdx)]: true };
    }
  }
  captureSnapshot();
}

onMounted(() => {
  void loadAll();
  void loadAuxConfig();
  void loadPresetChoices();
});

watch(
  () => props.refreshTick,
  (tick, prev) => {
    if (tick !== prev) void loadAll();
  },
);
</script>

<template>
  <div v-show="props.show" class="sv-field sv-conn-section">
    <div class="sv-field-label"><span class="sv-supreme red" /> 连接配置</div>
    <div class="sv-stack">
      <SkeletonBlock v-if="loading" :lines="2" />
      <div v-else-if="!drafts.length" class="sv-count">暂无连接，点下方「新增连接」添加一条。</div>

      <!-- 顶部「当前默认连接与模型」速览切换卡：一眼看清并直切主聊天连接与模型 -->
      <section v-if="defaultDraft" class="kd-conn-hero" aria-label="当前默认连接与模型">
        <div class="kd-conn-hero-head">
          <div class="kd-conn-hero-title">
            <span class="kd-conn-live-dot" aria-hidden="true" />
            <strong>当前默认主模型</strong>
            <span v-if="isDirty" class="kd-dirty-pill">待保存</span>
          </div>
          <div class="kd-conn-hero-ops">
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :disabled="testing[rowKey(resolvedDefaultIndex)]"
              @click="testConnection(resolvedDefaultIndex)"
            >
              {{ testing[rowKey(resolvedDefaultIndex)] ? '测试中…' : '测试默认连接' }}
            </button>
          </div>
        </div>

        <div class="kd-conn-hero-grid">
          <label class="kd-conn-hero-field">
            <span class="kd-conn-hero-label">默认连接</span>
            <select
              class="sv-select"
              :value="resolvedDefaultIndex"
              @change="onHeroDefaultConnChange"
            >
              <option
                v-for="(d, idx) in drafts"
                :key="`hero-conn-${d.id || idx}`"
                :value="idx"
                :disabled="!d.enabled"
              >
                {{ d.name || '(未命名)' }}{{ d.enabled ? '' : '（已停用）' }}
              </option>
            </select>
          </label>

          <div class="kd-conn-hero-field">
            <span class="kd-conn-hero-label">默认模型</span>
            <div class="kd-conn-model-row">
              <ModelPicker
                v-if="useModelSelect(resolvedDefaultIndex)"
                :model-value="defaultDraft.model"
                :models="rowModels(resolvedDefaultIndex)"
                placement="down"
                form-field
                placeholder="— 选择默认模型 —"
                @select="(m) => { if (defaultDraft) defaultDraft.model = m; }"
              />
              <input
                v-else
                v-model="defaultDraft.model"
                type="text"
                class="sv-input"
                placeholder="输入模型名或点右侧拉取列表"
                spellcheck="false"
              />
              <button
                v-if="rowModels(resolvedDefaultIndex).length > 0"
                type="button"
                class="sv-btn ghost sv-btn-sm shrink-0"
                @click="toggleManualModel(resolvedDefaultIndex)"
              >{{ useModelSelect(resolvedDefaultIndex) ? '手填' : '列表' }}</button>
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm shrink-0"
                :disabled="defaultDraft.connector_type === 'mock' || loadingModels[rowKey(resolvedDefaultIndex)]"
                @click="onRefreshModels(resolvedDefaultIndex)"
              >{{ loadingModels[rowKey(resolvedDefaultIndex)] ? '加载中…' : '刷新列表' }}</button>
            </div>
          </div>
        </div>

        <div class="kd-conn-hero-meta">
          <span class="kd-conn-hero-url" :title="defaultDraft.base_url">
            接口：{{ defaultDraft.base_url || '未填 BASE URL' }}
          </span>
          <span
            v-if="testFeedback[rowKey(resolvedDefaultIndex)]"
            class="sv-conn-test-result"
            :class="testFeedback[rowKey(resolvedDefaultIndex)]?.kind"
          >{{ testFeedback[rowKey(resolvedDefaultIndex)]?.text }}</span>
        </div>
      </section>

      <!-- 连接池头：条数 + 全部展开/收起 -->
      <div v-if="drafts.length > 0" class="kd-conn-list-head">
        <span class="sv-field-label sub">全部连接（{{ drafts.length }} 条）</span>
        <button
          v-if="drafts.length > 1"
          type="button"
          class="sv-btn ghost sv-btn-sm"
          @click="setAllExpanded(!allExpanded)"
        >{{ allExpanded ? '全部收起' : '全部展开' }}</button>
      </div>

      <!-- 连接卡片列表：默认折叠成单行，展开显示核心 4 项 + 折叠高级区 -->
      <div
        v-for="(d, i) in drafts"
        :key="d.id || 'new-' + i"
        class="sv-conn-card"
        :class="{ 'is-default': activeIndex === i, 'is-disabled': !d.enabled }"
      >
        <div class="kd-conn-summary">
          <label class="sv-conn-def" :for="`conn-default-${i}`">
            <input
              :id="`conn-default-${i}`"
              type="radio"
              name="kedai-conn-default"
              :checked="activeIndex === i"
              :disabled="!d.enabled"
              :title="d.enabled ? '设为默认连接' : '已停用的连接不能作为默认连接'"
              @change="onSelectDefaultIndex(i)"
            />
            <span>默认</span>
          </label>

          <button
            type="button"
            class="kd-conn-summary-main"
            :aria-expanded="isRowExpanded(i)"
            @click="toggleRowExpand(i)"
          >
            <span class="kd-conn-name">{{ d.name.trim() || '(未命名连接)' }}</span>
            <span v-if="activeIndex === i" class="kd-conn-badge-default">当前默认</span>
            <span v-if="!d.enabled" class="kd-conn-badge-off">已停用</span>
            <code class="kd-conn-model-pill" :title="d.model || '未设模型'">{{ d.model || '未设模型' }}</code>
          </button>

          <div class="kd-conn-summary-ops">
            <label class="kd-conn-enable-toggle" :for="`conn-enabled-${i}`" title="启用或停用此连接">
              <input :id="`conn-enabled-${i}`" v-model="d.enabled" type="checkbox" />
              <span>启用</span>
            </label>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm"
              @click="toggleRowExpand(i)"
            >{{ isRowExpanded(i) ? '收起 ▴' : '编辑 ▾' }}</button>
          </div>
        </div>

        <!-- 展开主体：用 v-show 保留 DOM（兼容 SSR 单测），视觉上折叠卡仅占一行 -->
        <div v-show="isRowExpanded(i)" class="kd-conn-body">
          <div class="sv-inp-row">
            <label class="sv-inp-tag">名称</label>
            <input
              v-model="d.name"
              type="text"
              class="sv-input"
              placeholder="连接名称（如 哈基米官方 / DeepSeek 公益站）"
              spellcheck="false"
            />
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">BASE URL</label>
            <input
              v-model="d.base_url"
              type="text"
              class="sv-input"
              placeholder="https://api.openai.com/v1"
              spellcheck="false"
            />
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">API KEY</label>
            <input
              v-model="d.api_key"
              type="password"
              class="sv-input"
              :placeholder="keyPlaceholder(d)"
              autocomplete="off"
              spellcheck="false"
              @input="d.clearApiKey = false"
            />
            <button
              v-if="d.has_api_key && d.id"
              type="button"
              class="sv-btn danger sv-btn-sm"
              :title="d.clearApiKey ? '撤销清除(尚未保存生效)' : '清除已保存的密钥,保存后生效'"
              @click="requestClearKey(d)"
            >{{ d.clearApiKey ? '撤销清除' : '清除' }}</button>
          </div>

          <div class="sv-inp-row">
            <label class="sv-inp-tag">MODEL</label>
            <ModelPicker
              v-if="useModelSelect(i)"
              :model-value="d.model"
              :models="rowModels(i)"
              placement="auto"
              form-field
              placeholder="— 选择模型 —"
              @select="(m) => { d.model = m; }"
            />
            <input
              v-else
              v-model="d.model"
              type="text"
              class="sv-input"
              placeholder="模型名（可手填，或点右侧拉取并缓存列表）"
              spellcheck="false"
            />
            <button
              v-if="rowModels(i).length > 0"
              type="button"
              class="sv-btn ghost sv-btn-sm shrink-0"
              :title="useModelSelect(i) ? '切换为手动输入模型名' : '切换为已缓存的模型搜索列表'"
              @click="toggleManualModel(i)"
            >{{ useModelSelect(i) ? '手填' : '列表' }}</button>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm shrink-0"
              :disabled="d.connector_type === 'mock' || loadingModels[rowKey(i)]"
              title="向该连接的 API 拉取可用模型列表并自动缓存（下次打开无需重拉）"
              @click="onRefreshModels(i)"
            >{{ loadingModels[rowKey(i)] ? '加载中…' : rowModels(i).length > 0 ? '刷新列表' : '从 API 加载' }}</button>
          </div>

          <!-- 低频项统一收纳：协议类型 / 接口格式 / 备用镜像地址 / 模型能力位 -->
          <details class="kd-conn-adv">
            <summary class="kd-conn-adv-summary">
              <span>高级与能力</span>
              <span class="kd-conn-adv-meta">{{ advancedSummary(d) }}</span>
            </summary>
            <div class="kd-conn-adv-body">
              <div class="kd-conn-pair">
                <div class="sv-inp-row">
                  <label class="sv-inp-tag">类型</label>
                  <select v-model="d.connector_type" class="sv-select">
                    <option v-for="t in CONNECTOR_TYPE_ORDER" :key="t" :value="t">
                      {{ typeLabel(t) }}
                    </option>
                  </select>
                </div>
                <div class="sv-inp-row">
                  <label class="sv-inp-tag" title="接口方言:决定请求端点与流式协议;保存时按 BASE URL 端点后缀自动识别,此处可显式指定">接口格式</label>
                  <select v-model="d.api_style" class="sv-select">
                    <option v-for="s in API_STYLE_ORDER" :key="s" :value="s">
                      {{ apiStyleLabel(s) }}
                    </option>
                  </select>
                </div>
              </div>

              <div v-if="d.id" class="sv-inp-row sv-conn-fb-row">
                <label class="sv-inp-tag" title="主地址遇到 DNS 污染、ECONNRESET 或 524/502 时，自动无缝切换下列备用镜像域名重试">备用地址</label>
                <textarea
                  :value="getFallbackText(d.id)"
                  rows="2"
                  class="sv-textarea sv-conn-fb-input"
                  placeholder="可选，每行一个备用域名（如 https://gcli2.ggchan.dev/v1）"
                  spellcheck="false"
                  @input="setFallbackText(d.id, ($event.target as HTMLTextAreaElement).value)"
                />
              </div>

              <div class="sv-inp-row sv-conn-caps">
                <label class="sv-inp-tag">模型能力</label>
                <div class="sv-conn-cap-list">
                  <label
                    v-for="cap in CONNECTION_CAPABILITIES"
                    :key="cap.key"
                    class="sv-conn-cap"
                    :class="{ reserved: cap.reserved }"
                    :title="cap.tip"
                  >
                    <input v-model="d[cap.key]" type="checkbox" />
                    <span>{{ cap.label }}</span>
                  </label>
                </div>
              </div>
            </div>
          </details>

          <!-- 卡片底栏：左侧测速，右侧设为默认与删除（远离顶部启用开关防误触） -->
          <div class="kd-conn-card-foot">
            <div class="kd-conn-card-foot-left">
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm"
                :disabled="testing[rowKey(i)]"
                @click="testConnection(i)"
              >
                {{ testing[rowKey(i)] ? '测试中...' : '测试连接' }}
              </button>
              <span
                v-if="testFeedback[rowKey(i)]"
                class="sv-conn-test-result"
                :class="testFeedback[rowKey(i)]?.kind"
              >{{ testFeedback[rowKey(i)]?.text }}</span>
            </div>
            <div class="kd-conn-card-foot-right">
              <button
                v-if="activeIndex !== i && d.enabled"
                type="button"
                class="sv-btn ghost sv-btn-sm"
                @click="onSelectDefaultIndex(i)"
              >设为默认</button>
              <button
                type="button"
                class="sv-btn danger sv-btn-sm"
                @click="requestRemove(i)"
              >删除</button>
            </div>
          </div>
        </div>
      </div>

      <!-- 任务模式默认连接(TM-SET-1):仅任务模式显示 -->
      <div v-if="isTaskMode" class="sv-separator">
        <div class="sv-field-label sub">任务模式默认连接</div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">默认连接</label>
          <select
            :value="taskDefaultConnectionId"
            class="sv-select"
            title="任务未单独指定连接时的缺省;逐任务与流程节点的显式选择仍优先。引用失效(被删/停用)时任务回退默认连接"
            @change="onTaskDefaultChange"
          >
            <option value="">跟随默认连接</option>
            <option
              v-for="d in drafts"
              :key="d.id || d.name"
              :value="d.id"
              :disabled="!d.id || !d.enabled"
            >
              {{ d.name || '(未命名)' }}{{ d.model ? `｜${d.model}` : '' }}{{ d.enabled ? '' : '(已停用)' }}
            </option>
          </select>
        </div>
        <p class="sv-note">
          任务模式未单独指定连接时使用(聊天的角色扮演不受影响)。新增的连接先「保存连接配置」后才能被选为任务默认。
        </p>
        <p v-if="taskDefaultDangling" class="sv-note flow-tool-warn">
          当前任务默认连接已不存在或已停用，运行任务时将回退默认连接；请改选或清除。
        </p>
      </div>

      <!-- 全局默认副 API：配一次即可被记忆表 / 会话压缩 / 小手机 / 生图提词自动继承 -->
      <div class="sv-separator">
        <div class="sv-field-label sub">全局默认副 API（轻快辅助模型）</div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">副 API 连接</label>
          <select v-model="auxConfig.connection_id" class="sv-select">
            <option value="">不单独指定（默认跟随主聊天连接）</option>
            <option
              v-for="d in drafts"
              :key="`aux-${d.id || d.name}`"
              :value="d.id"
              :disabled="!d.id || !d.enabled"
            >
              {{ d.name || '(未命名)' }}{{ d.model ? `｜${d.model}` : '' }}{{ d.enabled ? '' : '(已停用)' }}
            </option>
          </select>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">快模型覆写</label>
          <ModelPicker
            v-if="useAuxModelSelect"
            :model-value="auxConfig.model_override"
            :models="auxModelOptions"
            allow-empty
            empty-label="留空（使用所选连接默认模型）"
            placement="auto"
            form-field
            @select="(m) => { auxConfig.model_override = m; }"
          />
          <input
            v-else
            v-model="auxConfig.model_override"
            type="text"
            class="sv-input"
            placeholder="可选，如 deepseek-chat / gemini-2.5-flash（留空用所选连接默认模型）"
            spellcheck="false"
          />
          <button
            v-if="auxModelOptions.length > 0"
            type="button"
            class="sv-btn ghost sv-btn-sm shrink-0"
            @click="auxManualModel = !auxManualModel"
          >{{ useAuxModelSelect ? '手填' : '列表' }}</button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm shrink-0"
            :disabled="auxTargetConnIndex < 0"
            title="从当前副 API 连接拉取并缓存可选模型列表"
            @click="refreshAuxModels"
          >拉取模型</button>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">后台破限预设</label>
          <select v-model="auxPresetSelectValue" class="sv-select" :disabled="savingAux">
            <option value="">
              跟随当前激活 ST 预设{{ activePresetName ? `（${activePresetName}）` : '' }}
            </option>
            <option value="__none__">关闭（不套用预设，适合 DeepSeek 等非审核模型）</option>
            <option v-for="p in presetList" :key="`aux-p-${p.id}`" :value="p.id">
              指定预设：{{ presetDisplayLabel(p) }}
            </option>
          </select>
          <button
            type="button"
            class="sv-btn primary sv-btn-sm shrink-0"
            :disabled="savingAux"
            @click="onSaveAuxConfig"
          >
            {{ savingAux ? '保存中…' : '保存副 API' }}
          </button>
        </div>
        <p class="sv-note">
          配好一次后，结构化记忆表、会话压缩总结、剧情小手机、生图提词凡是留空的都会自动共用这套轻快模型（各模块内仍可单独覆盖）。
        </p>
        <p v-if="auxDangling" class="sv-note flow-tool-warn">
          当前全局副 API 指向的连接已不存在或已停用，运行期将回退主连接；请重新选择并保存。
        </p>
      </div>

      <p class="sv-note">
        连接信息全局共享：角色扮演使用「默认」那套连接。
        <template v-if="isTaskMode">
          任务模式未单独选择时也走它，可用上方「任务模式默认连接」改指其它连接(逐任务 / 流程节点的显式选择仍优先)。
        </template>
        密钥只写不回显，留空表示不修改已有密钥；要清除已保存的密钥，用「清除」按钮并保存。
      </p>

      <!-- 吸底操作条：滚到任何位置都能随时新增或保存，带未保存变更提示 -->
      <div class="kd-conn-sticky-bar">
        <div class="kd-conn-sticky-status">
          <span v-if="isDirty" class="kd-dirty-dot">● 有未保存修改</span>
          <span v-else-if="feedback" class="sv-conn-test-result" :class="feedback.kind">{{ feedback.text }}</span>
        </div>
        <div class="kd-conn-sticky-actions">
          <button type="button" class="sv-btn ghost" :disabled="loading" @click="onAddDraft">
            ＋ 新增连接
          </button>
          <button
            type="button"
            class="sv-btn primary"
            :disabled="saving || loading"
            @click="onSaveConnectionsAndFallbacks"
          >
            {{ saving ? '保存中...' : '保存连接配置' }}
          </button>
        </div>
      </div>
    </div>
    <div v-if="feedback && isDirty" class="sv-feedback" :class="feedback.kind">{{ feedback.text }}</div>
  </div>
</template>

<style scoped>
.kd-conn-hero { display: flex; flex-direction: column; gap: var(--space-2-5); padding: var(--space-3-5); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-pink-medium); background: var(--sv-surface-elevated); }
.kd-conn-hero-head, .kd-conn-list-head, .kd-conn-card-foot, .kd-conn-adv-summary { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); }
.kd-conn-hero-title { display: inline-flex; align-items: center; gap: var(--space-2); font-size: var(--text-sm); color: var(--sv-ink); }
.kd-conn-live-dot { width: 8px; height: 8px; border-radius: 999px; background: var(--sv-green-deep); flex: none; }
.kd-dirty-pill, .kd-conn-badge-default { padding: 0 var(--space-1-5); border-radius: 999px; background: var(--sv-pink-light); color: var(--sv-pink-deep); font-size: var(--text-2xs); font-weight: 700; flex: none; }
.kd-conn-badge-off { padding: 0 var(--space-1-5); border-radius: 999px; background: var(--sv-surface); color: var(--sv-ink-faint); font-size: var(--text-2xs); flex: none; }
.kd-conn-hero-ops, .kd-conn-summary-ops, .kd-conn-card-foot-left, .kd-conn-card-foot-right, .kd-conn-sticky-actions { display: inline-flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); }
.kd-conn-hero-grid { display: grid; grid-template-columns: minmax(180px, 0.9fr) minmax(0, 1.3fr); gap: var(--space-2-5); align-items: end; }
.kd-conn-hero-field { display: flex; flex-direction: column; gap: var(--space-1); min-width: 0; }
.kd-conn-hero-label { font-size: var(--text-xs); font-weight: 700; color: var(--sv-ink-dim); }
.kd-conn-model-row { display: flex; align-items: center; gap: var(--space-1-5); min-width: 0; }
.kd-conn-hero-meta { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2); font-size: var(--text-xs); color: var(--sv-ink-faint); }
.kd-conn-hero-url { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; font-family: var(--font-mono); }

.sv-conn-card { display: flex; flex-direction: column; border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-white); transition: border-color var(--dur-fast) var(--ease-standard), box-shadow var(--dur-fast) var(--ease-standard); }
.sv-conn-card.is-default { border-color: var(--sv-pink-deep); box-shadow: inset 3px 0 0 var(--sv-pink-deep); }
.sv-conn-card.is-disabled { opacity: 0.72; }
.kd-conn-summary { display: flex; align-items: center; gap: var(--space-2); padding: var(--space-2-5) var(--space-3); min-width: 0; }
.sv-conn-def, .kd-conn-enable-toggle { display: inline-flex; align-items: center; gap: var(--space-1); flex: none; font-size: var(--text-xs); color: var(--sv-ink-dim); cursor: pointer; }
.sv-conn-def input[type='radio'] { flex: none; width: 14px; height: 14px; margin: 0; }
.kd-conn-summary-main { flex: 1; min-width: 0; display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-1-5); border: 0; padding: 0; background: transparent; text-align: left; cursor: pointer; color: var(--sv-ink); }
.kd-conn-name { font-size: var(--text-sm); font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 180px; }
.kd-conn-model-pill { padding: 0 var(--space-1-5); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface); color: var(--sv-ink-dim); font-size: var(--text-2xs); font-family: var(--font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 240px; }
.kd-conn-body { display: flex; flex-direction: column; gap: var(--space-2-5); padding: var(--space-3); border-top: var(--bw-thin) solid var(--sv-line); }
.kd-conn-adv { border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface); }
.kd-conn-adv-summary { padding: var(--space-2) var(--space-2-5); font-size: var(--text-xs); font-weight: 700; color: var(--sv-ink-soft); cursor: pointer; }
.kd-conn-adv-meta { font-weight: 400; color: var(--sv-ink-faint); font-size: var(--text-2xs); }
.kd-conn-adv-body { display: flex; flex-direction: column; gap: var(--space-2-5); padding: 0 var(--space-2-5) var(--space-2-5); }
.kd-conn-pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2-5); }
.sv-conn-caps, .sv-conn-fb-row { align-items: flex-start; }
.sv-conn-cap-list { display: flex; flex-wrap: wrap; gap: var(--space-1-5) var(--space-4); padding-top: var(--space-1); }
.sv-conn-cap { display: inline-flex; align-items: center; gap: var(--space-1-5); font-size: var(--text-xs); cursor: help; }
.sv-conn-cap.reserved { color: var(--sv-ink-faint); }
.sv-conn-cap.reserved span { border-bottom: 1px dashed var(--sv-line-strong); }
.sv-conn-fb-input { flex: 1; min-width: 0; font-size: var(--text-xs); line-height: 1.45; resize: vertical; }
.kd-conn-card-foot { padding-top: var(--space-2); border-top: var(--bw-thin) solid var(--sv-line); }
.sv-conn-test-result { font-size: var(--text-xs); line-height: 1.5; overflow-wrap: anywhere; }
.sv-conn-test-result.ok { color: var(--sv-green-deep); }
.sv-conn-test-result.err { color: var(--sv-red); }
.sv-conn-test-result.info { color: var(--sv-blue); }

.kd-conn-sticky-bar { position: sticky; bottom: calc(-1 * var(--space-5)); z-index: 5; display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); margin-top: var(--space-3); padding: var(--space-2-5) var(--space-3); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-paper); box-shadow: var(--shadow-modal); }
.kd-conn-sticky-status { display: inline-flex; align-items: center; gap: var(--space-2); min-width: 0; font-size: var(--text-xs); }
.kd-dirty-dot { color: var(--sv-pink-deep); font-weight: 700; }
.kd-conn-sticky-actions { margin-left: auto; }

@media (max-width: 767px) {
  .kd-conn-hero-grid, .kd-conn-pair { grid-template-columns: 1fr; }
  .kd-conn-summary { flex-wrap: wrap; }
  /* 手机端取消悬空吸底遮挡：自然流落底，避免压住「默认连接」卡片头部与底部透边 */
  .kd-conn-sticky-bar {
    position: static;
    bottom: auto;
    box-shadow: none;
    margin-top: var(--space-2);
  }
}
</style>
