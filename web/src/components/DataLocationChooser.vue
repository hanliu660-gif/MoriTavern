<script setup lang="ts">
// 数据位置选择器(首启教程第二步 / 老用户强制弹窗 / 设置页共用)。
// 只负责展示与选择,不调用 API:写指针与迁移由调用方按场景处理(教程/弹窗/设置)。
//
// Android 由原生启动流程选定资料库，此处只显示实际使用的位置。
import { computed, ref, watch } from 'vue';
import type { DataLocationStatus } from '../api';

const props = withDefaults(defineProps<{
  status: DataLocationStatus | null;
  busy?: boolean;
  disabled?: boolean;
}>(), {
  busy: false,
  disabled: false,
});

const emit = defineEmits<{
  choose: [target: string];
}>();

const selected = ref('');
const isAndroid = computed(() => props.status?.platform === 'android');

watch(
  () => props.status,
  (status) => {
    if (!status) return;
    if (status.platform === 'android') return;
    if (selected.value && status.drives.some((d) => d.letter === selected.value)) return;
    selected.value = status.default_drive ?? status.drives[0]?.letter ?? '';
  },
  { immediate: true },
);

const canApply = computed(() => {
  if (props.busy || props.disabled) return false;
  return !isAndroid.value && !!props.status?.drives.some(d => d.letter === selected.value);
});

function apply(): void {
  if (canApply.value) emit('choose', selected.value);
}
</script>

<template>
  <div v-if="status" class="sv-stack">
    <p v-if="isAndroid" class="sv-note">
      {{ status.root ? '正在沿用原目录，无需重新导入。' : '当前使用应用内资料库，卸载前请先导出备份。' }}
    </p>
    <template v-else>
      <div class="sv-mode">
        <button
          v-for="drive in status.drives"
          :key="drive.letter"
          :class="{ active: selected === drive.letter }"
          :disabled="busy"
          @click="selected = drive.letter"
        >
          {{ drive.letter }}:
        </button>
      </div>
      <p v-if="status.drives.length === 0" class="sv-feedback err">
        未检测到可用盘符，无法选择数据位置。
      </p>
      <p class="sv-note">
        将创建 <code>{{ selected || '?' }}:\MoriTavern-Data</code>。默认优先 D 盘，没有 D 盘时自动回退 C 盘。
      </p>
      <button class="sv-btn primary" :disabled="!canApply" @click="apply">
        {{ busy ? '处理中…' : '使用该位置' }}
      </button>
    </template>
  </div>
  <p v-else class="sv-note">正在读取盘符…</p>
</template>
