<script setup lang="ts">
import { computed } from 'vue';
import type { PanelSpec, UiPresentation } from '../../../extensions/contract';
import { availableButtons, distinctButtons, imageOf } from '../../../extensions/presentation/appearance';

const props = defineProps<{ item: UiPresentation; dialog?: PanelSpec; surface?: boolean }>();
const emit = defineEmits<{ action: [id: string] }>();
const panels = computed(() => (props.dialog ? [props.dialog] : props.item.view.panels).map(panel => ({
  id: panel.id, title: panel.title, text: panel.text, image: imageOf(props.item, panel.image),
  buttons: distinctButtons(panel.buttons ?? []),
})));
const actions = computed(() => {
  if (props.dialog) return [];
  // 工作台预览与扩展管理保留所有入口。实际面板只展现面板及通用按钮，快捷入口留在快捷栏。
  return props.surface ? distinctButtons(props.item.view.buttons) : availableButtons(props.item);
});
</script>

<template>
  <div class="mp-content">
    <section v-for="panel of panels" :key="panel.id" class="mp-page">
      <h3 v-if="!dialog && (!surface || panels.length > 1 || panel.title !== item.name)">{{ panel.title }}</h3>
      <img v-if="panel.image" :src="panel.image" :alt="panel.title" loading="lazy" decoding="async" />
      <p v-if="panel.text" dir="auto">{{ panel.text }}</p>
      <div v-if="panel.buttons.length" class="mp-buttons">
        <button
          v-for="action of panel.buttons" :key="action.id" type="button" :data-mori-action="action.id"
          @click="emit('action', action.id)">{{ action.label }}</button>
      </div>
    </section>
    <div v-if="actions.length" class="mp-buttons mp-global">
      <button
        v-for="action of actions" :key="action.id" type="button" :data-mori-action="action.id"
        @click="emit('action', action.id)">{{ action.label }}</button>
    </div>
  </div>
</template>

<style scoped>
.mp-content { min-width: 0; color: var(--mp-text, var(--sv-ink)); overflow-wrap: anywhere; font-family: var(--mp-font, var(--font-body)); }
.mp-page { display: grid; gap: .8rem; grid-template-columns: minmax(0, 1fr); }
.mp-page + .mp-page, .mp-page + .mp-global { margin-top: 1.2rem; border-top: 1px solid color-mix(in srgb, currentColor 20%, transparent); padding-top: 1.2rem; }
.mp-page h3 { color: var(--mp-accent, var(--sv-ink)); font-size: 1.1rem; font-weight: 650; line-height: 1.45; margin: 0; }
.mp-page p { margin: 0; line-height: 1.8; white-space: pre-wrap; unicode-bidi: plaintext; }
.mp-page img { display: block; max-width: 100%; max-height: min(40dvh, 360px); object-fit: contain; border-radius: var(--mp-radius, 8px); }
.mp-buttons { display: flex; flex-wrap: wrap; align-items: stretch; gap: .55rem; min-width: 0; }
.mp-buttons button {
  cursor: pointer; font: inherit; font-weight: 600; line-height: 1.4; white-space: normal;
  min-width: 0; max-width: 100%; min-height: 44px; padding: .55rem 1.1rem; overflow-wrap: anywhere;
  border: 1px solid transparent; border-radius: var(--mp-radius, 12px);
  background-color: var(--mp-button, var(--sv-ink)); color: var(--mp-button-text, var(--sv-white));
}
.mp-buttons button:focus-visible { outline: 2px solid var(--mp-accent, var(--sv-ink)); outline-offset: 3px; }
.mp-buttons button:hover { text-decoration: underline; text-underline-offset: .22em; }
</style>
