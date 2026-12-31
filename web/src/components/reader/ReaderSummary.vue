<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { getCompactionStatus } from '../../api/compaction';
import { useAppStore } from '../../store';
import ReaderText from './ReaderText.vue';
import Icon from './Icon.vue';

defineEmits<{ memory: [] }>();
const store = useAppStore();
const summary = ref('');
const state = ref('');
const recent = computed(() => store.messages.filter(m => m.role === 'assistant' && !m.streaming).slice(-3));
watch(() => store.currentSessionId, async (id, _, cleanup) => {
  let stale = false;
  cleanup(() => { stale = true; });
  summary.value = '';
  state.value = id ? '正在读取会话摘要…' : '选择会话后可查看剧情。';
  if (!id) return;
  try {
    const status = await getCompactionStatus(id);
    if (stale) return;
    summary.value = status.latest?.summary.trim() || '';
    state.value = summary.value ? '' : '本会话还没有保存摘要。';
  } catch {
    if (!stale) state.value = '暂时无法读取会话摘要。';
  }
}, { immediate: true });
</script>

<template>
  <div class="boxHead">
    <h3>会话摘要</h3>
    <button class="linky" @click="$emit('memory')"><Icon name="brain" :size="16" />记忆与压缩</button>
  </div>
  <p v-if="state" role="status" class="tip">{{ state }}</p>
  <div v-else class="recapText">{{ summary }}</div>
  <template v-if="store.currentSessionId && recent.length">
    <h3>最近的剧情</h3>
    <div v-for="m in recent" :key="m.id" class="recapText">
      <ReaderText :text="m.content_display ?? m.content" :mine="false" />
    </div>
  </template>
</template>
