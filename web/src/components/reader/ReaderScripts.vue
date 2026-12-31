<script setup lang="ts">
import { computed } from 'vue';
import { useAppStore } from '../../store';
import { safeModeActive } from '../../composables/useSafeMode';
import { activateScriptShortcut, availableShortcuts, type ScriptShortcut } from '../../composables/scriptShortcuts';
import { useCardScriptButtons } from '../../utils/cardScriptButtons';
import { usePanelList } from './useReaderScriptPanels';
import Icon from './Icon.vue';

const emit = defineEmits<{ open: [id: string]; close: [] }>();
const store = useAppStore();
const { panels, loading, failed } = usePanelList();
const buttons = useCardScriptButtons();
const entries = computed(() => availableShortcuts(panels.value, buttons.value, store.currentScriptAuthorized, safeModeActive.value));
const source = { character: '当前角色', global: '全局', preset: '当前预设' };
async function show(entry: ScriptShortcut) {
  const current = () => !store.chatUnavailable && entries.value.includes(entry);
  if (!current()) return;
  await activateScriptShortcut(entry, current);
  if (entry.panel && current()) emit('close');
}
</script>

<template>
  <p v-if="safeModeActive" class="tip">安全模式已暂停脚本。</p>
  <p v-else-if="loading" class="tip">正在读取可用脚本…</p>
  <p v-else-if="failed" class="tip">部分脚本暂时无法读取。</p>
  <p v-else-if="!entries.length" class="tip">当前没有可用的脚本操作。启用全局、预设或已授权角色的脚本后，会显示在这里。</p>
  <button v-for="entry in entries" :key="entry.key" class="row option" :disabled="store.chatUnavailable" @click="show(entry)">
    <Icon name="puzzle" /><span class="names"><b>{{ entry.label }}</b><small>{{ entry.panel ? source[entry.panel.scope] : '当前角色' }} · {{ entry.mvu === 'unavailable' ? '需要外部插件' : entry.title }}</small></span>
    <Icon v-if="entry.panel" name="chevron-right" />
  </button>
  <button class="outline full" data-entry="scripts" @click="emit('open','scripts')"><Icon name="code-xml" />正则与脚本</button>
</template>
