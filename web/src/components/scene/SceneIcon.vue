<script setup lang="ts">
import symbols from './symbols.svg?url';

defineProps<{ name: string; size?: number }>();
</script>

<template>
  <svg :width="size || 17" :height="size || 17" class="sv-scene-icon" aria-hidden="true" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7">
    <use :href="symbols + '#i-' + name" />
  </svg>
</template>
