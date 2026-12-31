<script setup lang="ts">
import { computed, ref } from 'vue';
import { useDialogFocus } from '../../../composables/useDialogFocus';
import { closePluginSurface, pluginSurface } from '../../../extensions/presentation/ui';
import PluginContent from './PluginContent.vue';

const page = computed(pluginSurface);
const root = ref<HTMLElement | null>(null);
useDialogFocus(root, closePluginSurface);
</script>

<template>
  <div v-if="page" :key="page.key" class="sv-modal-mask mp-mask" @click.self="closePluginSurface">
    <section
      ref="root" class="sv-modal mp-surface" role="dialog" aria-modal="true" tabindex="-1"
      aria-labelledby="mp-title">
      <header class="sv-modal-head mp-heading">
        <div class="mp-label">
          <div>扩展插件<span v-if="page.dialog && page.dialog.title !== page.item.name"> · {{ page.item.name }}</span></div>
          <h2 id="mp-title">{{ page.dialog?.title || page.item.name }}</h2>
        </div>
        <button type="button" data-dialog-initial aria-label="关闭插件窗口" @click="closePluginSurface">关闭</button>
      </header>
      <div class="sv-modal-body mp-body">
        <PluginContent surface :item="page.item" :dialog="page.dialog" @action="page.action" />
      </div>
    </section>
  </div>
</template>

<style scoped>
.sv-modal-mask.mp-mask {
  z-index: calc(var(--z-modal) + 1);
  align-items: center;
  justify-content: center;
  box-sizing: border-box;
  padding: calc(var(--safe-top, 0px) + 1rem) max(.75rem, var(--safe-right, env(safe-area-inset-right, 0px)))
    calc(var(--safe-bottom, 0px) + 1rem) max(.75rem, var(--safe-left, env(safe-area-inset-left, 0px)));
}
.mp-mask > .sv-modal.mp-surface {
  box-sizing: border-box;
  width: min(36rem, 100%);
  max-width: 100%;
  min-width: 0;
  height: auto;
  max-height: min(86dvh, 100%);
  padding: 0;
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--mp-radius, 16px);
  color: var(--sv-ink);
  font-family: var(--mp-font, var(--font-body));
}
.mp-heading { align-items: center; gap: .8rem; flex: none; min-height: 3.5rem; }
.mp-label { min-width: 0; line-height: 1.45; overflow-wrap: anywhere; }
.mp-label div { font-size: .8rem; color: var(--sv-ink-dim); }
.mp-label h2, .mp-label div { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; }
.mp-label h2 { margin-top: .2em; font-size: 1.12rem; line-height: 1.45; }
.mp-heading button {
  flex: none; min-height: 44px; min-width: 52px; font: inherit; background: transparent; border: 0;
  color: var(--sv-ink); cursor: pointer; border-radius: 8px;
}
.mp-heading button:hover { background: var(--sv-pink-light); }
.mp-heading button:focus-visible { outline: 2px solid var(--sv-ink); outline-offset: 1px; }
.mp-body { flex: 1 1 auto; min-height: 0; overscroll-behavior: contain; }
</style>
