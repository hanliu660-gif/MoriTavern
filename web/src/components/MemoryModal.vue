<script setup lang="ts">
import { useDraftExit } from '../composables/useDraftExit';
import ToolWindowHead from './reader/ToolWindowHead.vue';
import { defineAsyncComponent, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { useDialogFocus } from '../composables/useDialogFocus';
import { useSlidingIndicator } from '../composables/useSlidingIndicator';
import MemoryPanel from './MemoryPanel.vue';
import MemoryRules from './MemoryRules.vue';

const MemoryTablePanel = defineAsyncComponent(() => import('./MemoryTablePanel.vue'));
const CompactionPanel = defineAsyncComponent(() => import('./CompactionPanel.vue'));

const store = useAppStore();
const { currentCharacterId, currentSessionId } = storeToRefs(store);

const tabs = {
  entries: { label: '长期记忆', hint: '同一角色以后开新会话也能使用这些记忆。' },
  tables: { label: '记忆表格', hint: '用表格记录人物、物品等剧情状态。' },
  compaction: { label: '会话压缩', hint: '将本会话的早期消息整理成摘要，节省上下文。原文保留。' },
  rules: { label: '规则设置', hint: '规则对所有角色生效。压缩哪段对话、提取哪些记忆，仍可在各自的会话中操作。' },
};
type Tab = keyof typeof tabs;
const activeTab = ref<Tab>(currentCharacterId.value ? 'entries' : 'rules');
const tabsRef = ref<HTMLElement | null>(null);
const { thumbStyle, hasThumb } = useSlidingIndicator(tabsRef, () => activeTab.value, { selector: '.kd-mem-tab.active' });

const modalMask = ref<HTMLElement | null>(null);
const panel = ref<{ busy: boolean; dirty: boolean }>();
const leavePanel = useDraftExit('记忆与压缩', () => !!panel.value?.busy, () => !!panel.value?.dirty);
function changeTab(tab: Tab) {
  if (tab !== activeTab.value) void leavePanel(() => { activeTab.value = tab; });
}
function switchByKey(event: KeyboardEvent) {
  const order = Object.keys(tabs) as Tab[];
  const i = order.indexOf(activeTab.value);
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? order.length - 1
    : event.key === 'ArrowRight' ? (i + 1) % order.length
    : event.key === 'ArrowLeft' ? (i + order.length - 1) % order.length : -1;
  if (next < 0) return;
  event.preventDefault();
  const tab = order[next];
  if (tab !== activeTab.value) void leavePanel(() => {
    activeTab.value = tab;
    tabsRef.value?.querySelectorAll('button')[next]?.focus();
  });
}
function close() {
  void leavePanel(() => { store.memoryOpen = false; });
}
useDialogFocus(modalMask, close);
</script>

<template>
  <div ref="modalMask" class="sv-modal-mask" @click.self="close">
    <div class="sv-modal memory-modal" role="dialog" aria-modal="true" aria-label="记忆与压缩">
      <ToolWindowHead title="记忆与压缩" icon="brain" @close="close">
        <nav ref="tabsRef" class="kd-mem-tabs" :class="{ 'has-thumb': hasThumb }" role="tablist" aria-label="记忆与压缩" @keydown="switchByKey">
          <span class="sv-seg-thumb kd-mem-thumb" :style="thumbStyle" aria-hidden="true" />
          <button
            v-for="(tab, id) in tabs" :id="'memory-tab-' + id" :key="id"
            type="button" role="tab" class="kd-mem-tab" :class="{ active: activeTab === id }"
            :aria-selected="activeTab === id" aria-controls="memory-panel" :tabindex="activeTab === id ? 0 : -1"
            @click="changeTab(id)"
          >{{ tab.label }}</button>
        </nav>
      </ToolWindowHead>
      <div data-tour-dock></div>
      <div id="memory-panel" :key="activeTab" class="sv-modal-body" role="tabpanel" :aria-labelledby="'memory-tab-' + activeTab">
        <p class="sv-note">{{ tabs[activeTab].hint }}</p>
        <MemoryPanel
          v-if="activeTab === 'entries'"
          ref="panel"
          :character-id="currentCharacterId"
          :session-id="currentSessionId"
        />
        <MemoryTablePanel v-else-if="activeTab === 'tables'" ref="panel" :session-id="currentSessionId" />
        <CompactionPanel v-else-if="activeTab === 'compaction'" ref="panel" :session-id="currentSessionId" :open-rules="() => changeTab('rules')" />
        <MemoryRules v-else ref="panel" />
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
  min-width: 0;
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
  min-width: 0;
  white-space: nowrap;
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
@media (max-width: 767px) {
  .memory-modal :deep(.sv-modal-head) { flex-wrap: wrap; }
  .kd-mem-tabs { order: 1; flex: 1 0 100%; margin: 0; }
  .kd-mem-tab { flex: 1; padding-inline: 2px; min-height: 36px; }
}
</style>
