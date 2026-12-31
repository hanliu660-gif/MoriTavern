<script setup lang="ts">
import { computed } from 'vue';
import { edition } from './edition';
import TitleText from '../TitleText.vue';
import SceneIcon from './SceneIcon.vue';
import { paletteId } from '../../theme';

const props = defineProps<{ title: string; character: string; count: number; sessionId?: string | null }>();
const place = computed(() => props.sessionId && edition?.places?.[props.sessionId]);
const marks: Record<string, string> = { dusk: 'moon', lagoon: 'sailboat', lodge: 'mountain', 'celadon-matte': 'sprout' };
</script>

<template>
  <div class="sv-scene-cover">
    <div class="sv-scene-art" aria-hidden="true" />
    <div class="sv-scene-caption">
      <small><SceneIcon :name="marks[paletteId]" :size="14" />{{ place ? '第 01 章' : count ? '当前会话' : '故事开篇' }}</small>
      <h2 class="sv-scene-title" :title="title"><TitleText :text="title" /></h2>
      <span v-if="place"><SceneIcon name="map-pin" :size="14" />{{ place }}</span>
      <span v-else><SceneIcon name="book-open" :size="14" />{{ character || '森屿酒馆' }}{{ count ? ' · ' + count + ' 条消息' : '' }}</span>
    </div>
  </div>
</template>
