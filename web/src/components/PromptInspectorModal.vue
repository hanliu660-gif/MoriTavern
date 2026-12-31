<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
import { useReaderMode } from './reader/readerMode';
// 请求透视镜（Prompt Inspector）：顶栏一键直达，透明查看即将发给模型的完整消息树、
// 世界书命中条目、当前 MVU 变量快照与自动脱敏的 JSON 请求体。
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import * as api from '../api';
import { authorizedFetch, BASE } from '../api/client';
import { useDialogFocus } from '../composables/useDialogFocus';
import { readTavernCalls } from '../composables/resourceFrameUtils';
import { showToast } from '../composables/useFeedback';
import {
  buildRedactedPayload,
  isWorldbookBlock,
  summarizeInspectorBlocks,
  type InspectorBlock,
} from '../utils/promptInspector';

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

const modalMask = ref<HTMLElement | null>(null);
const close = (): void => emit('close');
useDialogFocus(modalMask, close);

const store = useAppStore();
const { currentSessionId, currentCharacterId, currentCharacterName, model, mvuVariables } =
  storeToRefs(store);

type InspectorTab = 'tree' | 'diag' | 'json';
const activeTab = ref<InspectorTab>('tree');
const loading = ref(false);
const counting = ref(false);
const errorMsg = ref('');
const sourceMode = ref<'st_preset' | 'layers'>('layers');
const presetName = ref('');
const blocks = ref<InspectorBlock[]>([]);
const warnings = ref<string[]>([]);
const compatDiag = ref<Record<string, unknown> | null>(null);
const expandedIdx = ref<Record<number, boolean>>({});
const roleFilter = ref<string>('all');
const searchQuery = ref('');

const summary = computed(() => summarizeInspectorBlocks(blocks.value));

const filteredBlocks = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  return blocks.value.filter((b) => {
    if (roleFilter.value !== 'all' && b.role !== roleFilter.value) return false;
    if (!q) return true;
    return (
      (b.content || '').toLowerCase().includes(q)
      || (b.sourceName || '').toLowerCase().includes(q)
      || (b.kind || '').toLowerCase().includes(q)
    );
  });
});

const redactedJsonText = computed(() => {
  try {
    return JSON.stringify(
      buildRedactedPayload({
        mode: sourceMode.value,
        presetName: presetName.value || undefined,
        model: model.value || undefined,
        characterName: currentCharacterName.value || undefined,
        blocks: blocks.value,
        mvuVars: (mvuVariables.value as unknown as Record<string, unknown>) ?? null,
      }),
      null,
      2,
    );
  } catch (e: unknown) {
    return `// 脱敏快照生成失败：${e instanceof Error ? e.message : String(e)}`;
  }
});

function toggleBlock(index: number): void {
  expandedIdx.value = { ...expandedIdx.value, [index]: !expandedIdx.value[index] };
}

function expandAll(openAll: boolean): void {
  const next: Record<number, boolean> = {};
  if (openAll) {
    for (const b of blocks.value) next[b.index] = true;
  }
  expandedIdx.value = next;
}

let request = 0;
onBeforeUnmount(() => { request++; });
async function loadCompatDiag(id = request): Promise<void> {
  try {
    const qs = new URLSearchParams();
    if (currentCharacterId.value) qs.set('character_id', currentCharacterId.value);
    if (currentSessionId.value) qs.set('session_id', currentSessionId.value);
    qs.set('top', '30');
    const res = await authorizedFetch(`${BASE}/diagnostics/compat?${qs.toString()}`, undefined, false);
    if (res.ok) {
      const data = await res.json() as Record<string, unknown>;
      if (id === request) compatDiag.value = data;
    }
  } catch {
    if (id === request) compatDiag.value = null;
  }
}

async function copyCompatDiag(): Promise<void> {
  const id = request;
  if (!compatDiag.value) await loadCompatDiag(id);
  if (id !== request) return;
  const localCallLog = readTavernCalls();
  const payload = {
    compat_diag: compatDiag.value,
    local_tavern_call_log: localCallLog.slice(-15),
  };
  try {
    await navigator.clipboard.writeText(JSON.stringify(payload, null, 2));
    showToast('已复制精简兼容诊断包（零密钥，可直接发给排查）', 'success');
  } catch {
    showToast('复制失败，请检查剪贴板权限', 'error');
  }
}

const compatWb = computed(() => (compatDiag.value?.worldbook as Record<string, unknown> | undefined) ?? null);
const compatTopEntries = computed(() =>
  ((compatWb.value?.top_active_entries as Array<Record<string, unknown>> | undefined) ?? []).slice(0, 20),
);
const compatEjsErrors = computed(() =>
  (compatWb.value?.ejs_error_entries as Array<Record<string, unknown>> | undefined) ?? [],
);
const compatMvu = computed(() => (compatDiag.value?.mvu as Record<string, unknown> | undefined) ?? null);
const compatTelemetry = computed(() =>
  ((compatDiag.value?.frame_telemetry as Array<Record<string, unknown>> | undefined) ?? []).slice(0, 12),
);

async function loadInspector(): Promise<void> {
  if (!props.open || loading.value || store.chatUnavailable) return;
  const id = ++request;
  const sessionId = currentSessionId.value;
  const characterId = currentCharacterId.value;
  const current = () => id === request && props.open && characterId === currentCharacterId.value &&
    sessionId === currentSessionId.value && !store.chatUnavailable;
  loading.value = true;
  counting.value = false;
  errorMsg.value = '';
  warnings.value = [];
  compatDiag.value = null;
  presetName.value = '';
  blocks.value = [];
  void loadCompatDiag(id);
  try {
    let loadedSt = false;
    try {
      const cfg = await api.getPromptInject(characterId);
      if (!current()) return;
      if (cfg.mode === 'st_preset' && cfg.st_preset) {
        const preview = await api.previewPresetMessages({ sessionId, characterId });
        if (!current()) return;
        sourceMode.value = 'st_preset';
        presetName.value = preview.preset_name || '未命名预设';
        blocks.value = (preview.messages ?? []).map((m) => ({
          index: m.index,
          role: m.role || 'system',
          sourceId: m.source_id || `msg-${m.index}`,
          sourceName: m.source_name || m.source_id || m.kind || `消息 #${m.index + 1}`,
          kind: m.kind || '',
          depth: m.depth,
          content: m.content ?? '',
        }));
        loadedSt = true;
      }
    } catch {
      /* 回退常规层预览 */
    }

    if (!loadedSt) {
      if (!current()) return;
      const preview = await api.getPromptPreview(sessionId ?? undefined, characterId ?? undefined);
      if (!current()) return;
      sourceMode.value = 'layers';
      warnings.value = (preview.warnings ?? []).map((w) => String(w));
      blocks.value = (preview.layers ?? []).map((l, idx) => {
        const label = l.source || `Layer ${l.layer}`;
        return {
          index: idx,
          role: l.role || 'system',
          sourceId: l.source || `layer-${l.layer}-${l.order}`,
          sourceName: label,
          kind: label,
          content: l.content ?? '',
        };
      });
    }

    // 异步懒加载逐块 Token 估算
    counting.value = true;
    const tokenList = await Promise.all(
      blocks.value.map(async (b) => {
        try {
          return await api.countTokens([{ role: b.role, content: b.content }]);
        } catch {
          return undefined;
        }
      }),
    );
    if (current()) blocks.value = blocks.value.map((b, i) => ({ ...b, tokens: tokenList[i] }));
  } catch (e: unknown) {
    if (current()) errorMsg.value = `读取请求预览失败：${e instanceof Error ? e.message : String(e)}`;
  } finally {
    if (id === request) {
      loading.value = false;
      counting.value = false;
    }
  }
}

async function copyJson(): Promise<void> {
  try {
    await navigator.clipboard.writeText(redactedJsonText.value);
    showToast('已复制脱敏请求快照（不含 API Key）', 'success');
  } catch {
    showToast('复制失败，请手动选中文本框复制', 'error');
  }
}

watch(
  [() => props.open, currentCharacterId, currentSessionId, () => store.chatRevision, () => store.chatUnavailable],
  ([open, , , , unavailable]) => {
    request++;
    loading.value = false;
    counting.value = false;
    compatDiag.value = null;
    blocks.value = [];
    if (!open) return;
    activeTab.value = 'tree';
    if (unavailable) {
      errorMsg.value = '会话尚未加载，恢复后会自动刷新预览。';
      return;
    }
    void loadInspector();
  },
  { immediate: true },
);

const reading = useReaderMode();
</script>

<template>
  <div
    v-if="props.open"
    ref="modalMask"
    class="sv-modal-mask"
    role="dialog"
    aria-modal="true"
    aria-label="请求透视镜"
    @click.self="close"
  >
    <div class="sv-modal pi-modal">
      <ToolWindowHead v-if="reading" title="请求预览" icon="scan-eye" @close="close" />
      <div class="sv-modal-head">
        <div>
          <h3 v-if="!reading" class="sv-modal-title">请求透视镜（Prompt Inspector）</h3>
          <p class="pi-sub">
            只读预览当前草稿的拼接顺序、世界书命中与 Token 分布。刷新不会发送消息。已发送的调用请看「问题排查」里的「调用记录」。
          </p>
        </div>
        <div class="pi-head-actions">
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            @click="copyCompatDiag"
          >
            复制精简诊断包
          </button>
          <button
            type="button"
            class="sv-btn ghost sv-btn-sm"
            :disabled="loading || store.chatUnavailable"
            @click="loadInspector"
          >
            {{ loading ? '刷新中…' : '刷新预览' }}
          </button>
          <button v-if="!reading" type="button" class="sv-icon-btn" aria-label="关闭请求透视镜" @click="close">✕</button>
        </div>
      </div>

      <!-- 概览数字条 -->
      <div class="pi-summary-bar">
        <span class="pi-chip">
          {{ sourceMode === 'st_preset' ? '预设' : '模式' }}：<strong>{{ sourceMode === 'st_preset' ? presetName : '分层提示词' }}</strong>
        </span>
        <span class="pi-chip">消息块：<strong>{{ summary.totalBlocks }}</strong></span>
        <span class="pi-chip">
          估算 Token：<strong>{{ counting ? '计算中…' : summary.totalTokens.toLocaleString() }}</strong>
        </span>
        <span class="pi-chip">世界书命中：<strong>{{ summary.worldbookHits.length }}</strong></span>
        <span class="pi-chip">总字符：<strong>{{ summary.totalChars.toLocaleString() }}</strong></span>
      </div>

      <!-- 分签切换 -->
      <div class="pi-tabs" role="tablist">
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': activeTab === 'tree' }"
          role="tab"
          :aria-selected="activeTab === 'tree'"
          @click="activeTab = 'tree'"
        >
          消息拼接树 ({{ summary.totalBlocks }})
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': activeTab === 'diag' }"
          role="tab"
          :aria-selected="activeTab === 'diag'"
          @click="activeTab = 'diag'"
        >
          世界书与诊断 ({{ summary.worldbookHits.length }})
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          :class="{ 'sv-btn-on': activeTab === 'json' }"
          role="tab"
          :aria-selected="activeTab === 'json'"
          @click="activeTab = 'json'"
        >
          脱敏 JSON 快照
        </button>
      </div>

      <div v-if="errorMsg" class="pi-err">{{ errorMsg }}</div>

      <div v-else-if="loading && blocks.length === 0" class="pi-empty">
        正在装配当前会话的真实请求预览…
      </div>

      <!-- Tab 1: 消息树 -->
      <div v-else-if="activeTab === 'tree'" class="pi-body">
        <div class="pi-toolbar">
          <input
            v-model="searchQuery"
            type="search"
            class="sv-input pi-search"
            placeholder="按来源或正文关键词筛选…"
          />
          <select v-model="roleFilter" class="sv-select pi-role-sel" aria-label="按角色筛选">
            <option value="all">全部角色</option>
            <option value="system">system</option>
            <option value="user">user</option>
            <option value="assistant">assistant</option>
          </select>
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="expandAll(true)">全部展开</button>
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="expandAll(false)">全部折叠</button>
        </div>

        <div v-if="filteredBlocks.length === 0" class="pi-empty">无匹配消息块</div>
        <div v-else class="pi-list">
          <article
            v-for="b in filteredBlocks"
            :key="`${b.index}-${b.sourceId}`"
            class="pi-block"
            :class="{ 'is-wb': isWorldbookBlock(b) }"
          >
            <button type="button" class="pi-block-head" @click="toggleBlock(b.index)">
              <span class="pi-idx">#{{ b.index + 1 }}</span>
              <span class="pi-role" :class="`role-${b.role}`">{{ b.role }}</span>
              <span class="pi-src">{{ b.sourceName || b.kind }}</span>
              <span v-if="b.depth !== undefined && b.depth !== null" class="pi-meta">@D{{ b.depth }}</span>
              <span class="pi-spacer" />
              <span class="pi-meta sv-tnum">
                {{ typeof b.tokens === 'number' ? `${b.tokens} tok` : `${b.content.length} 字` }}
              </span>
              <span class="pi-caret">{{ expandedIdx[b.index] ? '▾' : '▸' }}</span>
            </button>
            <pre v-if="expandedIdx[b.index]" class="pi-block-content">{{ b.content || '（空内容）' }}</pre>
            <div v-else class="pi-block-preview" @click="toggleBlock(b.index)">
              {{ b.content.slice(0, 140) }}{{ b.content.length > 140 ? '…' : '' }}
            </div>
          </article>
        </div>
      </div>

      <!-- Tab 2: 世界书与诊断 -->
      <div v-else-if="activeTab === 'diag'" class="pi-body">
        <div class="pi-diag-sec">
          <h4>角色分布</h4>
          <div class="pi-summary-bar">
            <span v-for="(count, role) in summary.byRole" :key="role" class="pi-chip">
              {{ role }}：<strong>{{ count }}</strong> 块
            </span>
          </div>
        </div>

        <div class="pi-diag-sec">
          <h4>本次命中的世界书 / 注入条目（{{ summary.worldbookHits.length }}）</h4>
          <p v-if="summary.worldbookHits.length === 0" class="pi-muted">
            当前装配结果中未检测到独立标注的世界书命中块（若世界书被合并在系统块内，可在「消息拼接树」搜索关键词查看）。
          </p>
          <ul v-else class="pi-wb-list">
            <li v-for="wb in summary.worldbookHits" :key="wb.index">
              <strong>#{{ wb.index + 1 }} {{ wb.sourceName }}</strong>
              <span class="pi-meta">（{{ wb.role }} · {{ typeof wb.tokens === 'number' ? `${wb.tokens} tok` : `${wb.content.length} 字` }}）</span>
            </li>
          </ul>
        </div>

        <div v-if="compatDiag" class="pi-diag-sec">
          <div class="pi-toolbar">
            <h4 style="margin: 0">深度兼容诊断（世界书 / EJS / MVU / 沙箱）</h4>
            <button type="button" class="sv-btn primary sv-btn-sm" @click="copyCompatDiag">复制精简诊断包 (~3KB)</button>
          </div>
          <div class="pi-summary-bar" style="margin-top: 6px">
            <span class="pi-chip">
              有效递归深度：<strong>{{ compatWb?.effective_recursion_depth ?? 0 }}</strong>
            </span>
            <span class="pi-chip">
              当前世界书总字：<strong>{{ Number((compatWb?.effective_buckets as Record<string, unknown> | undefined)?.total_chars ?? 0).toLocaleString() }}</strong>
            </span>
            <span class="pi-chip">
              旧递归=3总字：<strong>{{ Number((compatWb?.legacy_rec3_buckets as Record<string, unknown> | undefined)?.total_chars ?? 0).toLocaleString() }}</strong>
            </span>
            <span class="pi-chip">
              MVU协议自动补齐：<strong>{{ compatMvu?.auto_injected_st_protocol ? '已补挂 @D0' : (compatMvu?.worldbook_mentions_update_variable ? '卡自带' : '无变量树') }}</strong>
            </span>
            <span v-if="Array.isArray(compatWb?.render_templates) && (compatWb?.render_templates as unknown[]).length > 0" class="pi-chip">
              展示层 [RENDER] 模板：<strong>{{ (compatWb?.render_templates as unknown[]).length }} 条（已排除出模型提示词）</strong>
            </span>
          </div>
          <div v-if="compatEjsErrors.length > 0" style="margin-top: 8px">
            <p class="pi-muted"><strong>EJS 报错条目（{{ compatEjsErrors.length }}）：</strong></p>
            <ul class="pi-warn-list">
              <li v-for="(err, idx) in compatEjsErrors" :key="idx">
                <strong>{{ err.comment || `#${err.id}` }}</strong>（原文 {{ err.raw_chars }} 字{{ err.fell_back_to_raw ? '，已回退原文' : '' }}）：{{ (err.errors as string[])?.[0] }}
              </li>
            </ul>
          </div>
          <div v-if="compatTopEntries.length > 0" style="margin-top: 8px">
            <p class="pi-muted"><strong>最占上下文的世界书激活条目（Top {{ compatTopEntries.length }}）：</strong></p>
            <ul class="pi-wb-list">
              <li v-for="e in compatTopEntries" :key="`${e.source}-${e.id}-${e.comment}`">
                <strong>{{ e.comment || `#${e.id}` }}</strong>
                <span class="pi-meta">
                  （{{ e.activation }} · {{ e.source === 'standalone' ? '独立书' : '角色书' }} · pos={{ e.position }} · {{ Number(e.rendered_chars ?? 0).toLocaleString() }} 字{{ e.has_ejs ? ' · EJS' : '' }}）
                </span>
              </li>
            </ul>
          </div>
          <div v-if="compatTelemetry.length > 0" style="margin-top: 8px">
            <p class="pi-muted"><strong>近期沙箱界面异常 / RPC 遥测（{{ compatTelemetry.length }}）：</strong></p>
            <ul class="pi-warn-list">
              <li v-for="(ev, idx) in compatTelemetry" :key="idx">
                [{{ ev.kind }}] {{ ev.method ? `${ev.method}: ` : '' }}{{ ev.message }}
              </li>
            </ul>
          </div>
        </div>

        <div v-if="warnings.length > 0" class="pi-diag-sec">
          <h4>提示词健康告警</h4>
          <ul class="pi-warn-list">
            <li v-for="(w, i) in warnings" :key="i">{{ w }}</li>
          </ul>
        </div>
      </div>

      <!-- Tab 3: 脱敏 JSON -->
      <div v-else class="pi-body">
        <div class="pi-toolbar">
          <span class="pi-muted">已自动剔除所有 API Key / Bearer Token 凭据字段，可安全发到群里或 Issue 排障。</span>
          <button type="button" class="sv-btn primary sv-btn-sm" @click="copyJson">一键复制脱敏 JSON</button>
        </div>
        <pre class="pi-json-box">{{ redactedJsonText }}</pre>
      </div>
    </div>
  </div>
</template>

<style scoped>
.pi-modal {
  width: min(860px, 94vw);
  max-height: 86vh;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.pi-sub {
  margin: 2px 0 0;
  font-size: 12px;
  color: var(--sv-ink-muted, var(--sv-muted));
}
.pi-head-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.pi-summary-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.pi-chip {
  font-size: 12px;
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--sv-line);
  background: var(--sv-surface-2, var(--sv-surface));
}
.pi-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.pi-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.pi-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.pi-search {
  flex: 1;
  min-width: 160px;
}
.pi-role-sel {
  width: 120px;
}
.pi-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.pi-block {
  border: 1px solid var(--sv-line);
  border-radius: 10px;
  background: var(--sv-surface);
  overflow: hidden;
}
.pi-block.is-wb {
  border-color: var(--sv-accent);
}
.pi-block-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 11px;
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
  text-align: left;
  font-size: 12.5px;
}
.pi-idx {
  font-family: var(--sv-font-mono, monospace);
  opacity: 0.72;
}
.pi-role {
  font-family: var(--sv-font-mono, monospace);
  font-size: 11px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 5px;
  border: 1px solid var(--sv-line);
}
.pi-role.role-system {
  color: var(--sv-accent);
}
.pi-src {
  font-weight: 700;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pi-spacer {
  flex: 1;
}
.pi-meta {
  font-size: 11.5px;
  color: var(--sv-ink-muted, var(--sv-muted));
  flex-shrink: 0;
}
.pi-caret {
  opacity: 0.7;
}
.pi-block-preview {
  padding: 0 11px 8px;
  font-size: 12px;
  color: var(--sv-ink-muted, var(--sv-muted));
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pi-block-content,
.pi-json-box {
  margin: 0;
  padding: 10px 12px;
  font-family: var(--sv-font-mono, monospace);
  font-size: 12px;
  line-height: 1.55;
  white-space: pre-wrap;
  word-break: break-word;
  border-top: 1px solid var(--sv-line);
  background: var(--sv-surface-well, rgba(0, 0, 0, 0.06));
  max-height: 360px;
  overflow: auto;
}
.pi-json-box {
  max-height: 460px;
  border-radius: 10px;
  border: 1px solid var(--sv-line);
}
.pi-diag-sec h4 {
  margin: 0 0 6px;
  font-size: 13px;
}
.pi-wb-list,
.pi-warn-list {
  margin: 0;
  padding-left: 18px;
  font-size: 12.5px;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.pi-empty,
.pi-muted {
  font-size: 12.5px;
  color: var(--sv-ink-muted, var(--sv-muted));
  padding: 8px 2px;
}
.pi-err {
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--sv-danger, #c44);
  color: var(--sv-danger, #c44);
  font-size: 12.5px;
}
</style>
