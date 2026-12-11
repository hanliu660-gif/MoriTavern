<script setup lang="ts">
// 设置区：关于与教程（聚焦新手引导与场景速查手册；版本检查与 OTA 更新已独立至「版本与更新」）
import { useAppStore } from '../../store';
import type { SettingsNavRequest } from '../../onboarding';
import { ABOUT_SECTIONS, STEP_COPY, aboutSectionLines, type AboutSectionCopy } from '../../utils/tutorialCopy';

const store = useAppStore();

const props = withDefaults(
  defineProps<{
    show?: boolean;
  }>(),
  {
    show: true,
  },
);

const TASK_ONLY_SECTIONS = new Set(['agent', 'flow', 'mcp', 'exec', 'coding', 'literary', 'vision']);
const ROLEPLAY_ONLY_SECTIONS = new Set(['prompt', 'userPersona', 'imageGen', 'tts']);
const ROLEPLAY_ONLY_PANELS = new Set(['worldbooks', 'memory', 'records', 'scripts', 'quickReplies', 'imageGallery', 'groupChat', 'phoneSim']);

function jumpNav(nav?: SettingsNavRequest): void {
  if (!nav) return;
  if (nav.kind === 'panel') {
    if (ROLEPLAY_ONLY_PANELS.has(nav.panel) && store.appMode !== 'roleplay') {
      store.setAppMode('roleplay');
    }
    store.openSettingsPanel(nav.panel);
  } else {
    if (TASK_ONLY_SECTIONS.has(nav.section) && store.appMode !== 'task') {
      store.setAppMode('task');
    } else if (ROLEPLAY_ONLY_SECTIONS.has(nav.section) && store.appMode !== 'roleplay') {
      store.setAppMode('roleplay');
    }
    store.openSettingsAt(nav.section);
  }
}

function jumpTo(section: AboutSectionCopy): void {
  jumpNav(section.nav);
}

function shortBtnLabel(navLabel?: string): string {
  if (!navLabel) return '前往';
  const parts = navLabel.split('·');
  return parts[parts.length - 1].trim() || navLabel;
}

function openOnboarding(): void {
  window.dispatchEvent(new CustomEvent('kedai:settings-navigate', { detail: { close: true } }));
  store.onboardingOpen = true;
}
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme blue" /> 新手引导与速查手册</div>

    <div class="sv-data-row about-block">
      <div class="info">
        <b>新手引导</b>
        <span>按步骤完成配色选择、主/副模型配置、备份搬家与核心玩法速览，随时可重新打开。</span>
      </div>
      <div class="about-head-btns">
        <button
          type="button"
          class="sv-btn primary sv-btn-sm shrink-0 whitespace-nowrap"
          @click="openOnboarding"
        >
          打开新手引导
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

    <template v-for="section in ABOUT_SECTIONS" :key="section.heading">
      <!-- 分步直达卡片（如「快速上手」5 步：每步独立编号 + 独立直达按钮，告别整块长文） -->
      <div v-if="section.stepCards" class="sv-data-row about-block about-steps-card">
        <div class="info">
          <b>{{ section.heading }}</b>
          <div class="about-step-list">
            <div v-for="(stepId, idx) in section.steps" :key="stepId" class="about-step-row">
              <span class="about-step-num">{{ idx + 1 }}</span>
              <div class="about-step-body">
                <div class="about-step-title">{{ STEP_COPY[stepId].title }}</div>
                <span v-for="(line, li) in STEP_COPY[stepId].lines" :key="li" class="ob-fact">{{ line }}</span>
              </div>
              <button
                v-if="STEP_COPY[stepId].nav"
                type="button"
                class="sv-btn ghost sv-btn-sm shrink-0 whitespace-nowrap"
                @click="jumpNav(STEP_COPY[stepId].nav)"
              >
                {{ shortBtnLabel(STEP_COPY[stepId].navLabel) }} →
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- 常规场景速查卡 -->
      <div v-else class="sv-data-row about-block">
        <div class="info">
          <b>{{ section.heading }}</b>
          <span v-for="(line, i) in aboutSectionLines(section)" :key="i" class="ob-fact">{{ line }}</span>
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
    </template>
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
.about-step-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  margin-top: var(--space-1);
}
.about-step-row {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2-5);
  padding-top: var(--space-2);
  border-top: var(--bw-thin) solid var(--sv-line);
}
.about-step-row:first-child {
  padding-top: 0;
  border-top: 0;
}
.about-step-num {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  margin-top: 1px;
  border-radius: 999px;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: 11px;
  font-weight: 800;
}
.about-step-body {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
  flex: 1;
}
.about-step-title {
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--sv-ink);
}
@media (max-width: 767px) {
  .about-block {
    flex-direction: column;
    align-items: stretch;
  }
  .about-head-btns {
    width: 100%;
  }
  .about-step-row {
    flex-wrap: wrap;
  }
  .about-step-body {
    flex: 1 1 calc(100% - 36px);
  }
  .about-step-row > .sv-btn {
    margin-left: calc(var(--space-5) + var(--space-2-5));
    align-self: flex-start;
  }
}
</style>
