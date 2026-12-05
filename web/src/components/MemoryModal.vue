<script setup lang="ts">
// 记忆库弹窗：顶部滑移胶囊切换「长期记忆」、「记忆表格（Phase 3.1）」与「会话压缩」。
import { defineAsyncComponent, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { useSlidingIndicator } from '../composables/useSlidingIndicator';
import MemoryPanel from './MemoryPanel.vue';

const MemoryTablePanel = defineAsyncComponent(() => import('./MemoryTablePanel.vue'));
const CompactionPanel = defineAsyncComponent(() => import('./CompactionPanel.vue'));

const store = useAppStore();
const { currentCharacterId, currentSessionId } = storeToRefs(store);

const activeTab = ref<'entries' | 'tables' | 'compaction'>('entries');
const tabsRef = ref<HTMLElement | null>(null);
const { thumbStyle, hasThumb } = useSlidingIndicator(tabsRef, () => activeTab.value, { selector: '.kd-mem-tab.active' });

const modalMask = ref<HTMLElement | null>(null);
function close(): void {
  store.memoryOpen = false;
}
useDialogFocus(modalMask, close);
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal memory-modal">
      <div class="sv-modal-head">
        <h2 class="flex items-center gap-2">
          <span class="sv-supreme pink" /> 记忆库
        </h2>
        <nav ref="tabsRef" class="kd-mem-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist">
          <span class="sv-seg-thumb kd-mem-thumb" :style="thumbStyle" aria-hidden="true" />
          <button
            type="button"
            class="kd-mem-tab"
            :class="{ active: activeTab === 'entries' }"
            @click="activeTab = 'entries'"
          >长期记忆</button>
          <button
            type="button"
            class="kd-mem-tab"
            :class="{ active: activeTab === 'tables' }"
            @click="activeTab = 'tables'"
          >记忆表格</button>
          <button
            type="button"
            class="kd-mem-tab"
            :class="{ active: activeTab === 'compaction' }"
            @click="activeTab = 'compaction'"
          >会话压缩</button>
        </nav>
        <button class="sv-btn ghost sv-btn-square" @click="close">✕</button>
      </div>
      <div class="sv-modal-body">
        <MemoryPanel
          v-if="activeTab === 'entries'"
          :character-id="currentCharacterId"
          :session-id="currentSessionId"
        />
        <MemoryTablePanel v-else-if="activeTab === 'tables'" :session-id="currentSessionId" />
        <CompactionPanel v-else :session-id="currentSessionId" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.memory-modal {
  width: min(820px, calc(100vw - 48px));
  max-height: min(88vh, 760px);
}
@media (max-width: 767px) {
  .memory-modal {
    width: 100%;
    max-height: none;
  }
}
.kd-mem-tabs {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: var(--space-1);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
  margin-left: auto;
  margin-right: var(--space-2);
}
.kd-mem-thumb {
  border-radius: 999px;
  background: var(--sv-pink-deep);
}
.kd-mem-tab {
  position: relative;
  z-index: 1;
  padding: var(--space-1) var(--space-2-5);
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
  transition: color var(--dur-fast) var(--ease-standard);
}
.kd-mem-tab.active {
  color: var(--sv-accent-fg);
}
.kd-mem-tabs:not(.has-thumb) .kd-mem-tab.active {
  background: var(--sv-pink-deep);
}
</style>
