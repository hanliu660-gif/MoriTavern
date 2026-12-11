<script setup lang="ts">
// 助手消息底栏只读「路由/掉包体检灯」徽章 + 6 维实测证据弹层。
import { computed, onMounted, onUnmounted, ref } from 'vue';
import {
  ensureRouteGuardLoaded,
  routeBadgeMode,
  type RouteHealthReport,
} from '../api/routeGuard';

const props = defineProps<{
  report: RouteHealthReport;
  canRegenerate?: boolean;
  generating?: boolean;
}>();

const emit = defineEmits<{ (e: 'regenerate'): void }>();

const open = ref(false);
const rootEl = ref<HTMLElement | null>(null);

const isAnomaly = computed(
  () => props.report.level === 'v3_suspect' || props.report.level === 'v4_mismatch',
);

const visible = computed(() => {
  const mode = routeBadgeMode.value;
  if (mode === 'off') return false;
  if (mode === 'always') return true;
  return isAnomaly.value;
});

const badgeLabel = computed(() => {
  switch (props.report.level) {
    case 'v4_mismatch':
      return '疑似换模';
    case 'v3_suspect':
      if (props.report.reasons?.some((r) => r.includes('暗中降级') || r.includes('路由降级'))) {
        return '疑似暗降';
      }
      return props.report.non_stream_dump ? '假流式' : '疑似路由';
    case 'v1_verified':
      return '指纹一致';
    default:
      return '常规回显';
  }
});

const badgeTone = computed(() => {
  switch (props.report.level) {
    case 'v4_mismatch':
      return 'danger';
    case 'v3_suspect':
      return 'warn';
    case 'v1_verified':
      return 'ok';
    default:
      return 'muted';
  }
});

const ttftText = computed(() =>
  props.report.ttft_ms >= 1000
    ? `${(props.report.ttft_ms / 1000).toFixed(2)}s`
    : `${props.report.ttft_ms}ms`,
);
const totalText = computed(() => `${(props.report.total_ms / 1000).toFixed(2)}s`);
const speedText = computed(() => {
  const parts: string[] = [];
  if (typeof props.report.chars_per_sec === 'number') {
    parts.push(`${props.report.chars_per_sec} 字/s`);
  }
  if (typeof props.report.tokens_per_sec === 'number') {
    parts.push(`${props.report.tokens_per_sec} tk/s`);
  }
  return parts.length ? parts.join(' / ') : '未上报';
});
const copied = ref(false);

async function copyEvidence(): Promise<void> {
  const r = props.report;
  const text = [
    `【森屿渠道体检 · ${badgeLabel.value} (${r.level})】`,
    `请求模型：${r.requested_model || '未知'} ｜ 响应模型：${r.response_model || '未回传'}`,
    `硬指纹：${r.has_thought_signature ? '含原生思考签名' : (r.system_fingerprint || '无原生硬指纹')}`,
    `首字 / 总耗时：${ttftText.value} / ${totalText.value}`,
    `分片 / 速率：${r.token_chunks} 片 · ${speedText.value}`,
    `正文 / 思考：${r.content_chars} 字 / ${r.reasoning_chars} 字（思考 token ${r.reasoning_tokens}）`,
    `结论：${(r.reasons || []).join('；') || '无异常'}`,
  ].join('\n');
  try {
    await navigator.clipboard?.writeText(text);
    copied.value = true;
    setTimeout(() => { copied.value = false; }, 1800);
  } catch {
    copied.value = false;
  }
}

function onDocPointerDown(e: PointerEvent): void {
  if (!open.value) return;
  const target = e.target as Node | null;
  if (target && !rootEl.value?.contains(target)) open.value = false;
}

function onAndroidBack(e: Event): void {
  if (!open.value) return;
  e.preventDefault();
  open.value = false;
}

onMounted(() => {
  void ensureRouteGuardLoaded();
  if (typeof document !== 'undefined') {
    document.addEventListener('pointerdown', onDocPointerDown);
  }
  if (typeof window !== 'undefined') {
    window.addEventListener('kedai:back', onAndroidBack);
  }
});

onUnmounted(() => {
  if (typeof document !== 'undefined') {
    document.removeEventListener('pointerdown', onDocPointerDown);
  }
  if (typeof window !== 'undefined') {
    window.removeEventListener('kedai:back', onAndroidBack);
  }
});
</script>

<template>
  <span v-if="visible" ref="rootEl" class="kd-rh-wrap">
    <button
      type="button"
      class="kd-rh-pill"
      :class="`tone-${badgeTone}`"
      :aria-expanded="open"
      title="查看本轮响应路由体检详情"
      @click.stop="open = !open"
    >
      <span class="kd-rh-dot" />
      <span>{{ badgeLabel }}</span>
    </button>

    <Transition name="sv-pop">
    <div v-if="open" class="kd-rh-pop" role="dialog" aria-label="路由体检详情" @click.stop>
      <div class="kd-rh-head">
        <strong>路由体检（{{ badgeLabel }}）</strong>
        <button type="button" class="kd-rh-close" @click="open = false">×</button>
      </div>
      <div class="kd-rh-grid">
        <span class="kd-rh-k">请求模型</span>
        <span class="kd-rh-v">{{ report.requested_model || '未知' }}</span>
        <span class="kd-rh-k">响应模型</span>
        <span class="kd-rh-v">{{ report.response_model || '网关未回传' }}</span>
        <span class="kd-rh-k">硬指纹 / 签名</span>
        <span class="kd-rh-v">
          {{ report.has_thought_signature ? '含原生思考签名' : (report.system_fingerprint || '无原生硬指纹') }}
        </span>
        <span class="kd-rh-k">首字 / 总耗时</span>
        <span class="kd-rh-v">{{ ttftText }} / {{ totalText }}</span>
        <span class="kd-rh-k">分片 / 速度</span>
        <span class="kd-rh-v">{{ report.token_chunks }} 片 · {{ speedText }}</span>
        <span class="kd-rh-k">思考 / 结束</span>
        <span class="kd-rh-v">{{ report.reasoning_chars }} 字 · {{ report.finish_reason || '未上报' }}</span>
      </div>
      <ul v-if="report.reasons?.length" class="kd-rh-reasons">
        <li v-for="(r, idx) in report.reasons" :key="idx">{{ r }}</li>
      </ul>
      <div class="kd-rh-foot">
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm"
          @click="copyEvidence"
        >{{ copied ? '已复制证据' : '复制诊断卡' }}</button>
        <button
          v-if="canRegenerate && isAnomaly"
          type="button"
          class="sv-btn primary sv-btn-sm"
          :disabled="generating"
          @click="open = false; emit('regenerate')"
        >重新生成</button>
      </div>
    </div>
    </Transition>
  </span>
</template>

<style scoped>
.kd-rh-wrap {
  position: relative;
  display: inline-flex;
  align-items: center;
}
.kd-rh-pill {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  min-height: 26px;
  padding: calc(var(--space-1) / 2) var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  line-height: 1.4;
  white-space: nowrap;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.kd-rh-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--sv-ink-faint);
}
.kd-rh-pill.tone-ok .kd-rh-dot { background: var(--sv-green, #22c55e); }
.kd-rh-pill.tone-warn {
  border-color: var(--sv-orange);
  color: var(--sv-orange);
}
.kd-rh-pill.tone-warn .kd-rh-dot { background: var(--sv-orange); }
.kd-rh-pill.tone-danger {
  border-color: var(--sv-red);
  color: var(--sv-red);
}
.kd-rh-pill.tone-danger .kd-rh-dot { background: var(--sv-red); }
.kd-rh-pop {
  position: absolute;
  bottom: calc(100% + var(--space-1-5));
  left: 0;
  z-index: 30;
  width: min(320px, 84vw);
  padding: var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-white);
  box-shadow: var(--shadow-card);
  color: var(--sv-ink);
  font-size: var(--text-xs);
}
.kd-rh-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-1-5);
}
.kd-rh-close {
  border: 0;
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-base);
  cursor: pointer;
}
.kd-rh-grid {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: var(--space-1) var(--space-2);
  margin-bottom: var(--space-2);
}
.kd-rh-k { color: var(--sv-ink-faint); white-space: nowrap; }
.kd-rh-v {
  font-family: var(--font-mono);
  font-size: var(--text-2xs);
  color: var(--sv-ink);
  word-break: break-all;
}
.kd-rh-reasons {
  margin: 0;
  padding-left: var(--space-4);
  color: var(--sv-ink-soft);
  line-height: 1.5;
}
.kd-rh-foot {
  margin-top: var(--space-2);
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
@media (max-width: 767px) {
  .kd-rh-pill {
    min-height: 30px;
    padding: 0 var(--space-2-5);
  }
  .kd-rh-pop {
    position: fixed;
    left: var(--space-3);
    right: var(--space-3);
    bottom: calc(var(--mobile-nav-h, 56px) + var(--safe-bottom, 0px) + var(--space-3));
    width: auto;
    max-width: 380px;
    margin: 0 auto;
    z-index: 62;
    box-shadow: var(--shadow-modal);
  }
}
</style>
