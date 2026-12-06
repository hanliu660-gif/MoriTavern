<script setup lang="ts">
// 新手教程 v2（2026-12 彻底重做）：
//   ① 首屏选模式 + 实时换肤预览（液态玻璃 / 深蓝暗夜等所见即所得）；
//   ② 换新机用户可直接点「局域网多端同步」10 秒搬家；
//   ③ 讲解由 22 步说明书精简为 6~9 步场景式启航 + 顶部进度条 + 浮条联动。
import { computed, onMounted, ref } from 'vue';
import { useAppStore } from '../store';
import { isAndroidTauri, restartApp } from '../platform';
import * as api from '../api';
import DataLocationChooser from './DataLocationChooser.vue';
import { STEP_COPY, type StepCopy } from '../utils/tutorialCopy';
import { useDialogFocus } from '../composables/useDialogFocus';
import { PALETTES } from '../theme/palettes';
import { paletteId, selectPalette } from '../theme';
import {
  PANEL_STORE_FLAG,
  buildTutorialPlan,
  planBranches,
  readDefaultAppMode,
  writeDefaultAppMode,
  writeOnboarding,
  type AppMode,
  type SettingsNavRequest,
  type TutorialPanelKey,
  type TutorialScope,
  type TutorialStepId,
} from '../onboarding';

const store = useAppStore();

type Screen =
  | { kind: 'pref' }
  | { kind: 'storage' }
  | { kind: 'scope' }
  | { kind: 'step'; id: TutorialStepId }
  | { kind: 'done' };

const screenIndex = ref(0);
const preference = ref<AppMode | null>(readDefaultAppMode(localStorage));
const scope = ref<TutorialScope | null>(null);
const storageStatus = ref<api.DataLocationStatus | null>(null);
const storageChosen = ref(true);
const storageBusy = ref(false);
const storageError = ref('');
const restarting = ref(false);

const quickPalettes = PALETTES.slice(0, 6);

async function loadStorageStatus(): Promise<void> {
  try {
    const status = await api.getDataLocation();
    storageStatus.value = status;
    if (status.pending) storageChosen.value = false;
  } catch (e) {
    storageError.value = `读取数据位置失败:${(e as Error).message}`;
  }
}

onMounted(loadStorageStatus);

async function confirmStorage(target: string): Promise<void> {
  if (storageBusy.value) return;
  storageBusy.value = true;
  storageError.value = '';
  try {
    await api.selectDataLocation(target.startsWith('/') ? { root: target } : target);
    storageChosen.value = true;
    restarting.value = true;
    const restarted = await restartApp();
    if (!restarted) {
      storageChosen.value = false;
      restarting.value = false;
      storageError.value = '数据位置已保存。请关闭并重新启动 Kedai,重启后教程会跳过此步';
    }
  } catch (e) {
    storageError.value = (e as Error).message;
  } finally {
    storageBusy.value = false;
  }
}

const minimized = ref(false);
const openedSettingsByTour = ref(false);
const openedPanelsByTour = ref<TutorialPanelKey[]>([]);

const copy = STEP_COPY;

const plan = computed<TutorialStepId[]>(() =>
  preference.value && scope.value
    ? buildTutorialPlan({
        preference: preference.value,
        scope: scope.value,
        isAndroid: isAndroidTauri,
      })
    : [],
);

const screens = computed<Screen[]>(() => {
  const head: Screen[] = [{ kind: 'pref' }];
  if (!preference.value) return head;
  const withStorage: Screen[] = storageChosen.value ? head : [...head, { kind: 'storage' }];
  const withScope: Screen[] = [...withStorage, { kind: 'scope' }];
  if (!scope.value) return withScope;
  return [
    ...withScope,
    ...plan.value.map((id): Screen => ({ kind: 'step', id })),
    { kind: 'done' },
  ];
});

const current = computed<Screen>(() => screens.value[screenIndex.value] ?? { kind: 'pref' });

const progress = computed(() => {
  const s = current.value;
  if (s.kind !== 'step') return null;
  const m = plan.value.length;
  const n = plan.value.indexOf(s.id) + 1;
  return n > 0 ? { n, m, pct: Math.round((n / m) * 100) } : null;
});

const stepCopy = computed<StepCopy | null>(() => {
  const s = current.value;
  return s.kind === 'step' ? copy[s.id] : null;
});

const barInfo = computed(() => {
  const c = stepCopy.value;
  const p = progress.value;
  if (!c || !p) return null;
  return { n: p.n, m: p.m, label: c.navLabel ?? c.title };
});

const isLastStep = computed(() => progress.value !== null && progress.value.n === progress.value.m);

const preferredPlanLen = computed(() =>
  buildTutorialPlan({
    preference: preference.value ?? 'roleplay',
    scope: 'preferred',
    isAndroid: isAndroidTauri,
  }).length,
);
const bothPlanLen = computed(() =>
  buildTutorialPlan({
    preference: preference.value ?? 'roleplay',
    scope: 'both',
    isAndroid: isAndroidTauri,
  }).length,
);

function pickPreference(mode: AppMode): void {
  preference.value = mode;
  writeDefaultAppMode(localStorage, mode);
  screenIndex.value = 1;
}

function pickScope(next: TutorialScope): void {
  const pref = preference.value ?? 'roleplay';
  scope.value = next;
  writeOnboarding(localStorage, { preferredMode: pref, tutorials: planBranches(next, pref) });
  screenIndex.value += 1;
}

function backToPreference(): void {
  scope.value = null;
  screenIndex.value = 0;
}

function go(delta: number): void {
  const next = screenIndex.value + delta;
  if (next < 0 || next >= screens.value.length) return;
  screenIndex.value = next;
}

function goSettings(nav: SettingsNavRequest): void {
  openedSettingsByTour.value = true;
  minimized.value = true;
  if (nav.kind === 'panel') {
    if (!openedPanelsByTour.value.includes(nav.panel)) openedPanelsByTour.value.push(nav.panel);
    store.openSettingsPanel(nav.panel);
  } else {
    store.openSettingsAt(nav.section);
  }
}

/** 结束引导并直接跳到指定设置分区（如「配连接与模型」或「局域网同步老数据」） */
function finishAndOpenSection(section: 'connections' | 'sync'): void {
  openedSettingsByTour.value = false;
  finish();
  store.openSettingsAt(section);
}

function resume(): void {
  minimized.value = false;
}

function finish(): void {
  const pref = preference.value ?? 'roleplay';
  writeOnboarding(localStorage, {
    preferredMode: pref,
    tutorials: scope.value ? planBranches(scope.value, pref) : [],
  });
  if (openedSettingsByTour.value) store.settingsOpen = false;
  for (const panel of openedPanelsByTour.value) store[PANEL_STORE_FLAG[panel]] = false;
  store.onboardingOpen = false;
}

const modalMask = ref<HTMLElement | null>(null);
useDialogFocus(modalMask, finish);
</script>

<template>
  <!-- 浮条形态:无遮罩(综合设置照常可点);只有步骤屏会出现此形态 -->
  <div v-if="minimized && barInfo" class="ob-bar" role="status">
    <span class="sv-supreme red ob-bar-mark" />
    <span class="ob-bar-text">
      新手教程 · 第 {{ barInfo.n }} / {{ barInfo.m }} 步 · {{ barInfo.label }}
    </span>
    <button class="sv-btn primary sv-btn-sm" @click="resume">继续教程</button>
    <button class="sv-btn ghost sv-btn-square" title="跳过教程" @click="finish">✕</button>
  </div>

  <!-- 展开形态 -->
  <div v-else ref="modalMask" class="sv-modal-mask ob-mask">
    <div class="sv-modal md ob-modal" role="dialog" aria-label="新手教程">
      <div class="sv-modal-head">
        <h2><span class="sv-supreme pink" /> 新手启航</h2>
        <button class="sv-btn ghost sv-btn-square" title="跳过教程" @click="finish">✕</button>
      </div>

      <div v-if="progress" class="ob-progress-track" aria-hidden="true">
        <div class="ob-progress-fill" :style="{ width: `${progress.pct}%` }" />
      </div>

      <div class="sv-modal-body ob-body">
        <!-- S1 偏好与外观 -->
        <template v-if="current.kind === 'pref'">
          <div class="ob-step-label">偏好选择 · 60 秒完成启航</div>
          <p class="ob-lead">欢迎来到 Kedai！先挑一套顺眼的配色，再选你最常使用的主模式：</p>

          <div class="ob-palettes" role="group" aria-label="主题配色预览">
            <button
              v-for="p in quickPalettes"
              :key="p.id"
              type="button"
              class="ob-pal-chip"
              :class="{ active: paletteId === p.id }"
              @click="selectPalette(p.id)"
            >
              <span class="ob-pal-dot" :style="{ background: p.swatch[2] }" />
              <span>{{ p.name }}</span>
            </button>
          </div>

          <div class="ob-opts">
            <button
              class="ob-opt"
              :class="{ on: preference === 'roleplay' }"
              @click="pickPreference('roleplay')"
            >
              <span class="ob-opt-title">1. 角色扮演（酒馆与剧情）</span>
              <span class="ob-opt-desc">导入角色卡、多面具、记忆表与压缩、生图画廊、TTS、群聊与小手机</span>
            </button>
            <button
              class="ob-opt"
              :class="{ on: preference === 'task' }"
              @click="pickPreference('task')"
            >
              <span class="ob-opt-title">2. 任务（Agent 工作台）</span>
              <span class="ob-opt-desc">多步规划、工作区读写 diff 回滚、附件分析与自定义执行流程</span>
            </button>
          </div>
          <p class="ob-note">
            此次选择将决定每次启动 Kedai 后默认进入的模式；后续可在「综合设置 › 外观与体验 · 界面」随时修改。
          </p>
        </template>

        <!-- S2 数据保存位置 -->
        <template v-else-if="current.kind === 'storage'">
          <div class="ob-step-label">数据保存位置</div>
          <p class="ob-lead">
            <template v-if="storageStatus?.platform === 'android'">
              Android 默认把数据放在公共「下载」目录下的 <code>Kedai-Data</code> 文件夹，卸载应用后数据仍保留。
            </template>
            <template v-else>
              请选择 Kedai 数据所在的盘符，系统会在该盘创建 <code>Kedai-Data</code> 统一存放角色卡、聊天记录与生图作品。
            </template>
          </p>
          <DataLocationChooser
            :status="storageStatus"
            :busy="storageBusy"
            :disabled="restarting"
            @choose="confirmStorage"
            @refresh="loadStorageStatus"
          />
          <p v-if="storageError" class="sv-feedback err">{{ storageError }}</p>
          <p v-if="restarting" class="sv-feedback ok">正在重启 Kedai 以应用数据位置…</p>
          <p class="ob-note">
            <template v-if="storageStatus?.platform === 'android'">
              公共目录需要「所有文件访问」权限；已有数据会复制到新位置（原目录保留）。
            </template>
            <template v-else>
              默认优先 D 盘，没有 D 盘时回退 C 盘；已有数据会复制到新位置（原目录保留）。
            </template>
          </p>
        </template>

        <!-- S3 是否开始教学流程 -->
        <template v-else-if="current.kind === 'scope'">
          <div class="ob-step-label">是否开始教学流程</div>
          <p class="ob-lead">
            新版启航只讲最核心的干货（不到 1 分钟），想看哪一份？
          </p>
          <div class="ob-opts">
            <button class="ob-opt" @click="pickScope('preferred')">
              <span class="ob-opt-title">1. 只看我选的模式（推荐 · {{ preferredPlanLen }} 步）</span>
              <span class="ob-opt-desc">直奔主题：导卡、连模型与副 API、多端同步与核心玩法</span>
            </button>
            <button class="ob-opt" @click="pickScope('both')">
              <span class="ob-opt-title">2. 都需要，谢谢（双模式全览 · {{ bothPlanLen }} 步）</span>
              <span class="ob-opt-desc">按您的偏好先后串联介绍角色扮演与任务工作台</span>
            </button>
            <button class="ob-opt" @click="pickScope('none')">
              <span class="ob-opt-title">3. 不需要，谢谢</span>
              <span class="ob-opt-desc">跳过教程直接开聊（随时可在「高级与关于 · 关于与教程」重开或翻速查卡）</span>
            </button>
          </div>
          <div class="ob-migrate-card">
            <div class="ob-migrate-text">
              <b>换新设备 / 已有电脑或手机老数据？</b>
              <span>同 Wi-Fi 下无需手动拷文件，打开局域网直连一键搬家。</span>
            </div>
            <button
              type="button"
              class="sv-btn ghost sv-btn-sm shrink-0"
              @click="finishAndOpenSection('sync')"
            >局域网搬家 →</button>
          </div>
        </template>

        <!-- 讲解步骤 -->
        <template v-else-if="current.kind === 'step' && stepCopy">
          <div class="ob-step-label">
            新手教程 · 第 {{ progress?.n }} / {{ progress?.m }} 步
            <span v-if="stepCopy.navLabel" class="ob-step-nav">{{ stepCopy.navLabel }}</span>
          </div>
          <h3 class="ob-title">{{ stepCopy.title }}</h3>
          <div class="ob-cards">
            <p v-for="(line, i) in stepCopy.lines" :key="i" class="ob-card-line">
              <span class="ob-card-num">{{ i + 1 }}</span>
              <span>{{ line }}</span>
            </p>
          </div>
          <p v-if="stepCopy.tourNote" class="ob-note">{{ stepCopy.tourNote }}</p>
          <button
            v-if="stepCopy.nav"
            class="sv-btn primary ob-goto"
            @click="goSettings(stepCopy.nav)"
          >
            带我去设置 →
          </button>
        </template>

        <!-- 结束屏 -->
        <template v-else>
          <div class="ob-step-label">启航完成</div>
          <h3 class="ob-title">教程已结束，开始你的第一段旅程吧</h3>
          <p class="ob-line">
            需要查阅任意功能入口时，随时打开「综合设置 › 高级与关于 · 关于与教程」点击场景速查卡一键直达。
          </p>
          <div class="ob-done-actions">
            <button type="button" class="sv-btn ghost" @click="finishAndOpenSection('connections')">
              去配置连接与默认模型
            </button>
            <button type="button" class="sv-btn ghost" @click="finishAndOpenSection('sync')">
              去局域网 / WebDAV 同步
            </button>
          </div>
        </template>
      </div>

      <div class="sv-modal-foot ob-foot">
        <button
          v-if="current.kind === 'scope' || current.kind === 'storage'"
          class="sv-btn ghost"
          @click="backToPreference"
        >
          ← 返回上一步
        </button>
        <template v-if="current.kind === 'step'">
          <button class="sv-btn ghost" :disabled="progress?.n === 1" @click="go(-1)">上一步</button>
          <button class="sv-btn primary" @click="go(1)">
            {{ isLastStep ? '完成教程' : '下一步' }}
          </button>
        </template>
        <button v-if="current.kind === 'done'" class="sv-btn primary" @click="finish">开始使用</button>
        <span v-if="current.kind === 'pref'" class="ob-foot-hint">选好模式后自动进入下一步</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ob-mask {
  z-index: var(--z-tour);
}
.ob-modal {
  width: min(640px, 94vw);
}
.ob-progress-track {
  flex: 0 0 auto;
  height: 3px;
  width: 100%;
  background: var(--sv-line);
}
.ob-progress-fill {
  height: 100%;
  background: var(--sv-pink-deep);
  transition: width var(--dur-normal) var(--ease-out);
}
.ob-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.ob-step-label {
  font-size: var(--text-xs);
  letter-spacing: 0.06em;
  color: var(--sv-ink-dim);
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  align-items: center;
}
.ob-step-nav {
  color: var(--sv-pink-dark);
  font-weight: 700;
}
.ob-lead {
  margin: var(--space-2) 0 0;
  font-size: var(--text-md);
  line-height: 1.6;
}
.ob-title {
  margin: 0;
  font-size: var(--text-xl);
  font-weight: 900;
  line-height: 1.35;
}
.ob-line {
  margin: 0;
  font-size: var(--text-sm);
  line-height: 1.65;
  color: var(--sv-ink-soft);
}
.ob-palettes {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.ob-pal-chip {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1-5);
  padding: var(--space-1) var(--space-2-5);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-xs);
  cursor: pointer;
}
.ob-pal-chip.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-ink);
  font-weight: 700;
}
.ob-pal-dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  border: 1px solid var(--sv-line-strong);
}
.ob-opts {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.ob-opt {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  text-align: left;
  padding: var(--space-3) var(--space-3-5);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  color: var(--sv-ink);
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.ob-opt:hover,
.ob-opt.on {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.ob-opt-title {
  font-size: var(--text-sm);
  font-weight: 800;
}
.ob-opt-desc {
  font-size: var(--text-xs);
  line-height: 1.5;
  color: var(--sv-ink-soft);
}
.ob-migrate-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: var(--sv-bg);
}
.ob-migrate-text {
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
  font-size: var(--text-xs);
}
.ob-migrate-text span {
  color: var(--sv-ink-faint);
}
.ob-cards {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.ob-card-line {
  margin: 0;
  display: flex;
  align-items: flex-start;
  gap: var(--space-2-5);
  padding: var(--space-2-5) var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  font-size: var(--text-sm);
  line-height: 1.6;
  color: var(--sv-ink);
}
.ob-card-num {
  flex: none;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
  font-size: var(--text-2xs);
  font-weight: 800;
}
.ob-note {
  margin: 0;
  font-size: var(--text-xs);
  line-height: 1.6;
  color: var(--sv-ink-faint);
}
.ob-goto {
  align-self: flex-start;
}
.ob-done-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.ob-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2);
}
.ob-foot-hint {
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.ob-bar {
  position: fixed;
  right: var(--space-4);
  bottom: calc(var(--space-4) + var(--safe-bottom, 0px));
  z-index: var(--z-tour);
  display: flex;
  align-items: center;
  gap: var(--space-2-5);
  max-width: calc(100vw - var(--space-6));
  padding: var(--space-2) var(--space-3);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-surface-elevated);
  box-shadow: var(--shadow-modal);
}
.ob-bar-mark {
  flex: none;
}
.ob-bar-text {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
