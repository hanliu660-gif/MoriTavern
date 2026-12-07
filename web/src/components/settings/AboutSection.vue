<script setup lang="ts">
// 设置区：关于与教程（聚焦新手启航向导与场景速查手册；版本检查与 OTA 更新已独立至「版本与更新」）
import { useAppStore } from '../../store';
import { ABOUT_SECTIONS, aboutSectionLines, type AboutSectionCopy } from '../../utils/tutorialCopy';

const store = useAppStore();

const props = withDefaults(
  defineProps<{
    show?: boolean;
  }>(),
  {
    show: true,
  },
);

function jumpTo(section: AboutSectionCopy): void {
  const nav = section.nav;
  if (!nav) return;
  if (nav.kind === 'panel') {
    store.openSettingsPanel(nav.panel);
  } else {
    store.openSettingsAt(nav.section);
  }
}
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme blue" /> 新手引导与速查手册</div>

    <div class="sv-data-row about-block">
      <div class="info">
        <b>新手启航向导</b>
        <span>60 秒完成配色选择、主/副模型配置、局域网搬家与核心玩法速览；可随时重新走一遍。</span>
      </div>
      <div class="about-head-btns">
        <button
          type="button"
          class="sv-btn primary sv-btn-sm shrink-0 whitespace-nowrap"
          @click="store.onboardingOpen = true"
        >
          重新打开新手引导
        </button>
        <button
          type="button"
          class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
          @click="store.openSettingsAt('updates')"
        >
          检查更新 →
        </button>
      </div>
    </div>

    <div class="sv-field-label sub">场景速查手册</div>

    <div v-for="section in ABOUT_SECTIONS" :key="section.heading" class="sv-data-row about-block">
      <div class="info">
        <b>{{ section.heading }}</b>
        <span v-for="(line, i) in aboutSectionLines(section)" :key="i" class="ob-fact">{{
          line
        }}</span>
      </div>
      <button
        v-if="section.nav"
        type="button"
        class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
        @click="jumpTo(section)"
      >
        {{ section.navLabel || '直达' }} →
      </button>
    </div>
  </div>
</template>

<style scoped>
.about-block {
  align-items: flex-start;
  gap: var(--space-3);
}
.about-block .info {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  line-height: 1.55;
  min-width: 0;
  flex: 1;
}
.about-block .info b {
  margin-bottom: calc(var(--space-1) / 2);
}
.about-head-btns {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
  flex: none;
}
</style>
