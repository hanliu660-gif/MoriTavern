<script setup lang="ts">
import { computed, ref } from 'vue';
import { useAppStore } from '../../store';
import { isAndroidTauri, requestLegacyLibraryImport } from '../../platform';

const store = isAndroidTauri ? useAppStore() : undefined;
const opening = ref(false);
const busy = computed(() => opening.value || !!store?.generating);
const problem = ref('');

async function chooseLibrary(): Promise<void> {
  if (busy.value || !isAndroidTauri) return;
  opening.value = true;
  problem.value = '';
  try {
    if (!await requestLegacyLibraryImport()) {
      problem.value = '未能打开旧库导入，请在 Android 应用内重试。';
    }
  } catch {
    problem.value = '未能打开旧库导入，请稍后重试。';
  } finally {
    opening.value = false;
  }
}
</script>

<template>
  <div v-if="isAndroidTauri" class="legacy-import">
    <p class="sv-note">导入旧库是可选操作。请先保存并备份，下次启动时选择旧资料目录。</p>
    <p class="sv-note">森屿会把旧资料复制到独立的应用内资料库，校验通过后切换到副本。原目录会保留，资料不会合并。</p>
    <button type="button" class="sv-btn ghost sv-btn-sm" :disabled="busy" @click="chooseLibrary">
      {{ opening ? '正在打开…' : store?.generating ? '生成结束后可导入旧资料' : '导入旧版酒馆资料库' }}
    </button>
    <p v-if="problem" class="sv-feedback err" role="alert">{{ problem }}</p>
  </div>
</template>

<style scoped>
.legacy-import { display: grid; justify-items: start; gap: var(--space-2); }
.legacy-import p { margin: 0; }
</style>
