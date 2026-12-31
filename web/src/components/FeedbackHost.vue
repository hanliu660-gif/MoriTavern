<script setup lang="ts">
// 全局非阻塞 Toast 与确认/输入弹窗宿主(挂载在 App.vue 最外层,z-index 高于所有业务模态)
import { defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { mvuDialog } from '../composables/useMvuDialog';
import {
  cancelActiveDialog,
  dismissToast,
  registerFeedbackHost,
  submitActiveDialog,
  useFeedbackState,
  type ToastItem,
} from '../composables/useFeedback';
import { useDialogFocus } from '../composables/useDialogFocus';

const { toasts, activeDialog } = useFeedbackState();
const MvuActionDialog = defineAsyncComponent(() => import('./MvuActionDialog.vue'));
const dialogMaskEl = ref<HTMLElement | null>(null);
const promptInputEl = ref<HTMLInputElement | null>(null);
const promptDraft = ref('');
let unregisterHost: (() => void) | null = null;

onMounted(() => {
  unregisterHost = registerFeedbackHost();
});

onBeforeUnmount(() => {
  mvuDialog.value?.close();
  unregisterHost?.();
  unregisterHost = null;
});

useDialogFocus(dialogMaskEl, () => {
  if (activeDialog.value) cancelActiveDialog();
});

watch(activeDialog, async (dlg) => {
  if (!dlg) return;
  promptDraft.value = dlg.defaultValue;
  await nextTick();
  if (dlg.kind === 'prompt' && promptInputEl.value) {
    promptInputEl.value.focus();
    promptInputEl.value.select();
  }
});

function retireDialog(el: Element) {
  el.setAttribute('inert', '');
}

function onConfirm(): void {
  if (!activeDialog.value) return;
  if (activeDialog.value.kind === 'prompt') {
    submitActiveDialog(promptDraft.value);
  } else {
    submitActiveDialog();
  }
}

function onToastAction(item: ToastItem): void {
  void item.action?.onClick();
}
</script>

<template>
  <!-- Toast 浮层 -->
  <div v-if="toasts.length" class="kd-toast-stack" role="status" aria-live="polite">
    <div
      v-for="t in toasts"
      :key="t.id"
      class="kd-toast-item"
      :class="`kd-toast-${t.variant}`"
      @click="dismissToast(t.id)"
    >
      <div class="kd-toast-body">
        <span class="kd-toast-text">{{ t.message }}</span>
        <button
          v-if="t.action"
          type="button"
          class="kd-toast-action"
          @click.stop="onToastAction(t)"
        >
          {{ t.action.label }}
        </button>
      </div>
      <button type="button" class="kd-toast-close" aria-label="关闭提示">×</button>
    </div>
  </div>

  <MvuActionDialog v-if="mvuDialog" :dialog="mvuDialog" />
  <!-- 确认 / 输入弹窗(带 sv-modal-mask 类以协同 useDialogFocus 最上层判定) -->
  <Transition name="sv-modal" @before-leave="retireDialog">
    <div
      v-if="activeDialog"
      ref="dialogMaskEl"
      class="sv-modal-mask kd-dialog-mask"
      role="dialog"
      aria-modal="true"
      @click.self="cancelActiveDialog"
    >
      <div class="kd-dialog-card">
        <div class="kd-dialog-head">
          <span class="kd-dialog-title">{{ activeDialog.title }}</span>
          <button type="button" class="sv-icon-btn" aria-label="关闭" @click="cancelActiveDialog">✕</button>
        </div>
        <div class="kd-dialog-body">
          <p v-if="activeDialog.message" class="kd-dialog-msg">{{ activeDialog.message }}</p>
          <input
            v-if="activeDialog.kind === 'prompt'"
            ref="promptInputEl"
            v-model="promptDraft"
            type="text"
            class="kd-dialog-input"
            :placeholder="activeDialog.placeholder"
            @keydown.enter.prevent="onConfirm"
          />
        </div>
        <div class="kd-dialog-actions">
          <button type="button" class="sv-btn ghost sv-btn-sm" @click="cancelActiveDialog">
            {{ activeDialog.cancelText }}
          </button>
          <button
            type="button"
            class="sv-btn sv-btn-sm"
            :class="activeDialog.danger ? 'danger' : 'primary'"
            @click="onConfirm"
          >
            {{ activeDialog.confirmText }}
          </button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.kd-toast-stack {
  position: fixed;
  top: calc(var(--safe-top, 0px) + var(--space-4));
  right: var(--space-4);
  z-index: 12000;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  max-width: min(440px, calc(100vw - var(--space-8)));
  pointer-events: none;
}
.kd-toast-item {
  pointer-events: none;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  background: var(--sv-white);
  color: var(--sv-ink);
  border: 1px solid var(--sv-line-strong);
  border-left-width: 4px;
  box-shadow: var(--shadow-card);
  font-size: var(--text-sm);
  line-height: 1.45;
}
.kd-toast-action, .kd-toast-close { pointer-events: auto; cursor: pointer; }
@media (max-width: 768px) {
  .kd-toast-stack { top: calc(var(--safe-top, 0px) + 64px); }
  .kd-toast-close { min-width: 36px; min-height: 36px; }
}
.kd-toast-info { border-left-color: var(--sv-blue); }
.kd-toast-success { border-left-color: var(--sv-ink); }
.kd-toast-error { border-left-color: var(--sv-red); }
.kd-toast-body {
  min-width: 0;
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: var(--space-1-5);
}
.kd-toast-text {
  min-width: 0;
  word-break: break-word;
  white-space: pre-line;
}
.kd-toast-action {
  border: 1px solid var(--sv-blue);
  background: color-mix(in srgb, var(--sv-blue) 12%, transparent);
  color: var(--sv-blue);
  border-radius: var(--radius-sm, var(--radius));
  padding: var(--space-1) var(--space-2);
  font-size: var(--text-xs);
  font-weight: 600;
  line-height: 1.4;
  cursor: pointer;
}
.kd-toast-action:hover {
  background: color-mix(in srgb, var(--sv-blue) 20%, transparent);
}
.kd-toast-close {
  border: 0;
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-base);
  line-height: 1;
  padding: 0;
  cursor: pointer;
}
.sv-modal-mask.kd-dialog-mask {
  z-index: 11500;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-4);
}
.kd-dialog-card {
  width: min(380px, calc(100vw - var(--space-8)));
  height: auto;
  max-height: min(80dvh, 520px);
  overflow-y: auto;
  background: var(--sv-white);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius-lg, var(--radius));
  box-shadow: var(--shadow-modal, var(--shadow-card));
  display: flex;
  flex-direction: column;
}
.kd-dialog-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-3) var(--space-4);
  border-bottom: 1px solid var(--sv-line);
}
.kd-dialog-title {
  font-weight: 700;
  font-size: var(--text-base);
}
.kd-dialog-body {
  padding: var(--space-4);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-dialog-msg {
  margin: 0;
  font-size: var(--text-sm);
  line-height: 1.6;
  white-space: pre-line;
  color: var(--sv-ink);
}
.kd-dialog-input {
  width: 100%;
  padding: var(--space-2) var(--space-2-5);
  border: 1px solid var(--sv-line-strong);
  background: var(--sv-paper);
  color: var(--sv-ink);
  font-size: var(--text-sm);
}
.kd-dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-2);
  padding: var(--space-3) var(--space-4);
  border-top: 1px solid var(--sv-line);
}
.kd-dialog-actions .sv-btn {
  min-width: 72px;
  min-height: 36px;
}
</style>
