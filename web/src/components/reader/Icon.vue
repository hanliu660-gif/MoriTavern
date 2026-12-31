<script setup lang="ts">
defineProps<{ name: string; size?: number }>();
</script>
<template>
  <svg class="icon" aria-hidden="true" :width="size || 19" :height="size || 19"><use :href="'#i-' + name" /></svg>
</template>
