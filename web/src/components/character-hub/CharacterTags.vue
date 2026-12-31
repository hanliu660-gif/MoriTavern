<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref } from 'vue';
import { useAppStore } from '../../store';
import { normalizeTags } from '../reader/characterCatalog';

const props = defineProps<{ id: string; tags: string[]; disabled: boolean }>();
const emit = defineEmits<{ saved: [tags: string[]] }>();
const saving = defineModel<boolean>('saving', { required: true });
const store = useAppStore();
const tags = computed(() => normalizeTags(props.tags));
const editing = ref(false);
const reviewing = ref(false);
const removed = ref<string[]>([]);
const remaining = computed(() => tags.value.filter(value => !removed.value.includes(value)));
const tooLong = (value: string) => Array.from(value).length > 24;
const needsReview = computed(() => tags.value.length > 20 || tags.value.filter(tooLong).length > 1);
function reviewRemove(tag: string) {
  if (props.disabled || saving.value) return;
  if (!reviewing.value) {
    void persist(tags.value.filter(item => item !== tag));
  } else if (removed.value.includes(tag)) {
    removed.value = removed.value.filter(item => item !== tag);
  } else {
    removed.value.push(tag);
  }
}
const draft = ref('');
const error = ref('');
const input = ref<HTMLInputElement>();
const add = ref<HTMLButtonElement>();
const review = ref<HTMLButtonElement>();
let active = true;
onBeforeUnmount(() => { active = false; });

async function begin() {
  if (props.disabled || saving.value) return;
  editing.value = true;
  error.value = '';
  await nextTick();
  input.value?.focus();
}

function cancel() {
  if (saving.value) return;
  error.value = '';
  reviewing.value = false;
  removed.value = [];
  editing.value = false;
  draft.value = '';
  void nextTick(() => (add.value ?? review.value)?.focus());
}

function dismiss() {
  if (!editing.value && !reviewing.value) return false;
  cancel();
  return true;
}
defineExpose({ dismiss });

async function persist(next: string[]) {
  if (!active || !props.id || props.disabled || saving.value) return;
  // 导入的旧卡可能超限。服务端会截断，前端必须先拦下，以免连带丢失其他标签。
  if (next.length > 20) {
    error.value = '最多保留 20 个标签，请先移除多余标签。';
    return;
  }
  if (next.some(tooLong)) {
    error.value = '每个标签最多 24 个字符。请缩短新标签或移除超长标签。';
    return;
  }
  error.value = '';
  saving.value = true;
  try {
    await store.updateCharacterPrompt(props.id, { tags: next });
    if (!active) return;
    emit('saved', next);
    reviewing.value = false;
    removed.value = [];
    editing.value = false;
    draft.value = '';
    void nextTick(() => add.value?.focus({ preventScroll: true }));
  } catch {
    if (!active) return;
    error.value = '标签未能保存，请重试。';
    void nextTick(() => input.value?.focus());
  } finally {
    if (active) saving.value = false;
  }
}

function save(event?: KeyboardEvent) {
  if (event?.isComposing || !editing.value || props.disabled || saving.value) return;
  event?.preventDefault();
  const value = draft.value.trim();
  if (!value) error.value = '请先输入标签。';
  else if (tags.value.includes(value)) error.value = '已有相同标签。';
  else void persist([...tags.value, value]);
}
</script>

<template>
  <div class="kd-hub-labels" :aria-busy="saving">
    <div v-if="editing" class="kd-hub-tag-editor">
      <input
        ref="input" v-model="draft" type="text" class="kd-hub-tag-input" aria-label="新标签"
        :disabled="disabled || saving" placeholder="最多 24 个字符"
        @input="error = ''" @keydown.enter="save" @keydown.esc.stop="!$event.isComposing && cancel()" />
      <button type="button" class="kd-hub-tag-save" :disabled="saving || disabled" @click="save()">
        {{ saving ? '保存中…' : '保存' }}
      </button>
      <button type="button" :disabled="saving" @click="cancel">取消</button>
    </div>
    <div v-else class="kd-hub-tags-row">
      <button
        v-if="needsReview && !reviewing" ref="review" type="button" class="kd-hub-tag-review" :disabled="saving || disabled"
        @click="reviewing = true; error = ''">整理超限标签</button>
      <button v-else-if="!reviewing" ref="add" type="button" class="kd-hub-tag-add" :disabled="disabled || saving" @click="begin">＋ 标签</button>
      <span v-for="tag in tags" :key="tag" class="kd-hub-tag-pill" :class="{ removed: removed.includes(tag) }">
        <span>{{ tag }}</span>
        <button
          type="button" class="kd-hub-tag-rm" :disabled="disabled || saving" :aria-label="'移除标签 ' + tag"
          :aria-pressed="reviewing ? removed.includes(tag) : undefined"
          @click="reviewRemove(tag)">{{ removed.includes(tag) ? '↶' : '×' }}</button>
      </span>
    </div>
    <div v-if="reviewing" class="kd-hub-review">
      <span>点选要移除的标签。保留 {{ remaining.length }}/20 个，每个最多 24 字。</span>
      <button
        type="button" class="kd-hub-review-save"
        :disabled="saving || disabled || !removed.length || remaining.length > 20 || remaining.some(tooLong)"
        @click="persist(remaining)">移除 {{ removed.length }} 项并保存</button>
      <button class="kd-hub-review-cancel" type="button" :disabled="saving" @click="cancel">取消</button>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>

<style scoped>
.kd-hub-labels { min-width: 0; font-size: var(--text-xs); }
.kd-hub-tags-row, .kd-hub-tag-editor, .kd-hub-review {
  display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-1-5); padding: 3px;
}
.kd-hub-tags-row { max-height: 88px; overflow-y: auto; }
.kd-hub-tag-pill, .kd-hub-labels button, .kd-hub-tag-input {
  border: 1px solid var(--sv-line-strong); border-radius: var(--radius); background: var(--sv-surface);
  color: var(--sv-ink); font: inherit; padding-inline: var(--space-2);
}
.kd-hub-labels button { cursor: pointer; min-height: 36px; }
.kd-hub-labels button:disabled { cursor: default; opacity: .6; }
.kd-hub-tag-pill {
  display: inline-flex; align-items: center; max-width: 100%; padding-right: 0;
  overflow-wrap: anywhere; background: var(--sv-bg);
}
.kd-hub-labels .kd-hub-tag-rm {
  flex: none; min-width: 34px; min-height: 34px; padding: 0; border: 0;
  background: transparent; color: var(--sv-ink-dim); font-size: 1rem;
}
.kd-hub-tag-pill.removed > span { text-decoration: line-through; color: var(--sv-red); }
.kd-hub-tag-rm:hover { color: var(--sv-red); }
.kd-hub-labels .kd-hub-tag-add { border-style: dashed; color: var(--sv-pink-deep); }
.kd-hub-labels .kd-hub-tag-save { background: var(--sv-pink-deep); color: var(--sv-accent-fg); }
.kd-hub-tag-input { flex: 1 1 9rem; width: 100%; min-width: 0; min-height: 40px; font-size: var(--text-sm); }
.kd-hub-labels p { margin: var(--space-1) 0 0; color: var(--sv-red); overflow-wrap: anywhere; }
</style>
