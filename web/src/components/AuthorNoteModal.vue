<script setup lang="ts">
import { useDraftExit } from '../composables/useDraftExit';
import ToolWindowHead from './reader/ToolWindowHead.vue';
// 会话级作者注(Author's Note)设置弹窗:支持启停、位置(聊天流深度 / 主提示词槽位)、深度、角色、频率与正文。
import { ref, watch } from 'vue';
import * as api from '../api';
import { useDialogFocus } from '../composables/useDialogFocus';

const props = defineProps<{
  open: boolean;
  sessionId: string | null;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

const modalMask = ref<HTMLElement | null>(null);

const loading = ref(false);
const saving = ref(false);
const feedback = ref('');
const feedbackErr = ref(false);
const draft = ref<api.AuthorNoteConfig>({
  enabled: false,
  content: '',
  depth: 4,
  role: 'system',
  interval: 1,
  position: 'in_chat',
});

let saved = JSON.stringify(draft.value);
const leave = useDraftExit('作者注', () => saving.value, () => saved !== JSON.stringify(draft.value));
const close = () => { void leave(() => emit('close')); };
useDialogFocus(modalMask, close);

async function loadNote(): Promise<void> {
  if (!props.sessionId) return;
  loading.value = true;
  feedback.value = '';
  try {
    draft.value = await api.getAuthorNote(props.sessionId);
    saved = JSON.stringify(draft.value);
  } catch (e) {
    feedback.value = `加载作者注失败：${(e as Error).message}`;
    feedbackErr.value = true;
  } finally {
    loading.value = false;
  }
}

async function saveNow(): Promise<void> {
  if (!props.sessionId || saving.value) return;
  saving.value = true;
  feedback.value = '';
  feedbackErr.value = false;
  try {
    const submitted = JSON.stringify(draft.value);
    const result = await api.saveAuthorNote(props.sessionId, draft.value);
    saved = JSON.stringify(result);
    if (JSON.stringify(draft.value) === submitted) draft.value = result;
    feedback.value = '作者注已保存';
    setTimeout(() => {
      if (feedback.value === '作者注已保存') feedback.value = '';
    }, 2200);
  } catch (e) {
    feedback.value = `保存失败：${(e as Error).message}`;
    feedbackErr.value = true;
  } finally {
    saving.value = false;
  }
}

watch(
  () => [props.open, props.sessionId] as const,
  ([isOpen, sid]) => {
    if (isOpen && sid) {
      void loadNote();
    }
  },
  { immediate: true },
);
</script>

<template>
  <div v-if="props.open" ref="modalMask" class="sv-modal-mask" role="dialog" aria-modal="true" aria-label="作者注设置" @click.self="close">
    <div class="sv-modal an-modal">
      <ToolWindowHead title="会话作者注（Author's Note）" icon="feather" reader-title="作者注" :disabled="saving" @close="close" />
      <div class="sv-modal-body sv-stack">
        <p class="sv-note">仅对当前会话生效，支持酒馆宏与条件分支。适合控制本场戏的文风、伏笔与节奏。</p>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">状态</label>
          <button
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': draft.enabled }"
            @click="draft.enabled = !draft.enabled"
          >
            {{ draft.enabled ? '已启用' : '已关闭' }}
          </button>
          <label class="sv-inp-tag">位置</label>
          <select v-model="draft.position" class="sv-select">
            <option value="in_chat">聊天流深度（In-chat）</option>
            <option value="in_prompt">主提示词槽位（In-prompt）</option>
          </select>
        </div>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">角色</label>
          <select v-model="draft.role" class="sv-select">
            <option value="system">系统提示词</option>
            <option value="user">用户</option>
            <option value="assistant">角色</option>
          </select>
          <label class="sv-inp-tag">深度</label>
          <input
            v-model.number="draft.depth"
            type="number"
            min="0"
            max="999"
            class="sv-input inject-num"
            :disabled="draft.position !== 'in_chat'"
          />
          <label class="sv-inp-tag">频率</label>
          <input v-model.number="draft.interval" type="number" min="0" max="99" class="sv-input inject-num" />
        </div>
        <textarea
          v-model="draft.content"
          rows="6"
          class="sv-input"
          placeholder="例如：[Author's Note：保持冷峻克制的古风叙事，注重人物微表情描写]"
          spellcheck="false"
        />
        <div v-if="feedback" class="sv-feedback" :class="feedbackErr ? 'err' : 'ok'">{{ feedback }}</div>
      </div>
      <div class="sv-modal-foot">
        <button type="button" class="sv-btn ghost" @click="close">关闭</button>
        <button type="button" class="sv-btn primary" :disabled="loading || saving || !props.sessionId" @click="saveNow">
          {{ saving ? '保存中…' : '保存作者注' }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.an-modal {
  max-width: 560px;
  width: 92vw;
}
</style>
