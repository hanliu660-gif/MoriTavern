<script setup lang="ts">
import { inject, onBeforeUnmount, onMounted, ref } from 'vue';
import { PLUGINS } from '../../extensions/bootstrap';
import { useDialogFocus } from '../../composables/useDialogFocus';
import Icon from '../reader/Icon.vue';
import PluginStudio from './studio/PluginStudio.vue';
import type { StudioHandle } from '../../extensions/studio-contract';

const bridge = inject(PLUGINS);
const editor = bridge?.editor;
const root = ref<HTMLElement | null>(null);
const studio = ref<StudioHandle>();
function back() { void bridge?.leaveEditor(); }
useDialogFocus(root, back);
onMounted(() => bridge?.mountEditor(studio.value));
onBeforeUnmount(() => bridge?.mountEditor(undefined));
</script>

<template>
  <div v-if="editor" class="sv-modal-mask studio-mask">
    <section ref="root" class="studio-room" role="dialog" aria-modal="true" aria-labelledby="ms-room" tabindex="-1">
      <header class="studio-nav">
        <button type="button" data-studio-back data-dialog-initial aria-label="返回扩展管理" @click="back">
          <Icon name="arrow-left" />
        </button>
        <h2 id="ms-room">制作插件</h2>
        <span>Mori Plugin API v1</span>
      </header>
      <PluginStudio ref="studio" :key="editor.host.libraryId" :host="editor.host" :initial="editor.initial" />
    </section>
  </div>
</template>

<style scoped>
.studio-mask { z-index: var(--z-modal); padding: 0; background: var(--sv-paper); }
.studio-room {
  box-sizing: border-box; display: flex; flex-direction: column; width: 100%; height: 100%; min-width: 0;
  padding: var(--safe-top, env(safe-area-inset-top)) var(--safe-right, env(safe-area-inset-right))
    var(--safe-bottom, env(safe-area-inset-bottom)) var(--safe-left, env(safe-area-inset-left));
  color: var(--sv-ink); background: var(--sv-paper); overflow: hidden;
}
.studio-nav { flex: 0 0 auto; display: flex; align-items: center; gap: 10px; min-height: 52px; padding: 0 16px 0 8px; border-bottom: 1px solid var(--sv-line); }
.studio-nav h2 { font-size: 1.1rem; margin: 0; font-weight: 650; }
.studio-nav span { font-size: .81rem; margin-inline-start: auto; color: var(--sv-ink); }
.studio-nav button {
  display: grid; place-items: center; min-height: 44px; min-width: 44px;
  border: 1px solid transparent; border-radius: var(--radius, 10px); background: transparent; color: inherit; cursor: pointer;
}
.studio-nav button:is(:hover,:focus-visible) { background: var(--sv-surface); border-color: var(--sv-line-strong); }
@media (max-width: 329px) { .studio-nav span { display: none; } }
.studio-nav :deep(.icon) { fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
</style>
