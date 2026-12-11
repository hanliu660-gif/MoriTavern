<script setup lang="ts">
// 正文划词配图浮标：在消息正文选中 6~400 字片段后，于选区上方轻盈浮现毛玻璃药丸
// 「✦ 为选中片段配图」，点击即以选区原文作为 anchorText 发起生图，不干扰正常阅读与复制。
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useAppStore } from '../../store';
import { useImageGenStore } from '../../stores/imageGen';

const appStore = useAppStore();
const imgStore = useImageGenStore();

const visible = ref(false);
const x = ref(0);
const y = ref(0);
const selectedText = ref('');
const targetMessageId = ref<number | null>(null);

function inspectSelection(): void {
  if (!imgStore.enabled || !appStore.currentSessionId) {
    visible.value = false;
    return;
  }
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
    visible.value = false;
    return;
  }
  const text = sel.toString().trim();
  if (text.length < 6 || text.length > 420) {
    visible.value = false;
    return;
  }
  const anchorNode = sel.anchorNode;
  const hostEl =
    anchorNode instanceof Element ? anchorNode : anchorNode?.parentElement;
  const msgEl = hostEl?.closest<HTMLElement>('.sv-msg.assistant[data-kd-msg-id], .sv-msg.assistant[data-kd-vm-id]');
  if (!msgEl) {
    visible.value = false;
    return;
  }
  const rawId = msgEl.dataset.kdMsgId ?? msgEl.dataset.kdVmId ?? '';
  const msgId = Number(rawId.replace(/^[ns]:/, ''));
  if (!Number.isFinite(msgId) || msgId <= 0) {
    visible.value = false;
    return;
  }
  const rect = sel.getRangeAt(0).getBoundingClientRect();
  if (rect.width === 0 && rect.height === 0) {
    visible.value = false;
    return;
  }
  selectedText.value = text;
  targetMessageId.value = msgId;
  x.value = Math.min(window.innerWidth - 110, Math.max(110, rect.left + rect.width / 2));
  y.value = Math.max(52, rect.top - 10);
  visible.value = true;
}

function triggerIllust(): void {
  const sid = appStore.currentSessionId;
  const mid = targetMessageId.value;
  const snippet = selectedText.value;
  visible.value = false;
  window.getSelection()?.removeAllRanges();
  if (!sid || !mid || !snippet) return;
  void imgStore.generateForMessage({
    sessionId: sid,
    messageId: mid,
    anchorText: snippet,
  });
}

let timer: ReturnType<typeof setTimeout> | null = null;
function scheduleInspect(): void {
  if (timer) clearTimeout(timer);
  timer = setTimeout(inspectSelection, 120);
}

function hideOnScroll(): void {
  if (visible.value) visible.value = false;
}

onMounted(() => {
  document.addEventListener('selectionchange', scheduleInspect);
  window.addEventListener('scroll', hideOnScroll, true);
});

onBeforeUnmount(() => {
  if (timer) clearTimeout(timer);
  document.removeEventListener('selectionchange', scheduleInspect);
  window.removeEventListener('scroll', hideOnScroll, true);
});
</script>

<template>
  <Teleport to="body">
    <button
      v-if="visible"
      type="button"
      class="kd-sel-illust-pill"
      :style="{ left: `${x}px`, top: `${y}px` }"
      @mousedown.prevent
      @click="triggerIllust"
    >
      <span class="kd-sel-spark" aria-hidden="true">✦</span>
      <span>为选中片段配图</span>
    </button>
  </Teleport>
</template>

<style scoped>
.kd-sel-illust-pill {
  position: fixed;
  transform: translate(-50%, -100%);
  z-index: var(--z-popover);
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1-5) var(--space-3);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: color-mix(in srgb, var(--sv-surface-elevated) 92%, transparent);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-weight: 600;
  box-shadow: var(--shadow-ctx);
  cursor: pointer;
  transition: transform var(--dur-normal) cubic-bezier(0.22, 1, 0.36, 1), background var(--dur-normal) ease;
}

.kd-sel-illust-pill:hover {
  transform: translate(-50%, calc(-100% - 2px));
  background: var(--sv-pink-light);
}

.kd-sel-spark {
  color: var(--sv-pink-dark);
}
</style>
