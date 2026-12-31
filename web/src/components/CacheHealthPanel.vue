<script setup lang="ts">
// 缓存健康分区(优化面板):近 N 轮 token 加权缓存命中率 + 趋势条形 + 费用/节省估算
// + 四级水位横条(soft/snip/compact/force)+ 可折叠明细表。
// 数据来自 GET /api/diagnostics/cache(api/diagnostics.ts);展示逻辑纯函数在 cacheHealth.ts。
// onServerPrefetch:服务端渲染测试通道(renderToString 会等待预取完成)。
import { computed, onBeforeUnmount, onMounted, onServerPrefetch, ref, watch } from 'vue';
import { useChatStore } from '../stores/chat';
import * as api from '../api';
import {
  WATERMARK_STEPS,
  entryHitRate,
  formatCny,
  formatEntryTime,
  formatHitRate,
  trendBars,
  watermarkGapText,
  watermarkLitCount,
} from './cacheHealth';

const props = defineProps<{ sessionId?: string; reader?: boolean }>();
const emit = defineEmits<{
  (e: 'loaded', payload: api.CacheDiagnostics): void;
}>();

/** 将大额累计 token 转为易读的中文单位（万 / 亿 / 万亿），避免窄卡片截断。 */
function formatCompactTokens(raw: number): string {
  if (!Number.isFinite(raw) || raw <= 0) return '0';
  const n = Math.floor(raw);
  if (n < 10_000) return n.toLocaleString();
  const wan = n / 10_000;
  const wanDecimals = wan < 100 ? 2 : 1;
  const wanRounded = Number(wan.toFixed(wanDecimals));
  if (wanRounded < 10_000) return `${wanRounded}万`;
  const yi = n / 100_000_000;
  const yiDecimals = yi < 100 ? 2 : 1;
  const yiRounded = Number(yi.toFixed(yiDecimals));
  if (yiRounded < 10_000) return `${yiRounded}亿`;
  const wanyi = n / 1_000_000_000_000;
  return `${Number(wanyi.toFixed(2))}万亿`;
}

const chat = props.reader ? useChatStore() : undefined;
const exact = ref({ session: false, global: false });
const totals = computed(() => {
  if (!chat) return [];
  const sessionActive = props.sessionId && props.sessionId === chat.currentSessionId;
  return [
    { key: 'session' as const, label: '本会话累计', count: chat.sessionTotalTokens, state: sessionActive ? chat.sessionTotalState : 'none' },
    { key: 'global' as const, label: '全局累计', count: chat.globalTotalTokens, state: chat.globalTotalState },
  ].map(({ key, label, count, state }) => {
    const enabled = state === 'ready' && count >= 10_000;
    const precise = enabled && exact.value[key];
    const amount = precise ? count.toLocaleString() : formatCompactTokens(count);
    const value = state === 'ready' ? amount : state === 'error' ? '读取失败'
      : state === 'none' ? '未选会话' : state === 'idle' ? '待刷新' : '读取中…';
    return { key, label, value, enabled, precise, title: enabled ? count.toLocaleString() + ' token，点击切换精确值' : undefined };
  });
});

/** 统计窗口(近 N 轮请求),切换后立即重新请求 */
const WINDOW_OPTIONS = [20, 50, 100] as const;
const windowSize = ref<number>(20);

const loading = ref(false);
const error = ref('');
const data = ref<api.CacheDiagnostics | null>(null);
const guardSaving = ref(false);
const guardFeedback = ref('');

let revision = 0;
async function load(): Promise<void> {
  const request = ++revision;
  const sessionId = props.sessionId;
  loading.value = true;
  error.value = '';
  void chat?.loadTokenTotals(sessionId);
  try {
    const result = await api.getCacheDiagnostics({ sessionId, window: windowSize.value });
    if (request !== revision) return;
    if ((result.session_id ?? undefined) !== sessionId) throw new Error('统计结果与所选会话不一致，请刷新');
    data.value = result;
    emit('loaded', result);
  } catch (e) {
    if (request === revision) error.value = '加载失败：' + (e as Error).message;
  } finally {
    if (request === revision) loading.value = false;
  }
}
watch(() => props.sessionId, () => {
  data.value = null;
  exact.value.session = false;
  guardFeedback.value = '';
  void load();
}, { flush: 'sync' });
onBeforeUnmount(() => { ++revision; });

async function updateGuard(patch: Partial<api.CacheGuardConfig>): Promise<void> {
  const cur = data.value?.cache_guard;
  if (!cur || guardSaving.value || loading.value) return;
  const next: api.CacheGuardConfig = { ...cur, ...patch };
  guardSaving.value = true;
  guardFeedback.value = '';
  try {
    const saved = await api.saveCacheGuardConfig(next);
    if (data.value) {
      data.value = { ...data.value, cache_guard: saved };
      emit('loaded', data.value);
    }
    guardFeedback.value = saved.enabled ? '缓存设置已保存，下轮对话生效' : '已关闭缓存优化';
  } catch (e) {
    guardFeedback.value = `保存失败：${(e as Error).message}`;
  } finally {
    guardSaving.value = false;
  }
}

const localStableText = computed(() => {
  const r = data.value?.prefix_diag?.local_stable_ratio;
  if (r === null || r === undefined) return '首轮建基线';
  return `${Math.round(r * 100)}%`;
});

onMounted(load);
onServerPrefetch(load);

const hitRateText = computed(() => formatHitRate(data.value?.totals.hit_rate ?? null));
const bars = computed(() => trendBars(data.value?.entries ?? []));
const litCount = computed(() => watermarkLitCount(data.value?.watermark.level ?? 'unknown'));
const gapText = computed(() => (data.value ? watermarkGapText(data.value.watermark) : ''));
/** 水位占比展示(unknown 时 ratio 为 null 不渲染) */
const ratioText = computed(() => {
  const wm = data.value?.watermark;
  if (!wm || wm.ratio === null) return '';
  return `${Math.round(wm.ratio * 100)}%`;
});
/** 明细行(时间正序,最近几条) */
const entryRows = computed(() =>
  (data.value?.entries ?? []).map((e) => ({
    time: formatEntryTime(e.created_at),
    hit: e.hit,
    miss: e.miss,
    rate: entryHitRate(e.hit, e.miss),
  })),
);
</script>

<template>
  <div class="sv-field" :class="{ readerCache: reader }">
    <details v-if="reader" class="usageTotals" open>
      <summary>累计用量 · Token</summary>
      <div class="usageGrid">
        <button
          v-for="row in totals" :key="row.key" type="button" :data-total="row.key" :title="row.title"
          :aria-pressed="row.enabled ? row.precise : undefined" :disabled="!row.enabled"
          @click="exact[row.key] = !exact[row.key]"
        >
          <span>{{ row.label }}</span><b>{{ row.value }}</b>
        </button>
      </div>
      <p v-if="totals.some(row => row.enabled)" class="sv-note">点按大额用量可切换精确值。</p>
    </details>
    <div class="sv-field-label"><span class="sv-supreme orange" /> {{ reader ? '缓存统计' : '缓存健康' }}</div>
    <p v-if="!reader" class="sv-note" style="margin: 0 0 var(--space-2); line-height: 1.8">
      近 N 轮请求的 token 加权缓存命中率、费用估算与上下文水位(DeepSeek 等提供商的
      prompt_cache 字段口径；命中率按 token 加权，非按请求条数)。
    </p>

    <!-- 窗口切换 + 刷新 -->
    <div style="display: flex; gap: var(--space-2); align-items: center; margin-bottom: var(--space-2)">
      <select
        v-model.number="windowSize" :disabled="loading || guardSaving" aria-label="统计范围"
        class="sv-select"
        style="width: auto"
        title="统计窗口:近 N 轮请求(切换后重新请求)"
        @change="load"
      >
        <option v-for="w in WINDOW_OPTIONS" :key="w" :value="w">近 {{ w }} 轮</option>
      </select>
      <button class="sv-btn ghost sv-btn-sm" :disabled="loading || guardSaving" @click="load">
        {{ loading ? '加载中…' : '刷新' }}
      </button>
    </div>

    <div v-if="error" class="sv-feedback err">{{ error }}</div>

    <div v-if="data" class="sv-stack" style="gap: var(--space-1-5)">
      <!-- 加权命中率与 token 汇总 -->
      <div class="sv-data-row" style="display: flex; gap: var(--space-3); align-items: center">
        <b style="font-size: 12px; width: 120px">加权命中率</b>
        <span v-if="data.totals.hit_rate !== null" class="sv-tag">{{ hitRateText }}</span>
        <span v-else class="sv-script-meta" style="font-size: 11px">
          {{ data.totals.total_prompt > 0 ? '当前通道未上报缓存字段' : hitRateText }}
        </span>
      </div>
      <div class="sv-data-row" style="display: flex; gap: var(--space-3); align-items: center">
        <b style="font-size: 12px; width: 120px">{{ reader ? '窗口用量' : '窗口 token' }}</b>
        <span
          v-if="data.totals.total_hit === 0 && data.totals.total_miss === 0 && data.totals.total_prompt > 0"
          class="sv-script-meta"
          style="font-size: 12px"
        >
          输入 {{ data.totals.total_prompt.toLocaleString() }} · 输出 {{ data.totals.total_completion.toLocaleString() }}（未返回缓存细分）
        </span>
        <span v-else class="sv-script-meta" style="font-size: 12px">
          命中 {{ data.totals.total_hit.toLocaleString() }} · 未命中 {{ data.totals.total_miss.toLocaleString() }} · 输出 {{ data.totals.total_completion.toLocaleString() }}
        </span>
      </div>

      <!-- 趋势条形图:每条请求一根竖条,高度 = 单条命中率(无缓存数据灰色占位) -->
      <div v-if="bars.length" class="cache-trend" title="逐条命中率趋势(左旧右新)">
        <div
          v-for="(b, i) in bars"
          :key="i"
          class="cache-trend-bar"
          :class="{ empty: b.rate === null }"
          :style="{ height: `${Math.max(b.heightPct, 4)}%` }"
          :title="b.rate === null ? '无缓存数据' : `${formatHitRate(b.rate)}`"
        />
      </div>

      <!-- 费用按固定参考单价估算，阅读页不把它当作实际账单。 -->
      <div v-if="!reader" class="sv-data-row" style="display: flex; gap: var(--space-3); align-items: center">
        <b style="font-size: 12px; width: 120px">费用估算</b>
        <span class="sv-script-meta" style="font-size: 12px">
          窗口花费 {{ formatCny(data.cost) }} · 缓存节省 {{ formatCny(data.saved) }}
          (单价 {{ data.pricing.currency_hint }})
        </span>
      </div>

      <!-- 四级水位横条:soft 0.5 / snip 0.6 / compact 0.8 / force 0.9 -->
      <div v-if="!reader" class="cache-wm">
        <div class="cache-wm-track">
          <div
            v-for="(step, i) in WATERMARK_STEPS"
            :key="step"
            class="cache-wm-step"
            :class="[`wm-${step}`, { active: i < litCount }]"
          >
            {{ step }}
          </div>
        </div>
        <p class="sv-script-meta" style="font-size: 11px; margin: var(--space-1) 0 0">
          输入 {{ data.watermark.input_tokens }} / {{ data.watermark.max_context_tokens }} token
          <template v-if="ratioText">({{ ratioText }})</template>
          · {{ gapText }}
        </p>
      </div>

      <!-- 明细表(默认折叠) -->
      <details v-if="entryRows.length" class="cache-entries">
        <summary class="sv-script-meta" style="font-size: 11px; cursor: pointer">
          明细(最近 {{ entryRows.length }} 条，左旧右新)
        </summary>
        <div class="cache-entry-table">
          <div class="cache-entry-head">
            <span>时间</span>
            <span>命中</span>
            <span>未命中</span>
            <span>命中率</span>
          </div>
          <div v-for="(r, i) in entryRows" :key="i" class="cache-entry-row">
            <span>{{ r.time }}</span>
            <span>{{ r.hit }}</span>
            <span>{{ r.miss }}</span>
            <span>{{ r.rate === null ? '-' : formatHitRate(r.rate) }}</span>
          </div>
        </div>
      </details>

      <component :is="reader ? 'details' : 'div'" v-if="data.cache_guard || data.prefix_diag" class="cacheOptions">
        <summary v-if="reader">缓存设置与诊断 <span v-if="data.cache_guard">{{ data.cache_guard.enabled ? '已开启' : '已关闭' }}</span></summary>
        <p v-if="reader" class="sv-note">尝试让每轮请求开头的内容保持一致。调整会影响所有聊天的提示词顺序，实际命中率取决于服务端。</p>
        <div v-if="data.cache_guard" class="cache-guard-box">
          <div class="cache-guard-head">
            <label class="cache-guard-check">
              <input
                type="checkbox"
                :checked="data.cache_guard.enabled"
                :disabled="guardSaving"
                @change="updateGuard({ enabled: ($event.target as HTMLInputElement).checked })"
              />
              <b>缓存优化</b>
            </label>
            <span class="sv-script-meta" style="font-size: 11px">
              {{ data.cache_guard.enabled ? '已开启' : '未开启' }}
            </span>
          </div>
          <div v-if="data.cache_guard.enabled" class="cache-guard-opts">
            <label class="cache-guard-sub">
              <input
                type="checkbox"
                :checked="data.cache_guard.hoist_static_post_rules !== false"
                :disabled="guardSaving"
                @change="updateGuard({ hoist_static_post_rules: ($event.target as HTMLInputElement).checked })"
              />
              <span>将预设中的静态规则移到对话前</span>
            </label>
            <label class="cache-guard-sub">
              <input
                type="checkbox"
                :checked="data.cache_guard.stabilize_at_depth !== false"
                :disabled="guardSaving"
                @change="updateGuard({ stabilize_at_depth: ($event.target as HTMLInputElement).checked })"
              />
              <span>固定深度注入位置（含作者注）</span>
            </label>
            <label class="cache-guard-sub">
              <input
                type="checkbox"
                :checked="data.cache_guard.route_triggered_wb_to_tail"
                :disabled="guardSaving"
                @change="updateGuard({ route_triggered_wb_to_tail: ($event.target as HTMLInputElement).checked })"
              />
              <span>将动态触发的世界书条目放到末尾</span>
            </label>
            <label class="cache-guard-sub">
              <span>深度正则更新间隔</span>
              <select
                class="sv-select"
                style="width: auto"
                :value="data.cache_guard.depth_regex_bucket_stride"
                :disabled="guardSaving"
                @change="updateGuard({ depth_regex_bucket_stride: Number(($event.target as HTMLSelectElement).value) })"
              >
                <option v-if="![0, 8, 12, 20].includes(data.cache_guard.depth_regex_bucket_stride)" :value="data.cache_guard.depth_regex_bucket_stride">每 {{ data.cache_guard.depth_regex_bucket_stride }} 条</option>
                <option :value="0">逐条更新</option>
                <option :value="8">每 8 条</option>
                <option :value="12">每 12 条</option>
                <option :value="20">每 20 条</option>
              </select>
            </label>
          </div>
          <p v-if="guardFeedback" role="status" class="sv-note" style="margin: var(--space-1) 0 0">{{ guardFeedback }}</p>
        </div>

        <div v-if="data.prefix_diag" class="sv-data-row" style="display: flex; flex-direction: column; gap: var(--space-1); align-items: stretch">
          <div style="display: flex; gap: var(--space-3); align-items: center; flex-wrap: wrap">
            <b style="font-size: 12px">本地前缀稳定率</b>
            <span class="sv-tag">{{ localStableText }}</span>
            <span v-if="data.prefix_diag.post_history_tokens > 0" class="sv-script-meta" style="font-size: 11px">
              历史后置预设 ≈ {{ data.prefix_diag.post_history_tokens.toLocaleString() }} tok（不可缓存）
            </span>
          </div>
          <p class="sv-note" style="margin: 0">{{ data.prefix_diag.diagnosis_zh }}</p>
        </div>
      </component>
    </div>
    <p v-else-if="!error && !loading" class="sv-script-meta" style="font-size: 11px">
      发送消息后将展示缓存命中情况。
    </p>
  </div>
</template>

<style scoped>
.usageTotals { margin-block-end:var(--space-3) }
.usageTotals summary { cursor:pointer; padding-block:8px; font-size:14px; font-weight:600 }
.usageGrid { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:var(--space-2) }
.usageGrid button { display:grid; gap:4px; padding:10px; border:1px solid var(--sv-line); border-radius:10px; font:inherit; background:transparent; color:inherit; text-align:start; align-content:start }
.usageGrid button:enabled { cursor:pointer }
.usageGrid button:disabled { opacity:1 }
.usageGrid button:focus-visible,.usageTotals summary:focus-visible { outline:2px solid var(--sv-pink-deep); outline-offset:2px }
.usageGrid span { color:var(--sv-ink-dim); font-size:13px }
.usageGrid b { overflow-wrap:anywhere; font-variant-numeric:tabular-nums }
.usageTotals p { margin:6px 0 0 }

.readerCache .cacheOptions { padding-top:8px; border-top:1px solid var(--sv-line) }
.readerCache .cacheOptions summary { cursor:pointer; padding:10px 0; font-weight:600; font-size:14px }
.readerCache .cacheOptions summary span { float:right; color:var(--sv-ink-dim); font-size:13px }
.readerCache .cache-guard-box { background:transparent; padding:0; border:0 }
.readerCache .cache-guard-opts { flex-direction:column; align-items:stretch; gap:4px }
.readerCache :is(.cache-guard-head,.cache-guard-sub) { min-height:38px; flex-wrap:wrap; font-size:13px }
.readerCache .cache-guard-sub { display:flex; flex-wrap:nowrap; white-space:normal }
.readerCache .cache-guard-sub:last-child { flex-wrap:wrap }
.readerCache .cache-guard-sub input { flex:none }
.readerCache .cacheOptions > * + * { margin-top:10px }
.readerCache .sv-data-row > b { flex:0 0 76px }
.readerCache .sv-data-row > span { min-width:0 }
.readerCache :is(.cache-entries,.cacheOptions) summary:focus-visible { outline:2px solid var(--sv-pink-deep) }
/* 趋势条形图:容器定高,内部竖条按内联 height 百分比撑起(无新图表依赖) */
.cache-trend {
  display: flex;
  align-items: flex-end;
  gap: 2px;
  height: 48px;
  padding: 2px var(--space-1);
  border: 1px solid var(--sv-line);
  overflow: hidden;
}
.cache-trend-bar {
  flex: 1 1 0;
  min-width: 3px;
  max-width: 14px;
  background: var(--sv-green);
}
.cache-trend-bar.empty {
  background: var(--sv-ink-faint);
}

/* 四级水位横条:soft/snip/compact/force 各占一段,达标段点亮为档位色 */
.cache-wm-track {
  display: flex;
  gap: var(--space-1);
}
.cache-wm-step {
  flex: 1 1 0;
  text-align: center;
  font-size: 10px;
  padding: 3px 0;
  border: 1px solid var(--sv-line);
  color: var(--sv-ink-faint);
}
.cache-wm-step.wm-soft.active {
  background: var(--sv-green);
  border-color: var(--sv-green);
  color: var(--sv-white);
}
.cache-wm-step.wm-snip.active {
  background: var(--sv-yellow);
  border-color: var(--sv-yellow);
  color: var(--sv-white);
}
.cache-wm-step.wm-compact.active {
  background: var(--sv-orange);
  border-color: var(--sv-orange);
  color: var(--sv-white);
}
.cache-wm-step.wm-force.active {
  background: var(--sv-red);
  border-color: var(--sv-red);
  color: var(--sv-white);
}

/* 明细表:四列等宽栅格(时间/命中/未命中/命中率) */
.cache-entry-table {
  margin-top: var(--space-1-5);
  font-size: 11px;
  font-family: var(--font-mono);
}
.cache-entry-head,
.cache-entry-row {
  display: grid;
  grid-template-columns: 1.6fr 1fr 1fr 1fr;
  gap: var(--space-1);
  padding: 2px var(--space-1);
}
.cache-entry-head {
  color: var(--sv-ink-faint);
  border-bottom: 1px solid var(--sv-line);
}
.cache-guard-box {
  padding: var(--space-2);
  border: var(--bw-thin) solid var(--sv-line);
  border-radius: var(--radius-sm);
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.cache-guard-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.cache-guard-check {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-xs);
  cursor: pointer;
}
.cache-guard-opts {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2) var(--space-3);
}
.cache-guard-sub {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  font-size: var(--text-xs);
  color: var(--sv-ink-dim);
}
</style>
