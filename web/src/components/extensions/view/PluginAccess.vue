<script setup lang="ts">
import { computed } from 'vue';
import { pluginAccess } from '../../../extensions/presentation/ui';

const props = defineProps<{ id: string }>();
const access = computed(() => pluginAccess(props.id));
</script>

<template>
  <div v-if="access" class="mp-access" role="group" aria-label="插件操作">
    <button
      v-if="access.panels" type="button" data-mori-panels aria-haspopup="dialog"
      @click="access.open">打开面板<span v-if="access.panels > 1">（{{ access.panels }}）</span></button>
    <button
      v-for="action in access.actions" :key="action.id" :data-mori-action="action.id"
      type="button" @click="action.invoke">{{ action.label }}</button>
  </div>
</template>

<style scoped>
.mp-access { display: flex; flex-wrap: wrap; align-items: stretch; gap: .5rem; min-width: 0; }
.mp-access button {
  max-width: 100%; min-width: 0; min-height: 44px; padding: .5rem .9rem; border: 1px solid var(--sv-line-strong);
  background: var(--sv-surface); color: var(--sv-ink); border-radius: var(--mp-radius, 10px); cursor: pointer;
  font: inherit; font-weight: 600; line-height: 1.4; white-space: normal; overflow-wrap: anywhere;
}
.mp-access button[data-mori-panels] {
  color: var(--mp-button-text, var(--sv-white)); background: var(--mp-button, var(--sv-ink)); border-color: transparent;
}
.mp-access button:hover { text-decoration: underline; text-underline-offset: .22em; }
.mp-access button:focus-visible { outline: 2px solid var(--sv-ink); outline-offset: 3px; }
</style>
