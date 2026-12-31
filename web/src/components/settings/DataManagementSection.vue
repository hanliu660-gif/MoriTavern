<script setup lang="ts">
import { ref, watch } from 'vue';
import { useSlidingIndicator } from '../../composables/useSlidingIndicator';
import { useTabDirection } from '../../composables/useTabDirection';
import { dataTabs, type DataTab } from './settingsRoutes';
import LibraryBackup from './LibraryBackup.vue';
import StorageUsage from './StorageUsage.vue';
import { useAppStore } from '../../store';

const props = withDefaults(defineProps<{ show?: boolean; reader?: boolean; tab?: DataTab }>(), {
  show: true, reader: false, tab: 'data',
});
const store = useAppStore();
const nav = ref<HTMLElement | null>(null);
const { hasThumb, thumbStyle } = useSlidingIndicator(nav, () => props.tab, {
  selector: 'button[aria-pressed="true"]',
});
const direction = useTabDirection(() => props.tab, Object.keys(dataTabs) as DataTab[], () => props.show);
const visited = ref(new Set<DataTab>());
watch(() => [props.tab, props.show] as const, ([tab, show]) => {
  if (show) visited.value.add(tab);
}, { immediate: true });

function openFiles(target: 'characterHubOpen' | 'importBundleOpen') {
  if (target === 'characterHubOpen') {
    if (!store.currentCharacterId) return;
    store.openCharacterHub(store.currentCharacterId);
  }
  store.openPanelFromSettings(target, props.reader ? 'reader' : 'data', 'transfer', true);
}
</script>

<template>
  <div v-show="show" class="sv-field local-content">
    <div ref="nav" class="data-nav" :class="{ sliding: hasThumb }" role="group" aria-label="数据与备份">
      <button
        v-for="(label, key) in dataTabs" :key="key" type="button"
        :aria-pressed="tab === key" @click="tab !== key && store.openSettingsAt(key)">
        {{ label }}
      </button>
      <span class="data-thumb" :style="thumbStyle" aria-hidden="true" />
    </div>
    <div v-show="tab === 'data'" class="data-pane" :class="direction">
      <LibraryBackup v-if="visited.has('data')" :show="show && tab === 'data'" />
    </div>
    <div v-show="tab === 'sync'" class="data-pane" :class="direction">
      <slot name="sync" :visible="show && tab === 'sync'" />
    </div>
    <div v-show="tab === 'storage'" class="data-pane" :class="direction">
      <StorageUsage v-if="visited.has('storage')" :show="show && tab === 'storage'" />
      <slot name="local" :visible="show && tab === 'storage'" />
    </div>
    <div v-if="tab === 'transfer'" class="data-pane" :class="direction">
      <button type="button" class="file-link" @click="openFiles('importBundleOpen')">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 7h17m-5-5 5 5-5 5M21 17H4m5 5-5-5 5-5" /></svg>
        <span><b>导入导出中心</b><small>管理角色卡、世界书、预设和配置包</small></span>
        <svg class="caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
      </button>
      <button
        type="button" class="file-link"
        :disabled="!store.currentCharacterId" @click="openFiles('characterHubOpen')"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 19V5a2 2 0 0 1 2-2h13v14H6a2 2 0 0 0 0 4h13v-4M9 3v8l2.5-2 2.5 2V3" /></svg>
        <span><b>会话存档</b><small>{{ store.currentCharacterId ? '去角色档案选择会话，导入或导出聊天' : '先选择角色，再到角色档案管理会话' }}</small></span>
        <svg class="caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
      </button>
      <button class="file-link" type="button" @click="store.openSettingsAt('data')">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4" /></svg>
        <span><b>前往本机备份</b><small>查看当前可用的备份与恢复操作。旧版 JSON 请使用导入导出中心。</small></span>
        <svg class="caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
      </button>
    </div>
  </div>
</template>

<style scoped>
.local-content { container-type: inline-size; line-height: 1.6; color: var(--sv-ink); }
.data-nav { position: relative; display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 4px; border-bottom: 1px solid var(--sv-line); margin-bottom: var(--space-4); }
.data-nav button { border-radius: 0; transition: color var(--dur-tab-ink); justify-content: center; min-height: 44px; padding: 4px 0; font-size: 14px; color: var(--sv-ink-soft); border-bottom: 2px solid transparent; background: transparent; }
.data-nav button[aria-pressed="true"] { color: var(--sv-pink-deep); font-weight: 700; border-bottom-color: currentColor; }
.data-nav.sliding button[aria-pressed="true"] { border-color: transparent; }
.data-thumb {
  position: absolute; top: 0; left: 0; pointer-events: none;
  border-bottom: 2px solid var(--sv-pink-deep);
  border-radius: 0;
  transition-property: none;
}
@media (prefers-reduced-motion: no-preference) {
  .data-thumb { transition: transform var(--dur-tab-slide) cubic-bezier(.2,.8,.24,1), width var(--dur-tab-slide) var(--ease-out), height var(--dur-tab-slide) var(--ease-out); }
}
.data-pane { display: flex; flex-direction: column; gap: inherit; min-width: 0; }
/* 原生详情折叠支持自动高度时，清单展开和收回都有过渡。 */
@supports (interpolate-size: allow-keywords) and selector(details::details-content) {
  @media (prefers-reduced-motion: no-preference) {
    .data-pane :deep(details::details-content) {
      interpolate-size: allow-keywords;
      overflow: clip;
      height: 0;
      transition: height var(--dur-pane) var(--ease-out), content-visibility var(--dur-pane) allow-discrete;
    }
    .data-pane :deep(details[open]::details-content) { height: auto; }
    html[data-motion="reduced"] .data-pane :deep(details::details-content) { transition: none; }
  }
}
@container (max-width: 272px) { .data-nav { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
p { font-size: 14px; color: var(--sv-ink-soft); line-height: 1.7; margin: 0; }
svg { flex: none; width: 21px; height: 21px; stroke: currentColor; fill: none; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
button { display: flex; width: 100%; align-items: center; border: none; cursor: pointer; font: inherit; }
button:disabled { cursor: default; opacity: .65; }
.file-link { color: var(--sv-pink-deep); padding: var(--space-3) 0; text-align: left; gap: var(--space-4); background: none; min-height: 84px; border-bottom: 1px solid var(--sv-line); }
.file-link span { flex: 1; min-width: 0; }
.file-link b { color: var(--sv-ink); font-size: 16px; font-weight: 600; }
.file-link small { display: block; margin-top: var(--space-1); color: var(--sv-ink-dim); font-size: 13px; line-height: 1.6; }
.file-link .caret { width: 17px; color: var(--sv-ink-dim); }
.file-link:enabled:hover b { color: var(--sv-pink-deep); }
button:focus-visible { outline: 2px solid var(--sv-pink-deep); outline-offset: 3px; }
</style>
