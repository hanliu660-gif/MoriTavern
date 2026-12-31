<script setup lang="ts">
// 选择新的开场时，保留已有剧情和用户编辑过的开场。
import { ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { canReplaceGreeting, pickChatGreeting } from '../stores/chatGreeting';

const props = defineProps<{
  /** 已有剧情时，两种入口都保留原会话。 */
  mode: 'new' | 'switch';
}>();
const emit = defineEmits<{ (e: 'close'): void }>();

const store = useAppStore();
const { currentGreetings } = storeToRefs(store);

const modalMask = ref<HTMLElement | null>(null);
useDialogFocus(modalMask, () => emit('close'));

const busy = ref(false);
const targetId = store.currentSessionId;
const targetRevision = store.chatRevision;
const targetCharacter = store.currentCharacterId;
async function pickGreeting(index: number): Promise<void> {
  if (busy.value || store.chatRevision !== targetRevision || store.currentSessionId !== targetId ||
      store.currentCharacterId !== targetCharacter) return;
  busy.value = true;
  try {
    if (await pickChatGreeting(store, index, props.mode)) emit('close');
  } finally { busy.value = false; }
}
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="emit('close')">
    <div
      class="sv-modal sm"
      role="dialog"
      aria-modal="true"
      aria-labelledby="sv-greeting-title"
      tabindex="-1"
    >
      <div class="sv-modal-head">
        <h2 id="sv-greeting-title" class="flex items-center gap-2">
          <span class="sv-supreme pink-deep" />
          {{ mode === 'new' ? '选择开场 · 新建会话' : '更换开场' }}
        </h2>
        <button type="button" class="sv-btn ghost sv-btn-square" aria-label="关闭" @click="emit('close')">✕</button>
      </div>
      <div class="sv-modal-body">
        <p class="sv-note sv-mb12">
          {{ mode === 'new' || !canReplaceGreeting(store.messages, currentGreetings)
            ? '保留原剧情和分支，用所选开场新建会话。'
            : '确认后更换当前会话的开场，其他会话保持不变。' }}
        </p>
        <div class="sv-datalist">
          <button
            v-for="(g, i) in currentGreetings"
            :key="i"
            type="button"
            class="sv-data-row sv-greet-row"
            :disabled="busy || store.generating || store.chatUnavailable"
            @click="pickGreeting(i)"
          >
            <div class="info">
              <b>
                {{ i === 0 ? '主开场' : `备用 ${i}` }}
                <span v-if="i === 0" class="sv-tag sv-tag-on">默认</span>
              </b>
              <span class="preview">{{ g }}</span>
            </div>
          </button>
        </div>
      </div>
      <div class="sv-modal-foot">
        <button class="sv-btn ghost" @click="emit('close')">取消</button>
      </div>
    </div>
  </div>
</template>
