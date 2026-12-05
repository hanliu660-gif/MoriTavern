<script setup lang="ts">
// 对话区常驻失败条 + 公益站/PG 报错人话智能诊断（2026-12）。
import { computed } from 'vue';
import { useAppStore } from '../store';
import { diagnoseLlmError } from '../utils/llmErrorDiagnosis';
import { showToast } from '../composables/useFeedback';

const props = defineProps<{
  error: {
    code?: string;
    message: string;
    retryable: boolean;
    rejected: boolean;
  };
  canRetry: boolean;
  generating: boolean;
  hasSession: boolean;
}>();

const emit = defineEmits<{
  (e: 'retry'): void;
  (e: 'dismiss'): void;
}>();

const store = useAppStore();

const diagnosis = computed(() =>
  diagnoseLlmError({
    message: props.error.message,
    code: props.error.code,
    model: store.model,
    reasoningEffort: store.reasoningEffort,
  }),
);

function runDiagnosisAction(): void {
  const act = diagnosis.value?.action;
  if (act === 'lower_reasoning') {
    store.setReasoningEffort('low');
    showToast('已将思考强度切换为「低」，可直接点重试', 'success');
  } else if (act === 'open_connections') {
    store.openSettingsAt('connections');
  }
}
</script>

<template>
  <div class="sv-feedback err sv-chat-error" role="alert">
    <div class="sv-chat-error-main">
      <div class="sv-chat-error-row">
        <span class="sv-chat-error-text">
          <b>{{ error.rejected ? '发送失败' : '生成失败' }}</b>
          <span class="sv-chat-error-msg">{{ error.message }}</span>
          <span v-if="error.code" class="sv-chat-error-code">({{ error.code }})</span>
        </span>
        <button
          v-if="!error.rejected && error.retryable && canRetry"
          type="button"
          class="sv-btn primary sv-btn-sm"
          :disabled="generating || !hasSession"
          title="以同一条用户消息重新生成(上游限流/超时/网络类错误适用)"
          @click="emit('retry')"
        >重试</button>
        <span v-else-if="error.rejected" class="sv-chat-error-hint">输入框已保留原文，可直接重新发送</span>
        <button
          type="button"
          class="sv-icon-btn sv-chat-error-close"
          aria-label="关闭错误提示"
          title="关闭"
          @click="emit('dismiss')"
        >✕</button>
      </div>

      <div v-if="diagnosis" class="sv-chat-diag">
        <span class="sv-chat-diag-badge">{{ diagnosis.title }}</span>
        <span class="sv-chat-diag-tip">{{ diagnosis.tip }}</span>
        <button
          v-if="diagnosis.action && diagnosis.actionLabel"
          type="button"
          class="sv-btn ghost sv-btn-sm sv-chat-diag-act"
          @click="runDiagnosisAction"
        >{{ diagnosis.actionLabel }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sv-chat-error-main {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  width: 100%;
  min-width: 0;
}
.sv-chat-error-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  min-width: 0;
}
.sv-chat-error-text {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
.sv-chat-error-row > .sv-btn,
.sv-chat-error-close {
  flex: none;
  white-space: nowrap;
}
.sv-chat-diag {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
  padding-top: var(--space-1-5);
  border-top: var(--bw-thin) dashed var(--sv-line-strong);
  font-size: var(--text-xs);
  line-height: 1.5;
}
.sv-chat-diag-badge {
  padding: calc(var(--space-1) / 2) var(--space-1-5);
  border-radius: 999px;
  background: var(--sv-surface-elevated);
  border: var(--bw-thin) solid var(--sv-line-strong);
  font-size: var(--text-2xs);
  font-weight: 800;
  color: var(--sv-ink);
}
.sv-chat-diag-tip {
  flex: 1;
  min-width: 180px;
  color: var(--sv-ink);
}
.sv-chat-diag-act {
  flex: none;
}
</style>
