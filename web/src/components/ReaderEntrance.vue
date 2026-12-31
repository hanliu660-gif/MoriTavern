<script setup lang="ts">
import { onErrorCaptured, ref, watch } from 'vue';

const props = defineProps<{ ready: boolean }>();
const emit = defineEmits<{ blocked: [boolean]; refresh: [] }>();
const failed = ref(false);
const slow = ref(false);

// The boundary only owns initial mount. Keep a live reader and its draft intact
// if a nested tool fails after the frame has been attached.
onErrorCaptured(() => {
  if (props.ready) return;
  if (!failed.value) {
    failed.value = true;
    emit('blocked', true);
  }
  return false;
});
watch([() => props.ready, failed], ([ready, stopped], _, cleanup) => {
  slow.value = false;
  if (ready || stopped) return;
  const timer = setTimeout(() => { slow.value = true; }, 15_000);
  cleanup(() => clearTimeout(timer));
}, { immediate: true });

function retry() {
  if (!failed.value) return;
  failed.value = false;
  emit('blocked', false);
}
</script>

<template>
  <slot v-if="!failed" />
  <section v-if="failed" class="reader-recovery" role="alert">
    <h2>阅读页未能打开</h2>
    <p>请先重试。若刚刚完成更新，可以刷新页面重新加载。</p>
    <div>
      <button class="sv-btn primary" data-reader-retry @click="retry">重试</button>
      <button class="sv-btn ghost" @click="emit('refresh')">刷新页面</button>
    </div>
  </section>
  <aside v-else-if="slow" class="sv-global-error" role="status">
    <span class="sv-global-error-text">阅读页仍在加载。可以继续等待，或刷新页面。</span>
    <button class="sv-btn ghost sv-btn-sm" @click="emit('refresh')">刷新页面</button>
  </aside>
</template>

<style scoped>
.reader-recovery {
  box-sizing: border-box;
  align-self: center;
  width: min(31rem, calc(100% - 2rem));
  margin: auto;
  padding: clamp(1.25rem, 5vw, 2rem);
  border: 1px solid var(--sv-line);
  border-radius: 1rem;
  color: var(--sv-ink);
  background: var(--sv-surface-elevated, var(--sv-paper));
}
h2 { margin: 0; font-size: 1.15rem; }
p { margin: .6rem 0 1.25rem; line-height: 1.65; color: var(--sv-ink-soft); }
.reader-recovery div { display: flex; flex-wrap: wrap; gap: .65rem; }
button { min-height: 44px; }
</style>
