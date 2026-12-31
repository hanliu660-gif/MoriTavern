<script setup lang="ts">
import ScriptPanelIcon from './ScriptPanelIcon.vue';
// 卡级/全局脚本按钮栏（C9 + Route B）：展示角色卡 tavern_helper 静态/动态按钮，
// 以及带独立控制面板的全局/预设酒馆脚本入口按钮；两者皆空时自动隐藏不占位。
import { computed } from 'vue';
import type { ScriptPanelTarget } from '../composables/useGlobalTavernScripts';
import { useCardScriptButtons } from '../utils/cardScriptButtons';
import { safeModeActive } from '../composables/useSafeMode';
import { activateScriptShortcut, availableShortcuts } from '../composables/scriptShortcuts';
import { useQuickBar } from '../utils/quickBar';

const props = withDefaults(
  defineProps<{
    panelScripts?: ScriptPanelTarget[];
    showCardButtons?: boolean;
  }>(),
  {
    panelScripts: () => [],
    showCardButtons: true,
  },
);

const buttons = useCardScriptButtons();
const qb = useQuickBar();
const entries = computed(() =>
  qb.config.value.enabled && qb.config.value.includeCardScripts
    ? []
    : availableShortcuts(props.panelScripts, buttons.value, props.showCardButtons, safeModeActive.value),
);
</script>

<template>
  <div v-if="entries.length" class="kd-script-buttons" role="toolbar" aria-label="酒馆脚本工具栏">
    <span class="kd-script-buttons-label">脚本</span>
    <button
      v-for="entry in entries"
      :key="entry.key"
      type="button"
      class="sv-btn ghost sv-btn-sm kd-script-btn"
      :title="entry.title"
      @click="activateScriptShortcut(entry, () => entries.includes(entry))"
    >
      <ScriptPanelIcon :icon="entry.panel?.icon" />
      {{ entry.label }}
    </button>
  </div>
</template>

<style scoped>
.kd-script-buttons {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1-5) var(--space-3);
  border-top: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface);
}
.kd-script-buttons-label {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  user-select: none;
}
.kd-script-btn {
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
