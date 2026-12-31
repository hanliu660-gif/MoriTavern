<script setup lang="ts">
import { computed } from 'vue';
import type { Chat } from './menu';
import { currentPreset } from './readerPreset';
import Icon from './Icon.vue';
const { chat } = defineProps<{ chat: Chat }>();
const emit = defineEmits<{ open: [page: string] }>();
const { activeMaskBadge } = chat;
const presetTitle = computed(() => currentPreset(chat).name);
</script>
<template>
  <button class="pill" aria-label="角色面具" @click="emit('open','mask')">
    <Icon name="venetian-mask" :size="17" /><span>{{ activeMaskBadge || '面具' }}</span><Icon name="chevron-down" :size="14" />
  </button>
  <button class="pill" aria-label="角色预设" :title="presetTitle" @click="emit('open','preset')">
    <Icon name="scroll-text" :size="17" /><span>{{ presetTitle }}</span><Icon name="chevron-down" :size="14" />
  </button>
</template>
