<script setup lang="ts">
import { computed, ref } from 'vue';
import type { UiMessage } from '../../sseReducer';
import type { GeneratedImageSlot } from '../../api/imageGen';
import { useAppStore } from '../../store';
import { useImageGenStore, type ActiveImageJob } from '../../stores/imageGen';
import { interrupted, messageImages, swipePosition, swipeTotal, truncated } from '../../composables/messageMetadata';
import { useTtsPlayer } from '../../composables/useTtsPlayer';
import Icon from './Icon.vue';

const props = defineProps<{ message: UiMessage; busy: boolean; speaker: string; retry: boolean }>();
defineEmits<{ params: []; retry: [] }>();
const { ttsEnabled, playingMessageId, loadingMessageId, toggleSpeakMessage } = useTtsPlayer();
const speak = computed(() => ttsEnabled.value && props.message.role === 'assistant' &&
  props.message.id > 0 && !!props.message.content.trim() && !props.message.streaming);
const thinking = computed(() => {
  if (props.message.role !== 'assistant') return '';
  const value = props.message.reasoning?.trim() || props.message.extra?.thinking;
  return typeof value === 'string' ? value.trim() : '';
});
const store = useAppStore();
const images = useImageGenStore();
const jobs = computed(() => store.currentSessionId
  ? images.jobsForMessage(props.message.id).filter(job => job.sessionId === store.currentSessionId)
  : []);
const phase = { directing: '正在准备画面描述', generating: '正在生成配图', saving: '正在保存配图' };
function cancel(job: ActiveImageJob) {
  if (job.cancelState === 'pending' || !jobs.value.includes(job)) return;
  void images.cancelJob(job.jobId);
}
const position = computed(() => swipePosition(props.message) || 1);
const total = computed(() => swipeTotal(props.message));
const photos = computed(() => props.message.role === 'user' ? messageImages(props.message) : []);
const slots = computed(() => {
  const raw = props.message.extra?.generated_images;
  if (!Array.isArray(raw)) return [];
  return (raw as GeneratedImageSlot[]).filter(s => (s?.swipe_index ?? 0) === position.value - 1 && s?.items?.length);
});
const switching = ref(false);
async function change(index: number) {
  if (props.busy || switching.value || index < 0 || index >= total.value) return;
  switching.value = true;
  try { await store.swipeMessage(props.message.id, index); }
  finally { switching.value = false; }
}
function view(slot: GeneratedImageSlot) {
  if (store.currentSessionId) images.openLightbox({
    sessionId: store.currentSessionId, messageId: props.message.id,
    slotId: slot.slot_id, itemIndex: slot.active_index ?? 0,
  });
}
</script>
<template>
  <details v-if="thinking" class="readerThinking">
    <summary>{{ message.streaming && !message.content ? '正在思考…' : '思考过程' }}</summary>
    <div>{{ thinking }}</div>
  </details>
  <div v-if="photos.length" class="readerPhotos">
    <a v-for="photo in photos" :key="photo.id" :href="'/api/images/' + encodeURIComponent(photo.id)" target="_blank" rel="noopener noreferrer">
      <img loading="lazy" :alt="photo.name || '图片附件'" :src="'/api/images/' + encodeURIComponent(photo.id)" />
    </a>
  </div>
  <div v-if="speak || total > 1 || slots.length || jobs.length" class="readerVersions">
    <button v-if="speak" class="quickBtn" :disabled="busy || loadingMessageId === message.id" @click="toggleSpeakMessage(message.id,message.content,speaker)">
      <Icon name="volume-2" :size="16" />{{ playingMessageId === message.id ? '停止朗读' : loadingMessageId === message.id ? '准备朗读…' : '朗读' }}
    </button>
    <template v-if="total > 1">
      <button class="ib" aria-label="上一个版本" :disabled="busy || switching || position <= 1" @click="change(position - 2)">
        <Icon name="chevron-left" :size="16" />
      </button>
      <span aria-live="polite">{{ position }} / {{ total }}</span>
      <button class="ib" aria-label="下一个版本" :disabled="busy || switching || position >= total" @click="change(position)">
        <Icon name="chevron-right" :size="16" />
      </button>
    </template>
    <button v-for="(slot,i) in slots" :key="slot.slot_id" class="quickBtn" @click="view(slot)">
      <Icon name="image" :size="16" />查看配图{{ slots.length > 1 ? i+1 : '' }}
    </button>
    <div v-for="(job, index) in jobs" :key="job.jobId" class="readerImageJob">
      <span role="status">
        {{ jobs.length > 1 ? '第 ' + (index + 1) + ' 张 · ' : '' }}{{ job.cancelState === 'unknown' ? '取消结果未确认' : phase[job.phase] }}
      </span>
      <button type="button" class="quickBtn" :disabled="job.cancelState === 'pending'" @click="cancel(job)">
        {{ job.cancelState === 'pending' ? '取消中…' : job.cancelState === 'unknown' ? '重试取消' : '取消配图' }}
      </button>
    </div>
    <button v-if="jobs.length" class="quickBtn" @click="store.openImageGallery()">查看画廊</button>
  </div>
  <div v-if="truncated(message)" class="tip">
    {{ !message.content.trim() && thinking ? '思考用完了回复额度，尚未生成正文。' : '回复已达到长度上限。' }}
    <button class="linky" @click="$emit('params')">调整回复上限</button>
    <button v-if="retry" class="linky" :disabled="busy" @click="$emit('retry')">重新生成</button>
  </div>
  <small v-else-if="interrupted(message)" class="tip">已停止生成</small>
</template>
