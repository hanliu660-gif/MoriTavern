<script setup lang="ts">
import { ref } from 'vue';

const props = defineProps<{ count: number; label: string }>();
const batch = 24;
const limit = ref(batch);
function extend(event: Event) {
  const list = event.currentTarget as HTMLElement;
  if (limit.value < props.count && list.scrollHeight - list.scrollTop - list.clientHeight < 120) {
    limit.value += batch;
  }
}
</script>

<template>
  <div v-if="count" class="shelfList" role="region" :aria-label="label" @scroll.passive="extend">
    <slot :limit="limit" />
    <button v-if="limit < count" class="linky full" @click="limit += batch">显示更多{{ label }}</button>
  </div>
  <p v-else class="tip shelfEmpty">暂无{{ label }}</p>
</template>
