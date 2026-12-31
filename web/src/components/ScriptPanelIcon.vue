<script setup lang="ts">
import { ref, watch } from 'vue';

const props = defineProps<{ icon?: string }>();
const failed = ref(false);
watch(() => props.icon, () => { failed.value = false; });
</script>

<template>
  <template v-if="icon">
    <img
      v-if="!failed && /^(?:https:\/\/|data:image\/)/i.test(icon)"
      :key="icon" class="script-icon" :src="icon" alt="" referrerpolicy="no-referrer" @error="failed = true"
    />
    <span v-else aria-hidden="true">{{ failed ? '◈' : icon }}</span>
  </template>
</template>

<style scoped>
.script-icon { width: 1.45em; height: 1.45em; flex-shrink: 0; object-fit: cover; border-radius: 50%; }
</style>
