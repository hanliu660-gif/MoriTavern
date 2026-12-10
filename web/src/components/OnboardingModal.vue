<script setup lang="ts">
// 新手教程 v3（2026-12 交互重做）：
//   ① 首屏沉浸双模式卡片 + 双色实时换肤胶囊；
//   ② 引导页置顶「老玩家 10 秒搬家双通道」（SillyTavern 一键迁入 + 局域网同步）；
//   ③ 讲解步骤配可视化分步圆点导航 + 精炼要点卡 + 无遮罩悬浮回导条。
import { computed, onMounted, ref } from 'vue';
import { useAppStore } from '../store';
import { isAndroidTauri, restartApp } from '../platform';
import * as api from '../api';
import DataLocationChooser from './DataLocationChooser.vue';
import { STEP_COPY, type StepCopy } from '../utils/tutorialCopy';
import { useDialogFocus } from '../composables/useDialogFocus';
import { PALETTES } from '../theme/palettes';
import { isDark, paletteId, selectPalette, setThemeMode } from '../theme';
import {
  PANEL_STORE_FLAG,
  buildTutorialPlan,
  planBranches,
  readDefaultAppMode,
  readOnboarding,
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
const preference = ref<AppMode | null>(
  readDefaultAppMode(localStorage) ?? readOnboarding(localStorage)?.preferredMode ?? null,
);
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
    storageError.value = `读取数据位置失败：${(e as Error).message}`;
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
      storageError.value = '数据位置已保存。请关闭并重新启动 MoriTavern，重启后教程会跳过此步。';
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

const stepStartIndex = computed(() => screens.value.findIndex((s) => s.kind === 'step'));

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
  // 立即切换进所选模式并记住上次使用状态，不再永久锁死启动默认模式
  store.setAppMode(mode);
  screenIndex.value = 1;
}

function pickScope(next: TutorialScope): void {
  const pref = preference.value ?? 'roleplay';
  scope.value = next;
  writeOnboarding(localStorage, { preferredMode: pref, tutorials: planBranches(next, pref) });
  // 用户显式选择「跳过教程，直接开聊」时立即关闭弹窗，不再强弹一页「教程已结束」
  if (next === 'none') {
    finish();
    return;
  }
  screenIndex.value += 1;
}

function toggleQuickDark(): void {
  setThemeMode(isDark.value ? 'light' : 'dark');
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

function jumpToStep(stepIdx: number): void {
  if (stepStartIndex.value < 0) return;
  const target = stepStartIndex.value + stepIdx;
  if (target >= 0 && target < screens.value.length) screenIndex.value = target;
}

const TASK_ONLY_SECTIONS = new Set(['agent', 'flow', 'mcp', 'exec', 'coding', 'literary', 'vision']);
const ROLEPLAY_ONLY_SECTIONS = new Set(['prompt', 'userPersona', 'imageGen', 'tts']);
const ROLEPLAY_ONLY_PANELS = new Set(['worldbooks', 'memory', 'records', 'scripts', 'quickReplies', 'imageGallery', 'groupChat', 'phoneSim']);

function goSettings(nav: SettingsNavRequest): void {
  openedSettingsByTour.value = true;
  minimized.value = true;
  if (nav.kind === 'panel') {
    if (ROLEPLAY_ONLY_PANELS.has(nav.panel) && store.appMode !== 'roleplay') {
      store.setAppMode('roleplay');
    }
    if (!openedPanelsByTour.value.includes(nav.panel)) openedPanelsByTour.value.push(nav.panel);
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

/** 结束引导并直接跳到指定设置分区或独立面板（如 ST 一键迁入 / 配连接 / 局域网同步） */
function finishAndOpenSection(section: 'connections' | 'sync'): void {
  openedSettingsByTour.value = false;
  finish();
  store.openSettingsAt(section);
}

function finishAndOpenPanel(panel: TutorialPanelKey): void {
  openedSettingsByTour.value = false;
  finish();
  store.openSettingsPanel(panel);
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
useDialogFocus(modalMask, () => {
  if (!minimized.value) finish();
});
</script>

<template>
  <!-- 浮条形态：无遮罩，综合设置照常可点 -->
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
        <div class="ob-head-title">
          <h2><span class="sv-supreme pink" /> 新手引导</h2>
          <span v-if="progress" class="ob-head-pill">{{ progress.n }} / {{ progress.m }}</span>
        </div>
        <button class="sv-btn ghost sv-btn-square" title="跳过教程" @click="finish">✕</button>
      </div>

      <div v-if="progress" class="ob-progress-track" aria-hidden="true">
        <div class="ob-progress-fill" :style="{ width: `${progress.pct}%` }" />
      </div>

      <div class="sv-modal-body ob-body">
        <!-- S1 偏好与实时换肤 -->
        <template v-if="current.kind === 'pref'">
          <div class="ob-hero">
            <div class="ob-step-label">偏好选择</div>
            <h3 class="ob-title">欢迎来到 MoriTavern（森屿酒馆）</h3>
            <p class="ob-lead">内置酒馆助手垫片、EJS 模板、记忆表格与剧情小手机，先选一套顺眼的配色与常用模式。</p>
          </div>

          <div class="ob-palettes" role="group" aria-label="主题配色与明暗预览">
            <button
              v-for="p in quickPalettes"
              :key="p.id"
              type="button"
              class="ob-pal-chip"
              :class="{ active: paletteId === p.id }"
              @click="selectPalette(p.id)"
            >
              <span
                class="ob-pal-dot"
                :style="{ background: `linear-gradient(135deg, ${p.swatch[0]} 45%, ${p.swatch[2]} 55%)` }"
              />
              <span>{{ p.name }}</span>
            </button>
            <button
              type="button"
              class="ob-pal-chip ob-dark-chip"
              :class="{ active: isDark }"
              :aria-pressed="isDark"
              @click="toggleQuickDark"
            >
              <span>{{ isDark ? '☀️ 切回浅色' : '🌙 预览黑夜' }}</span>
            </button>
          </div>

          <div class="ob-mode-grid">
            <button
              type="button"
              class="ob-mode-card"
              :class="{ on: preference === 'roleplay' }"
              @click="pickPreference('roleplay')"
            >
              <span class="ob-mode-badge">沉浸互动</span>
              <span class="ob-opt-title">1. 角色扮演（酒馆与剧情）</span>
              <span class="ob-opt-desc">
                原生内置酒馆助手垫片、EJS 模板、结构化记忆表格与剧情小手机；支持 ST / TT 一键搬家、单卡预设、多角色群聊与生图画廊。
              </span>
            </button>
            <button
              type="button"
              class="ob-mode-card"
              :class="{ on: preference === 'task' }"
              @click="pickPreference('task')"
            >
              <span class="ob-mode-badge">效率协作</span>
              <span class="ob-opt-title">2. 任务（Agent 工作台）</span>
              <span class="ob-opt-desc">
                支持多步规划、单 / 多 Agent 协作、工作区文件 diff 与一键回滚、多附件分析、自定义节点流程与三档安全权限审计。
              </span>
            </button>
          </div>

          <p class="ob-note">
            MoriTavern 默认记住你上次使用的模式，后续可随时在侧栏自由切换，也可在「综合设置 › 外观与体验 · 界面」固定启动模式。
          </p>
        </template>

        <!-- S2 数据保存位置 -->
        <template v-else-if="current.kind === 'storage'">
          <div class="ob-step-label">数据保存位置</div>
          <p class="ob-lead">
            <template v-if="storageStatus?.platform === 'android'">
              Android 默认把数据放在公共「下载」目录下的 <code>MoriTavern-Data</code> 文件夹，卸载应用后数据仍保留。
            </template>
            <template v-else>
              请选择 MoriTavern 数据所在的盘符，系统会在该盘创建 <code>MoriTavern-Data</code> 统一存放角色卡、聊天记录与生图作品。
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
          <p v-if="restarting" class="sv-feedback ok">正在重启 MoriTavern 以应用数据位置…</p>
          <p class="ob-note">
            <template v-if="storageStatus?.platform === 'android'">
              公共目录需要「所有文件访问」权限；已有数据会复制到新位置（原目录保留）。
            </template>
            <template v-else>
              默认优先 D 盘，没有 D 盘时回退 C 盘；已有数据会复制到新位置（原目录保留）。
            </template>
          </p>
        </template>

        <!-- S3 教学范围 + 老玩家 10 秒搬家双通道（主选择置顶，移动端一屏完整可见不裁切） -->
        <template v-else-if="current.kind === 'scope'">
          <div class="ob-step-label">是否开始教学流程</div>
          <h3 class="ob-title">想快速了解哪些内容？</h3>

          <div class="ob-opts">
            <button type="button" class="ob-opt ob-opt-fast" @click="pickScope('quickstart')">
              <span class="ob-opt-head">
                <span class="ob-opt-title">1. 快速上手（5 步）</span>
                <span class="ob-opt-badge">推荐</span>
              </span>
              <span class="ob-opt-desc">只讲导卡、导预设、填 API、扩展与正则，几步直接开聊</span>
            </button>
            <button type="button" class="ob-opt" @click="pickScope('preferred')">
              <span class="ob-opt-title">2. 只看我选的模式（完整版 · {{ preferredPlanLen }} 步）</span>
              <span class="ob-opt-desc">1 分钟速通：迁入导卡、主/副 API、多端同步、记忆表与核心玩法</span>
            </button>
            <button type="button" class="ob-opt" @click="pickScope('both')">
              <span class="ob-opt-title">3. 都需要，谢谢（双模式全览 · {{ bothPlanLen }} 步）</span>
              <span class="ob-opt-desc">串联介绍角色扮演与任务工作台两套能力</span>
            </button>
            <button type="button" class="ob-opt" @click="pickScope('none')">
              <span class="ob-opt-title">4. 不需要，直接开聊</span>
              <span class="ob-opt-desc">立即关闭引导（随时可在「综合设置 › 高级与关于 · 关于与教程」重开）</span>
            </button>
          </div>

          <!-- 老玩家搬家双通道（紧凑并排，不挤占主选项） -->
          <div class="ob-fasttrack-grid">
            <div class="ob-fast-card">
              <div class="ob-fast-text">
                <b>从 ST / TT 一键迁入</b>
                <span>支持 SillyTavern、TauriTavern（TT）与 SillyDroid 备份 ZIP，绝不读取密钥。</span>
              </div>
              <button
                type="button"
                class="sv-btn primary sv-btn-sm shrink-0"
                @click="finishAndOpenPanel('importBundle')"
              >
                去迁入 ST / TT →
              </button>
            </div>
            <div class="ob-fast-card">
              <div class="ob-fast-text">
                <b>换新设备 · 局域网同步</b>
                <span>同 Wi-Fi 配对码增量或镜像同步电脑与手机数据，无需手动拷文件。</span>
              </div>
              <button
                type="button"
                class="sv-btn ghost sv-btn-sm shrink-0"
                @click="finishAndOpenSection('sync')"
              >
                局域网搬家 →
              </button>
            </div>
          </div>
        </template>

        <!-- 讲解步骤 -->
        <template v-else-if="current.kind === 'step' && stepCopy">
          <div class="ob-step-head">
            <div class="ob-step-label">
              新手教程 · 第 {{ progress?.n }} / {{ progress?.m }} 步
              <span v-if="stepCopy.navLabel" class="ob-step-nav">{{ stepCopy.navLabel }}</span>
            </div>
            <div v-if="plan.length > 1" class="ob-dots" role="tablist" aria-label="步骤进度">
              <button
                v-for="(id, idx) in plan"
                :key="id"
                type="button"
                class="ob-dot"
                :class="{ active: progress?.n === idx + 1, done: (progress?.n ?? 0) > idx + 1 }"
                :title="`第 ${idx + 1} 步：${copy[id].title}`"
                @click="jumpToStep(idx)"
              />
            </div>
          </div>

          <h3 class="ob-title">{{ stepCopy.title }}</h3>

          <div class="ob-cards">
            <p v-for="(line, i) in stepCopy.lines" :key="i" class="ob-card-line">
              <span class="ob-card-num">{{ i + 1 }}</span>
              <span>{{ line }}</span>
            </p>
          </div>

          <div v-if="stepCopy.nav || stepCopy.tourNote" class="ob-action-strip">
            <p v-if="stepCopy.tourNote" class="ob-note ob-action-note">{{ stepCopy.tourNote }}</p>
            <button
              v-if="stepCopy.nav"
              type="button"
              class="sv-btn primary ob-goto"
              @click="goSettings(stepCopy.nav)"
            >
              带我去设置 →
            </button>
          </div>
        </template>

        <!-- 结束屏 -->
        <template v-else>
          <div class="ob-hero">
            <div class="ob-step-label">引导完成</div>
            <h3 class="ob-title">教程已结束，开始使用吧</h3>
            <p class="ob-line">
              之后想查任何入口，随时在「综合设置 › 高级与关于 · 关于与教程」点场景速查卡一键直达。
            </p>
          </div>
          <div class="ob-done-grid">
            <button
              v-if="preference !== 'task'"
              type="button"
              class="ob-done-card"
              @click="finishAndOpenPanel('importBundle')"
            >
              <b>从 SillyTavern 一键迁入</b>
              <span>扫描本机目录或上传备份 ZIP</span>
            </button>
            <button type="button" class="ob-done-card" @click="finishAndOpenSection('connections')">
              <b>配置连接与默认模型</b>
              <span>填好主模型与全局默认副 API</span>
            </button>
            <button type="button" class="ob-done-card" @click="finishAndOpenSection('sync')">
              <b>局域网 / WebDAV 同步</b>
              <span>电脑与手机双向增量搬家</span>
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
          <button class="sv-btn ghost" @click="go(-1)">
            {{ progress?.n === 1 ? '← 重选教程范围' : '上一步' }}
          </button>
          <button class="sv-btn primary" @click="go(1)">
            {{ isLastStep ? '完成教程' : '下一步' }}
          </button>
        </template>
        <button v-if="current.kind === 'done'" class="sv-btn primary" @click="finish">开始使用</button>
        <template v-if="current.kind === 'pref'">
          <span class="ob-foot-hint">点选主模式卡片进入下一步</span>
          <button v-if="preference" type="button" class="sv-btn primary sv-btn-sm" @click="pickPreference(preference)">
            继续下一步 →
          </button>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ob-mask { z-index: var(--z-tour); }
.ob-modal { width: min(680px, 94vw); }
.ob-head-title { display: inline-flex; align-items: center; gap: var(--space-2); }
.ob-head-pill { font-size: var(--text-2xs); font-weight: 700; padding: var(--space-0-5) var(--space-2); border-radius: 999px; background: var(--sv-pink-light); color: var(--sv-pink-deep); }
.ob-progress-track { flex: 0 0 auto; height: 3px; width: 100%; background: var(--sv-line); }
.ob-progress-fill { height: 100%; background: var(--sv-pink-deep); transition: width var(--dur-normal) var(--ease-out); }
.ob-body { display: flex; flex-direction: column; gap: var(--space-2-5); }
.ob-hero { display: flex; flex-direction: column; gap: var(--space-1); }
.ob-step-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: var(--space-2); }
.ob-step-label { font-size: var(--text-xs); letter-spacing: 0.04em; color: var(--sv-ink-dim); display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: center; }
.ob-step-nav { color: var(--sv-pink-dark); font-weight: 700; }
.ob-dots { display: inline-flex; align-items: center; gap: var(--space-1-5); }
.ob-dot { width: 8px; height: 8px; padding: 0; border: 0; border-radius: 999px; background: var(--sv-line-strong); cursor: pointer; transition: width var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out); }
.ob-dot.done { background: var(--sv-pink); }
.ob-dot.active { width: 20px; background: var(--sv-pink-deep); }
.ob-lead { margin: 0; font-size: var(--text-sm); line-height: 1.6; color: var(--sv-ink-soft); }
.ob-title { margin: 0; font-size: var(--text-xl); font-weight: 900; line-height: 1.35; color: var(--sv-ink); }
.ob-line { margin: 0; font-size: var(--text-sm); line-height: 1.65; color: var(--sv-ink-soft); }
.ob-modal .sv-modal-head .sv-btn-square { min-width: 36px; min-height: 36px; }
.ob-palettes { display: flex; flex-wrap: wrap; gap: var(--space-1-5); }
.ob-pal-chip { display: inline-flex; align-items: center; gap: var(--space-1-5); min-height: 34px; padding: var(--space-1) var(--space-2-5); border-radius: 999px; border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-surface); color: var(--sv-ink-soft); font-size: var(--text-xs); cursor: pointer; transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard); }
.ob-pal-chip.active { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); color: var(--sv-ink); font-weight: 700; }
.ob-dark-chip { margin-left: auto; }
.ob-pal-dot { width: 12px; height: 12px; border-radius: 50%; border: 1px solid var(--sv-line-strong); flex: none; }
.ob-mode-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: var(--space-2-5); align-items: stretch; }
.ob-mode-card { display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-1-5); text-align: left; padding: var(--space-3-5); border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); background: var(--sv-white); color: var(--sv-ink); cursor: pointer; transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard), transform var(--dur-fast) var(--ease-out); }
.ob-mode-card:hover,
.ob-mode-card.on { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.ob-mode-badge { font-size: var(--text-2xs); font-weight: 700; padding: var(--space-0-5) var(--space-2); border-radius: 999px; background: var(--sv-surface); border: var(--bw-thin) solid var(--sv-line); color: var(--sv-pink-deep); }
.ob-fasttrack-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: var(--space-2); }
.ob-fast-card { display: flex; flex-direction: column; justify-content: space-between; align-items: flex-start; gap: var(--space-1-5); padding: var(--space-2-5) var(--space-3); border-radius: var(--radius); border: var(--bw-thin) dashed var(--sv-line-strong); background: var(--sv-surface); }
.ob-fast-text { display: flex; flex-direction: column; gap: var(--space-0-5); font-size: var(--text-xs); }
.ob-fast-text b { font-size: var(--text-sm); color: var(--sv-ink); }
.ob-fast-text span { color: var(--sv-ink-dim); line-height: 1.45; }
.ob-opts { display: flex; flex-direction: column; gap: var(--space-1-5); }
.ob-opt { display: flex; flex-direction: column; gap: 2px; text-align: left; padding: var(--space-2-5) var(--space-3); border: var(--bw-thin) solid var(--sv-line-strong); border-radius: var(--radius); background: var(--sv-white); color: var(--sv-ink); cursor: pointer; transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard); }
.ob-opt-fast { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.ob-opt-head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); width: 100%; }
.ob-opt-badge { flex: none; padding: 2px var(--space-2); border-radius: 999px; background: var(--sv-pink-deep); color: var(--sv-accent-fg); font-size: var(--text-2xs); font-weight: 800; }
.ob-opt:hover,
.ob-opt.on { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.ob-opt-title { font-size: var(--text-sm); font-weight: 800; }
.ob-opt-desc { font-size: var(--text-xs); line-height: 1.45; color: var(--sv-ink-soft); }
.ob-cards { display: flex; flex-direction: column; gap: var(--space-2); }
.ob-card-line { margin: 0; display: flex; align-items: flex-start; gap: var(--space-2-5); padding: var(--space-2-5) var(--space-3); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-surface); font-size: var(--text-sm); line-height: 1.6; color: var(--sv-ink); }
.ob-card-num { flex: none; width: 22px; height: 22px; border-radius: 50%; display: inline-flex; align-items: center; justify-content: center; background: var(--sv-pink-light); color: var(--sv-pink-deep); font-size: var(--text-2xs); font-weight: 800; }
.ob-action-strip { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2-5); padding: var(--space-2-5) var(--space-3); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line); background: var(--sv-bg); }
.ob-action-note { flex: 1 1 220px; }
.ob-note { margin: 0; font-size: var(--text-xs); line-height: 1.6; color: var(--sv-ink-faint); }
.ob-goto { flex: none; }
.ob-done-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: var(--space-2); }
.ob-done-card { display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-1); text-align: left; padding: var(--space-3); border-radius: var(--radius); border: var(--bw-thin) solid var(--sv-line-strong); background: var(--sv-white); color: var(--sv-ink); cursor: pointer; transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard); }
.ob-done-card:hover { border-color: var(--sv-pink-deep); background: var(--sv-pink-light); }
.ob-done-card b { font-size: var(--text-sm); }
.ob-done-card span { font-size: var(--text-xs); color: var(--sv-ink-dim); line-height: 1.45; }
.ob-foot { display: flex; align-items: center; justify-content: flex-end; gap: var(--space-2); }
.ob-foot-hint { font-size: var(--text-xs); color: var(--sv-ink-faint); margin-right: auto; }
.ob-bar { position: fixed; right: var(--space-4); bottom: calc(var(--space-4) + var(--safe-bottom, 0px)); z-index: var(--z-tour); display: flex; align-items: center; gap: var(--space-2); max-width: calc(100vw - var(--space-6)); padding: var(--space-2) var(--space-3); border: var(--bw-thin) solid var(--sv-line-strong); border-radius: 999px; background: var(--sv-surface-elevated); box-shadow: var(--shadow-modal); }
.ob-bar .sv-btn { flex: none; white-space: nowrap; }
.ob-bar-mark { flex: none; }
.ob-bar-text { flex: 1; min-width: 0; font-size: var(--text-xs); font-weight: 700; color: var(--sv-ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
@media (max-width: 767px) {
  .ob-dark-chip { margin-left: 0; }
  /* 手机端抬升至底导栏之上，避免压住 4 栏底部主导航 */
  .ob-bar {
    left: var(--space-3);
    right: var(--space-3);
    bottom: calc(68px + var(--safe-bottom, 0px));
    max-width: none;
    padding: var(--space-1-5) var(--space-2-5);
  }
}
</style>
