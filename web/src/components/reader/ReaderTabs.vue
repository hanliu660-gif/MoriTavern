<script setup lang="ts">
// 选项数量、宽度均可变，例如明暗设置中较宽的「跟随系统」。
import { ref } from 'vue';
import { useSlidingIndicator } from '../../composables/useSlidingIndicator';

const props = defineProps<{ active: unknown }>();
const row = ref<HTMLElement | null>(null);
const { hasThumb, thumbStyle } = useSlidingIndicator(row, () => props.active, { selector: 'button.on' });
</script>

<template>
  <div ref="row" class="tabs" :class="{ sliding: hasThumb }">
    <span class="reader-thumb" :style="thumbStyle" aria-hidden="true" />
    <slot />
  </div>
</template>
