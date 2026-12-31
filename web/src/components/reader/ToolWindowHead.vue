<script setup lang="ts">
// 阅读器中的工具共用书页导航，独立挂载保留关闭操作。
import { useReaderMode } from './readerMode';
import Icon from './Icon.vue';

defineProps<{
  title: string;
  icon: string;
  readerTitle?: string;
  back?: () => void;
  closeLabel?: string;
  disabled?: boolean;
  plain?: boolean;
}>();
const emit = defineEmits<{ close: [] }>();
const reading = useReaderMode();
</script>

<template>
  <div class="sv-modal-head" :class="{ 'reader-window-head': reading }">
    <button v-if="reading" type="button" class="reader-nav" aria-label="上一级" :disabled="disabled" @click="back ? back() : emit('close')">
      <Icon name="arrow-left" />
    </button>
    <h2 class="flex items-center gap-2">
      <Icon v-if="reading" :name="icon" />
      <span v-else-if="!plain" class="sv-supreme pink" />
      {{ reading && readerTitle ? readerTitle : title }}
      <slot name="detail" />
    </h2>
    <slot />
    <button
      type="button"
      :class="reading ? 'reader-nav' : 'sv-btn ghost sv-btn-square'"
      :aria-label="reading ? '关闭' : (closeLabel || '关闭')" :disabled="disabled" @click="emit('close')"
    >
      <Icon v-if="reading" name="x" />
      <template v-else>✕</template>
    </button>
  </div>
</template>
