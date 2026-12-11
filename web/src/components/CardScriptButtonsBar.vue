<script setup lang="ts">
// 卡级/全局脚本按钮栏（C9 + Route B）：展示角色卡 tavern_helper 静态/动态按钮，
// 以及带独立控制面板的全局/预设酒馆脚本入口按钮；两者皆空时自动隐藏不占位。
import { computed } from 'vue';
import { openScriptPanel, type ScriptPanelTarget } from '../composables/useGlobalTavernScripts';
import { triggerCardScriptButton, useCardScriptButtons } from '../utils/cardScriptButtons';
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
const visibleCardButtons = computed(() =>
  props.showCardButtons && !(qb.config.value.enabled && qb.config.value.includeCardScripts)
    ? buttons.value
    : [],
);
const showStandalone = computed(
  () => visibleCardButtons.value.length > 0 || props.panelScripts.length > 0,
);
</script>

<template>
  <div v-if="showStandalone" class="kd-script-buttons" role="toolbar" aria-label="酒馆脚本工具栏">
    <span class="kd-script-buttons-label">脚本</span>
    <button
      v-for="panel in props.panelScripts"
      :key="`panel:${panel.id}`"
      type="button"
      class="sv-btn ghost sv-btn-sm kd-script-btn"
      :title="`打开「${panel.name}」独立控制面板`"
      @click="openScriptPanel(panel)"
    >
      面板 · {{ panel.name }}
    </button>
    <button
      v-for="btn in visibleCardButtons"
      :key="btn.name"
      type="button"
      class="sv-btn ghost sv-btn-sm kd-script-btn"
      :title="btn.scriptName ? `${btn.scriptName} · ${btn.name}` : btn.name"
      @click="triggerCardScriptButton(btn.name)"
    >
      {{ btn.name }}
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
