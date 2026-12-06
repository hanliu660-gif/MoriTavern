<script setup lang="ts">
// 优化面板(阶段六 6d):提示词检查 + 一键推荐设置 + 上下文健康度。
//  - 提示词检查:复用 useAgentPromptEditor 的 promptPreview/previewLoading/loadPromptPreview,
//    layers 渲染模板搬自 SettingsModal.vue:388-396;每层内容调 countTokens 显示 token 估算
//    (懒加载:预览加载后逐层计数;失败静默不阻塞展示)。
//  - 一键推荐设置:静态常量 RECOMMENDED_SETTINGS,仅勾选项经 store.queueSettingsSave 串行套用。
//  - 上下文健康度:缓存命中率(computeHitRate 与顶栏共用)+ 最近一次请求 token 用量。
import { ref, computed, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import * as api from '../api';
import { useAgentPromptEditor } from '../composables/useAgentPromptEditor';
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

const store = useAppStore();
const { lastUsage } = storeToRefs(store);
// 记忆库按当前角色/会话拉取(store 字段:currentCharacterId / currentSessionId)
const { currentCharacterId, currentSessionId, appMode } = storeToRefs(store);
const { promptPreview, previewLoading, previewError, loadPromptPreview } = useAgentPromptEditor();

/** 每层 token 估算(懒加载:预览就绪后逐层计数;失败保持 undefined 静默) */
const layerTokens = ref<Array<number | undefined>>([]);
const tokenCounting = ref(false);
/** ST 原生预设真实装配预览（角色扮演 + ST 预设模式下优先展示，避免旧版 6 层预览与真实下发顺序不符） */
const stPreview = ref<api.PresetPreviewResponse | null>(null);
const stPreviewLoading = ref(false);
const stPreviewError = ref('');

async function refreshPreview(): Promise<void> {
  stPreview.value = null;
  stPreviewError.value = '';
  layerTokens.value = [];
  if (appMode.value !== 'task') {
    try {
      const cfg = await api.getPromptInject();
      if (cfg.mode === 'st_preset' && cfg.st_preset) {
        stPreviewLoading.value = true;
        try {
          stPreview.value = await api.previewPresetMessages({
            sessionId: currentSessionId.value,
            characterId: currentCharacterId.value,
          });
          tokenCounting.value = true;
          layerTokens.value = await Promise.all(
            stPreview.value.messages.map(async (m) => {
              try {
                return await api.countTokens([{ role: m.role, content: m.content }]);
              } catch {
                return undefined;
              }
            }),
          );
        } catch (err) {
          stPreviewError.value = `加载 ST 预设预览失败：${(err as Error).message}`;
        } finally {
          stPreviewLoading.value = false;
          tokenCounting.value = false;
        }
        return;
      }
    } catch {
      /* 回退旧版 6 层预览 */
    }
  }
  await loadPromptPreview();
  if (!promptPreview.value) return;
  tokenCounting.value = true;
  try {
    layerTokens.value = await Promise.all(
      promptPreview.value.layers.map(async (l) => {
        try {
          return await api.countTokens([{ role: l.role, content: l.content }]);
        } catch {
          return undefined; // 失败静默,不阻塞整体展示
        }
      }),
    );
  } finally {
    tokenCounting.value = false;
  }
}

// 切模式后已加载过的预览必须重拉(RTSPLIT-2):本面板没有挂载时自动加载,
// 不重拉就会一直显示上一个模式的层与告警,而徽标早已换成新模式。
watch(appMode, () => {
  if (promptPreview.value || stPreview.value) void refreshPreview();
});

// ===== 按模式动态上下文体检 =====
const cacheGuardEnabled = ref(true);
const checked = ref<Record<string, boolean>>({});
const applying = ref(false);
const applyMsg = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

const smartItems = computed<SmartRecommendationItem[]>(() =>
  buildSmartRecommendations(appMode.value, {
    cacheGuardEnabled: cacheGuardEnabled.value,
    mvuVarsPosition: store.mvuVarsPosition,
    maxContextTokens: store.maxContextTokens,
    authorizationMode: store.authorizationMode,
    maxToolRounds: store.maxToolRounds,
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
function onCacheLoaded(diag: api.CacheDiagnostics): void {
  if (diag.cache_guard) {
    cacheGuardEnabled.value = diag.cache_guard.enabled;
  }
  const latest = diag.entries[diag.entries.length - 1];
  if (!latest) return;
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
    <div class="sv-modal wb-modal">
      <!-- 头部 -->
      <div class="sv-modal-head">
        <h2 class="flex items-center gap-2">
          <span class="sv-supreme pink" /> 优化面板
        </h2>
        <button class="sv-btn ghost sv-btn-square" @click="close">✕</button>
      </div>

      <div class="sv-modal-body">
        <!-- 提示词检查 -->
        <div class="sv-field">
          <div class="sv-field-label"><span class="sv-supreme blue" /> 提示词检查</div>
          <p class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.8">
            ST 原生预设模式下直接展示真实下发的 <code>messages[]</code> 装配顺序（含缓存护盾前置与 <code>@D</code> 稳态化结果）；非 ST 模式按 6 层结构展示。
          </p>
          <button class="sv-btn ghost sv-btn-sm" :disabled="previewLoading || stPreviewLoading || tokenCounting" @click="refreshPreview">
            {{ previewLoading || stPreviewLoading ? '加载中…' : tokenCounting ? '估算中…' : '刷新最终提示词预览' }}
          </button>
          <div v-if="stPreviewError || previewError" class="sv-feedback err" style="margin-top: var(--space-1-5)">{{ stPreviewError || previewError }}</div>
          <div v-if="stPreview" class="sv-stack" style="margin-top: var(--space-2-5)">
            <div class="sv-feedback info">
              ST 原生预设「{{ stPreview.preset_name }}」真实装配顺序，共 {{ stPreview.count }} 条消息（不含 API Key）。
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
        <div class="sv-field">
          <div class="sv-field-label">
            <span class="sv-supreme yellow" />
            {{ appMode === 'roleplay' ? '角色扮演 · 智能上下文体检' : '任务模式 · 智能上下文体检' }}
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

        <!-- 上下文健康度 -->
        <div class="sv-field">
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
        <CacheHealthPanel :session-id="currentSessionId ?? undefined" @loaded="onCacheLoaded" />

        <!-- 记忆库(当前角色跨会话记忆:蒸馏 / 补录 / 注入开关,数据来自 /api/memory) -->
        <MemoryPanel :character-id="currentCharacterId" :session-id="currentSessionId" />

        <!-- 上下文压缩（可视可编辑摘要 + 副 API + 大总结归档） -->
        <div class="sv-field">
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

      <div class="sv-modal-foot">
        <button class="sv-btn primary" @click="close">完成</button>
      </div>
    </div>
  </div>
</template>
