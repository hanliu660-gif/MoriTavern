<script setup lang="ts">
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 优化面板(阶段六 6d):提示词检查 + 一键推荐设置 + 上下文健康度。
//  - 提示词检查:复用 useTavernPromptPreview 的 promptPreview/previewLoading/loadPromptPreview,
//    layers 渲染模板搬自 SettingsModal.vue:388-396;每层内容调 countTokens 显示 token 估算
//    (懒加载:预览加载后逐层计数;失败静默不阻塞展示)。
//  - 一键推荐设置:静态常量 RECOMMENDED_SETTINGS,仅勾选项经 store.queueSettingsSave 串行套用。
//  - 上下文健康度:缓存命中率(computeHitRate 与顶栏共用)+ 最近一次请求 token 用量。
import { ref, computed, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import * as api from '../api';
import { useTavernPromptPreview } from '../composables/useTavernPromptPreview';
import { useDialogFocus } from '../composables/useDialogFocus';
import { promptWarningText } from '../utils/promptWarnings';
import {
  computeHitRate,
  computeCompactionNeed,
  buildSmartRecommendations,
  type SmartRecommendationItem,
} from '../contextStats';
import CacheHealthPanel from './CacheHealthPanel.vue';
import MemoryPanel from './MemoryPanel.vue';
import CompactionPanel from './CompactionPanel.vue';

defineProps<{ reader?: boolean }>();
const store = useAppStore();
const { lastUsage } = storeToRefs(store);
// 记忆库按当前角色/会话拉取(store 字段:currentCharacterId / currentSessionId)
const { currentCharacterId, currentSessionId } = storeToRefs(store);
const { promptPreview, previewLoading, previewError, loadPromptPreview } = useTavernPromptPreview();

/** 每层 token 估算(懒加载:预览就绪后逐层计数;失败保持 undefined 静默) */
const layerTokens = ref<Array<number | undefined>>([]);
const tokenCounting = ref(false);
/** ST 原生预设真实装配预览（角色扮演 + ST 预设模式下优先展示，避免旧版 6 层预览与真实下发顺序不符） */
const stPreview = ref<api.PresetPreviewResponse | null>(null);
const stPreviewLoading = ref(false);
const stPreviewError = ref('');

let previewRevision = 0;
async function refreshPreview(): Promise<void> {
  const ticket = ++previewRevision;
  const characterId = currentCharacterId.value;
  const sessionId = currentSessionId.value;
  const current = () => ticket === previewRevision && currentCharacterId.value === characterId && currentSessionId.value === sessionId;
  stPreview.value = null;
  promptPreview.value = null;
  stPreviewError.value = '';
  previewError.value = '';
  layerTokens.value = [];
  stPreviewLoading.value = true;
  tokenCounting.value = false;
  try {
    const cfg = await api.getPromptInject(characterId);
    if (!current()) return;
    let rows: Array<{role:string;content:string}>;
    if (cfg.mode === 'st_preset' && cfg.st_preset) {
      const preview = await api.previewPresetMessages({ sessionId, characterId });
      if (!current()) return;
      stPreview.value = preview;
      rows = preview.messages;
    } else {
      await loadPromptPreview();
      if (!current()) return;
      const latest = promptPreview.value as api.PromptPreview | null;
      if (!latest) return;
      rows = latest.layers;
    }
    tokenCounting.value = true;
    const counts = await Promise.all(rows.map(async ({role, content}) => {
      try {return await api.countTokens([{role, content}]);}
      catch {return undefined;}
    }));
    if (current()) layerTokens.value = counts;
  } catch (error) {
    if (current()) stPreviewError.value = '加载预览失败，请检查连接并重试。' + (error instanceof Error ? error.message : '');
  } finally {
    if (current()) {
      stPreviewLoading.value = false;
      tokenCounting.value = false;
    }
  }
}

watch([currentCharacterId, currentSessionId], () => {
  if (promptPreview.value || stPreview.value || stPreviewLoading.value) void refreshPreview();
}, {flush: 'sync'});

const cacheGuardEnabled = ref(true);
const checked = ref<Record<string, boolean>>({});
const applying = ref(false);
const applyMsg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const smartItems = computed<SmartRecommendationItem[]>(() =>
  buildSmartRecommendations({
    cacheGuardEnabled: cacheGuardEnabled.value,
    mvuVarsPosition: store.mvuVarsPosition,
    maxContextTokens: store.maxContextTokens,
  }),
);
const pendingSmartItems = computed(() => smartItems.value.filter((s) => !s.alreadyOptimal));
const selectedItems = computed<SmartRecommendationItem[]>(() =>
  pendingSmartItems.value.filter((s) => checked.value[s.id]),
);

async function applyRecommended(): Promise<void> {
  if (applying.value) return;
  const selected = selectedItems.value;
  if (selected.length === 0) {
    applyMsg.value = { kind: 'ok', text: '未勾选任何待优化项' };
    return;
  }
  applying.value = true;
  applyMsg.value = null;
  try {
    const patch: Record<string, unknown> = {};
    let enableGuard = false;
    for (const item of selected) {
      if (item.id === 'cache_guard') enableGuard = true;
      else if (item.settingKey) patch[item.settingKey] = item.value;
    }
    if (enableGuard) {
      const saved = await api.saveCacheGuardConfig({
        enabled: true,
        route_triggered_wb_to_tail: true,
        depth_regex_bucket_stride: 12,
        hoist_static_post_rules: true,
        stabilize_at_depth: true,
      });
      cacheGuardEnabled.value = saved.enabled;
    }
    if (Object.keys(patch).length > 0) {
      await store.queueSettingsSave(patch as api.RuntimeSettingsPatch);
    }
    for (const item of selected) checked.value[item.id] = false;
    applyMsg.value = { kind: 'ok', text: `已应用 ${selected.length} 项优化建议` };
    setTimeout(() => (applyMsg.value = null), 3000);
  } catch (e) {
    applyMsg.value = { kind: 'err', text: `应用失败：${(e as Error).message}` };
  } finally {
    applying.value = false;
  }
}

// ===== 上下文健康度（内存 lastUsage 优先；重启软件为空时自动兜底读取最近一轮入库记录） =====
const dbFallbackUsage = ref<api.TokenUsage | null>(null);
watch([currentCharacterId, currentSessionId], () => { dbFallbackUsage.value = null; }, { flush: 'sync' });
function onCacheLoaded(diag: api.CacheDiagnostics): void {
  if (diag.cache_guard) {
    cacheGuardEnabled.value = diag.cache_guard.enabled;
  }
  // 未选择会话时缓存窗口覆盖全部请求，不能借用它显示“本会话上次请求”。
  const sid = currentSessionId.value;
  if (!sid || diag.session_id !== sid) return;
  const latest = diag.entries.at(-1);
  if (!latest || latest.session_id !== sid) {
    dbFallbackUsage.value = null;
    return;
  }
  dbFallbackUsage.value = {
    prompt_tokens: latest.prompt_tokens,
    completion_tokens: latest.completion_tokens,
    total_tokens: latest.prompt_tokens + latest.completion_tokens,
    context_tokens: store.contextTokens || latest.prompt_tokens,
    prompt_cache_hit_tokens: latest.hit,
    prompt_cache_miss_tokens: latest.miss,
  };
}
const effectiveUsage = computed<api.TokenUsage | null>(() => lastUsage.value ?? dbFallbackUsage.value);
const hitRate = computed<number | null>(() => computeHitRate(effectiveUsage.value));
const usageRows = computed(() => {
  const u = effectiveUsage.value;
  if (!u) return [];
  return [
    { label: 'prompt token', value: u.prompt_tokens.toLocaleString() },
    { label: 'completion token', value: u.completion_tokens.toLocaleString() },
    { label: 'total token', value: u.total_tokens.toLocaleString() },
    { label: 'context token', value: u.context_tokens.toLocaleString() },
  ];
});

// ===== 上下文压缩(阶段借鉴 harness) =====
const compactionNeed = computed(() =>
  computeCompactionNeed(store.contextTokens, store.maxContextTokens, store.compactionThreshold),
);

const modalMask = ref<HTMLElement | null>(null);
const close = (): void => {
  store.optimizeOpen = false;
};
useDialogFocus(modalMask, close);
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal wb-modal" :class="{ readerUsage: reader }" role="dialog" aria-modal="true" :aria-label="reader ? '上下文与缓存' : '优化面板'">
      <!-- 头部 -->
      <ToolWindowHead :title="reader ? '上下文与缓存' : '优化面板'" icon="gauge" @close="close" />

      <div class="sv-modal-body">
        <!-- 提示词检查 -->
        <div v-if="!reader" class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme blue" /> 提示词检查</div>
          <p class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.8">
            启用酒馆预设后可查看消息顺序，核对角色资料、世界书和聊天记录的位置。
          </p>
          <button class="sv-btn ghost sv-btn-sm" :disabled="previewLoading || stPreviewLoading || tokenCounting" @click="refreshPreview">
            {{ previewLoading || stPreviewLoading ? '加载中…' : tokenCounting ? '估算中…' : '刷新最终提示词预览' }}
          </button>
          <div v-if="stPreviewError || previewError" class="sv-feedback err" style="margin-top: var(--space-1-5)">{{ stPreviewError || previewError }}</div>
          <div v-if="stPreview" class="sv-stack" style="margin-top: var(--space-2-5)">
            <div class="sv-feedback info">
              预设「{{ stPreview.preset_name }}」真实装配顺序，共 {{ stPreview.count }} 条消息（不含 API Key）。
            </div>
            <div v-for="(m, i) in stPreview.messages" :key="`st-${m.index}-${m.source_id}`" class="sv-data-row">
              <div class="info">
                <div class="flex flex-wrap items-center gap-2">
                  <b style="font-size: 12px">#{{ i }} · {{ m.role }} · {{ m.source_name || m.source_id }}</b>
                  <span class="sv-tag">{{ m.kind }}</span>
                  <span class="sv-script-meta" style="font-size: 11px">
                    {{ layerTokens[i] !== undefined ? `≈ ${layerTokens[i]} token` : '' }}
                  </span>
                </div>
                <pre class="sv-code" style="white-space: pre-wrap; max-height: 180px; overflow: auto">{{ m.content }}</pre>
              </div>
            </div>
          </div>
          <div v-else-if="promptPreview" class="sv-stack" style="margin-top: var(--space-2-5)">
            <!-- 结构化告警(WB-E):与 AgentSettingsSection 共用 utils/promptWarnings 文案出处 -->
            <div v-for="code in promptPreview.warnings" :key="code" class="sv-feedback info">
              {{ promptWarningText(code) }}
            </div>
            <div v-for="(layer, i) in promptPreview.layers" :key="`${layer.order}-${layer.source}`" class="sv-data-row">
              <div class="info">
                <div class="flex items-center gap-2">
                  <b style="font-size: 12px">#{{ layer.order }} · L{{ layer.layer }} · {{ layer.role }} · {{ layer.source }}</b>
                  <span class="sv-script-meta" style="font-size: 11px">
                    {{ layerTokens[i] !== undefined ? `≈ ${layerTokens[i]} token` : '' }}
                  </span>
                </div>
                <pre class="sv-code" style="white-space: pre-wrap; max-height: 180px; overflow: auto">{{ layer.content }}</pre>
              </div>
            </div>
            <p class="sv-note">{{ promptPreview.note }}</p>
          </div>
        </div>

        <!-- 智能上下文体检（按当前模式动态检测，不再展示过时 64K 或跨模式无关项） -->
        <div v-if="!reader" class="sv-field">
          <div class="sv-field-label">
            <span class="sv-supreme yellow" />
            上下文体检
          </div>
          <p class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.8">
            {{
              pendingSmartItems.length === 0
                ? '当前模式全部关键缓存与上下文项均已达标，无需调整。'
                : '以下按当前配置实时检出可优化项，勾选后一键生效（不会缩减你已设的大上下文窗口）：'
            }}
          </p>
          <div class="sv-stack" style="gap: var(--space-1-5)">
            <label
              v-for="s in smartItems"
              :key="s.id"
              class="sv-data-row"
              style="display: flex; gap: var(--space-2); align-items: flex-start; justify-content: flex-start"
              :style="{ cursor: s.alreadyOptimal ? 'default' : 'pointer', opacity: s.alreadyOptimal ? 0.72 : 1 }"
            >
              <input
                v-if="!s.alreadyOptimal"
                v-model="checked[s.id]"
                type="checkbox"
                style="margin-top: 3px; flex-shrink: 0"
              />
              <span v-else class="sv-tag sv-tag-on" style="flex-shrink: 0">✓ 已优化</span>
              <div style="flex: 1; min-width: 0">
                <div style="display: flex; align-items: center; gap: var(--space-2); flex-wrap: wrap">
                  <b style="font-size: 12px">{{ s.label }}</b>
                  <span class="sv-script-meta" style="font-size: 11px">{{ s.currentHint }}</span>
                </div>
                <p class="sv-note" style="margin: 2px 0 0">{{ s.desc }}</p>
              </div>
            </label>
          </div>
          <div v-if="pendingSmartItems.length > 0" class="sv-wb-edit-foot">
            <button class="sv-btn primary sv-btn-sm" :disabled="applying || selectedItems.length === 0" @click="applyRecommended">
              {{ applying ? '应用中…' : `一键优化（${selectedItems.length} 项）` }}
            </button>
          </div>
          <div v-if="applyMsg" class="sv-feedback" :class="applyMsg.kind" style="margin-top: var(--space-1-5)">{{ applyMsg.text }}</div>
        </div>

        <div v-if="reader" class="readerUsageSummary">
          <strong>当前上下文</strong>
          <span v-if="store.maxContextTokens > 0 && store.contextTokens > 0">
            {{ store.contextTokens.toLocaleString() }} / {{ store.maxContextTokens.toLocaleString() }} token
          </span>
          <span v-else>暂无用量记录</span>
          <progress
v-if="store.maxContextTokens > 0 && store.contextTokens > 0"
            aria-label="上下文用量" :value="store.contextTokens" :max="store.maxContextTokens" />
          <p v-if="effectiveUsage" class="sv-note">
            上次请求 · 输入 {{ effectiveUsage.prompt_tokens.toLocaleString() }}，输出 {{ effectiveUsage.completion_tokens.toLocaleString() }} token
          </p>
        </div>
        <!-- 上下文健康度 -->
        <div v-else class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme green" /> 上下文健康度</div>
          <p class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.8">
            缓存命中率 = 缓存命中 token ÷ prompt token(DeepSeek 等提供商);无缓存字段时不显示。
          </p>
          <div class="sv-stack" style="gap: var(--space-1-5)">
            <div class="sv-data-row" style="display: flex; gap: var(--space-3); align-items: center">
              <b style="font-size: 12px; width: 120px">缓存命中率</b>
              <span v-if="hitRate !== null" class="sv-tag">{{ hitRate }}%</span>
              <span v-else class="sv-script-meta" style="font-size: 11px">
                {{ effectiveUsage ? '当前通道未上报缓存字段' : '暂无数据' }}
              </span>
            </div>
            <div v-for="r in usageRows" :key="r.label" class="sv-data-row" style="display: flex; gap: var(--space-3); align-items: center">
              <b style="font-size: 12px; width: 120px">{{ r.label }}</b>
              <span class="sv-script-meta" style="font-size: 12px">{{ r.value }}</span>
            </div>
            <div v-if="usageRows.length === 0" class="sv-empty" style="padding: var(--space-3-5) 0 var(--space-1)">
              <div class="sv-empty-geo mb8">
                <span class="sq black" />
                <span class="sq pink" />
                <span class="sq deep" />
                <i class="diag" />
              </div>
              <p style="font-size: 12px">暂无用量数据</p>
              <p style="font-size: 11px">最近一次请求的 token 用量将在发送消息后显示</p>
            </div>
          </div>
        </div>

        <!-- 缓存健康(近 N 轮加权命中率 / 费用估算 / 四级水位,数据来自 /api/diagnostics/cache) -->
        <CacheHealthPanel :reader="reader" :session-id="currentSessionId ?? undefined" @loaded="onCacheLoaded" />

        <!-- 记忆库(当前角色跨会话记忆:蒸馏 / 补录 / 注入开关,数据来自 /api/memory) -->
        <MemoryPanel v-if="!reader" :character-id="currentCharacterId" :session-id="currentSessionId" />

        <!-- 上下文压缩（可视可编辑摘要 + 副 API + 大总结归档） -->
        <div v-if="!reader" class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme purple" /> 上下文压缩</div>
          <p class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.8">
            当前上下文占比
            <b v-if="compactionNeed.ratio !== null" class="sv-tag">{{ Math.round(compactionNeed.ratio * 100) }}%</b>
            <span v-else>暂无数据</span>
            （模式 {{ store.compactionMode }}，阈值 {{ Math.round(store.compactionThreshold * 100) }}%）。
          </p>
          <CompactionPanel :session-id="currentSessionId" />
        </div>
      </div>

      <div v-if="!reader" class="sv-modal-foot">
        <button class="sv-btn primary" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.readerUsageSummary { display:flex; flex-wrap:wrap; align-items:baseline; justify-content:space-between; gap:10px; margin:4px 0 18px; font-size:14px }
.readerUsageSummary progress { width:100%; height:8px; accent-color:var(--sv-pink-deep) }
.readerUsageSummary p { margin:0 }
.readerUsage .sv-modal-body { overflow-wrap:anywhere }
</style>
