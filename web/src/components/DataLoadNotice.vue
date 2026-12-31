<script setup lang="ts">
import { ref } from 'vue';
import { useAppStore } from '../store';

const app = useAppStore();
const pending = ref(false);

async function retry() {
  if (pending.value || !app.dataLoadError) return;
  pending.value = true;
  try {
    await app.retryDataLoad();
  } catch {
    // 保留出错目标对应的提示。异步期间可能已换角色或出现新的错误。
  } finally {
    pending.value = false;
  }
}
</script>

<template>
  <div v-if="app.dataLoadError" class="sv-global-error" role="alert" :aria-busy="pending">
    <span class="sv-global-error-text">{{ app.dataLoadError }}</span>
    <button class="sv-btn ghost sv-btn-sm" :disabled="pending" @click="retry">{{ pending ? '重试中…' : '重试' }}</button>
    <button class="sv-btn ghost sv-btn-sm" @click="app.dataLoadError = null">关闭</button>
  </div>
</template>
