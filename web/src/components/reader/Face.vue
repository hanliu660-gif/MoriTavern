<script setup lang="ts">
defineProps<{ url?: string; name: string; size: number }>();
</script>
<template>
  <img v-if="url" :src="url" alt="" class="face" :style="{ '--sz': size + 'px' }" />
  <span v-else class="face monogram" aria-hidden="true" :style="{ '--sz': size + 'px' }">{{ name.charAt(0) }}</span>
</template>
