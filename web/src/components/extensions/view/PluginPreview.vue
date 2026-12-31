<script setup lang="ts">
import { computed, ref } from 'vue';
import type { UiPresentation } from '../../../extensions/contract';
import { paletteVars } from '../../../extensions/presentation/appearance';
import PluginContent from './PluginContent.vue';

const props = withDefaults(defineProps<{ item: UiPresentation; dark?: boolean }>(), { dark: undefined });
const emit = defineEmits<{ action: [id: string] }>();
const localDark = ref(false);
const isDark = computed(() => props.dark ?? localDark.value);
// 只有按钮或面板时也在本地模拟明暗，不继承正在使用的插件主题。
const styles = computed(() => ({
  '--mp-bg': isDark.value ? '#191c22' : '#f5f6f8',
  '--mp-surface': isDark.value ? '#252934' : '#ffffff',
  '--mp-text': isDark.value ? '#f5f6f8' : '#191c22',
  '--mp-accent': isDark.value ? '#cadbf9' : '#244370',
  '--mp-button': isDark.value ? '#cadbf9' : '#244370',
  '--mp-button-text': isDark.value ? '#191c22' : '#ffffff',
  '--mp-font': 'system-ui, sans-serif', '--mp-radius': '12px',
  '--mp-image': 'none', '--mp-decoration': 'none',
  ...paletteVars(props.item, isDark.value),
}));
const hasActions = computed(() => {
  const { panels, shortcuts, buttons } = props.item.view;
  return Boolean(panels.length || shortcuts.length || buttons.length);
});
</script>

<template>
  <section class="mp-preview" :aria-label="item.name + '预览'">
    <button
      v-if="item.view.theme && dark === undefined" type="button" class="mp-toggle"
      data-mori-preview-toggle @click="localDark = !localDark">{{ isDark ? '预览日间' : '预览夜间' }}</button>
    <div class="mp-sample" data-mori-sample :style="styles">
      <article v-if="item.view.theme" class="mp-scene">
        <h3>雨过山林</h3>
        <p>檐角滴下最后一颗水珠。你合上书，听见山路上响起了熟悉的铃声。</p>
        <span aria-hidden="true">下一页</span>
      </article>
      <PluginContent v-if="hasActions" :item="item" @action="emit('action', $event)" />
      <p v-else-if="!item.view.theme" class="mp-empty">本次运行未声明面板、按钮或主题。可换个事件再预览。</p>
    </div>
  </section>
</template>

<style scoped>
.mp-preview { display: grid; gap: .6rem; min-width: 0; grid-template-columns: minmax(0, 1fr); }
.mp-sample {
  border-radius: var(--mp-radius, 12px); color: var(--mp-text, var(--sv-ink)); background-color: var(--mp-bg, var(--sv-paper));
  background-image: var(--mp-image, none); font-family: var(--mp-font, var(--font-body)); padding: clamp(.85rem, 4%, 2rem);
  overflow-wrap: anywhere;
}
.mp-toggle {
  min-height: 40px; padding: .35rem .75rem; justify-self: end; cursor: pointer;
  background: transparent; border: 1px solid var(--sv-line-strong); color: var(--sv-ink); border-radius: 10px;
}
.mp-toggle:focus-visible { outline-offset: 2px; outline: 2px solid currentColor; }
.mp-scene { padding: .95rem; border-radius: var(--mp-radius, 8px); background-color: var(--mp-surface, var(--sv-white));
  background-image: var(--mp-decoration, none); background-repeat: no-repeat; background-position: right top; background-size: 3.6rem auto; }
.mp-scene + * { margin-top: 1.2rem; }
.mp-scene h3 { margin: 0; font-size: 1.27rem; line-height: 1.45; color: var(--mp-accent, var(--sv-ink)); }
.mp-scene p { margin-block: .8rem 1.05rem; font-size: 1rem; line-height: 1.9; }
.mp-scene span { display: inline-block; padding: .5rem 1rem; background: var(--mp-button, var(--sv-ink)); color: var(--mp-button-text, var(--sv-white)); border-radius: var(--mp-radius, 12px); }
.mp-empty { margin: 0; }
</style>
