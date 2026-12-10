<script setup lang="ts">
// 侧栏顶部:品牌 / 连接状态 / Token 统计 / 顶层模式切换（C-2A，2026-10-25）。
import { computed, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { useTaskToolAuth } from '../../composables/useTaskToolAuth';
import { useSlidingIndicator } from '../../composables/useSlidingIndicator';

/** 将大额累计 token 转为易读的中文单位（万 / 亿 / 万亿），避免窄卡片截断。 */
function formatCompactTokens(raw: number): string {
  if (!Number.isFinite(raw) || raw <= 0) return '0';
  const n = Math.floor(raw);
  if (n < 10_000) return n.toLocaleString();
  const wan = n / 10_000;
  const wanDecimals = wan < 100 ? 2 : 1;
  const wanRounded = Number(wan.toFixed(wanDecimals));
  if (wanRounded < 10_000) return `${wanRounded}万`;
  const yi = n / 100_000_000;
  const yiDecimals = yi < 100 ? 2 : 1;
  const yiRounded = Number(yi.toFixed(yiDecimals));
  if (yiRounded < 10_000) return `${yiRounded}亿`;
  const wanyi = n / 1_000_000_000_000;
  return `${Number(wanyi.toFixed(2))}万亿`;
}

/** 点击卡片时在「缩写单位」与「完整精确值」之间切换（移动端同样可用）。 */
const showExact = ref<Record<string, boolean>>({});
function toggleExact(key: string, value: number): void {
  if (value < 10_000) return;
  showExact.value[key] = !showExact.value[key];
}
function displayTokens(key: string, value: number): string {
  return showExact.value[key] ? Math.floor(Math.max(0, value)).toLocaleString() : formatCompactTokens(value);
}
function tokenTitle(label: string, value: number): string {
  const exact = Math.floor(Math.max(0, value)).toLocaleString();
  return value >= 10_000
    ? `${label}：${exact} tokens（点击切换精确值）`
    : `${label}：${exact} tokens`;
}

const store = useAppStore();
const {
  sessionTotalTokens, globalTotalTokens,
  appMode, currentTaskUsage, globalTaskUsage, tasks,
} = storeToRefs(store);
const { pendingCountByTask } = useTaskToolAuth();

const connColor = computed(() => store.connStatus);
const connLabel = computed(() => {
  switch (store.connStatus) {
    case 'ok': return '已连接';
    case 'fail': return '未连接';
    default: return '检测中';
  }
});

/** 跨模式状态感知(P1-4):运行中、待批准或有待确认工具授权的任务总数 */
const activeTaskBadgeCount = computed(() =>
  tasks.value.filter(
    (t) =>
      t.status === 'running' ||
      t.status === 'planning' ||
      t.status === 'planned' ||
      (pendingCountByTask.value[t.id] ?? 0) > 0,
  ).length,
);

function onConnRetry(): void {
  void store.testConnection();
  store.openSettingsAt('api');
}

/** 任务模式统计块数据源:当前任务/全部任务累计 token(prompt + completion)。 */
const currentTaskTotalTokens = computed(() => {
  const u = currentTaskUsage.value;
  return u ? u.prompt_tokens + u.completion_tokens : 0;
});
const globalTaskTotalTokens = computed(() => {
  const u = globalTaskUsage.value;
  return u ? u.prompt_tokens + u.completion_tokens : 0;
});

const appModeRef = ref<HTMLElement | null>(null);
const { hasThumb: appModeHasThumb, thumbStyle: appModeThumbStyle } = useSlidingIndicator(
  appModeRef,
  () => `${appMode.value}:${activeTaskBadgeCount.value}`,
);

function switchMainAppMode(mode: 'roleplay' | 'task'): void {
  store.setAppMode(mode);
  // 侧栏主开关切换模式时，若此前固定了不同的启动默认模式，自动切回「记住上次」避免重启弹回
  if (store.defaultAppMode !== null && store.defaultAppMode !== mode) {
    store.setDefaultAppMode?.(null);
  }
}
</script>

<template>
  <!-- 顶部:品牌 + Token 状态区 -->
  <div class="sv-side-head">
    <div class="sv-brand">
      <img class="logo" src="/logo.png" alt="MoriTavern" draggable="false" />
      <h1>MORITAVERN</h1>
      <button
        v-if="connColor === 'fail'"
        type="button"
        class="sv-conn sv-conn-action sv-ml-auto"
        title="连接失败，点击重测并打开 API 连接设置"
        @click="onConnRetry"
      >
        <span class="dot" :class="connColor" />
        {{ connLabel }}
      </button>
      <span v-else class="sv-conn sv-ml-auto">
        <span class="dot" :class="connColor" />
        {{ connLabel }}
      </span>
      <!-- 抽屉关闭键:仅移动端显示(桌面端由 CSS 隐藏) -->
      <button
        class="sv-sidebar-close"
        title="收起角色库"
        aria-label="收起角色库"
        @click="store.sidebarOpen = false"
      >✕</button>
    </div>

    <!-- 侧栏只放累计用量；上下文、本轮和命中率统一由聊天顶栏展示。 -->
    <div class="sv-tokens two">
      <template v-if="appMode === 'task'">
        <div
          class="sv-token-cell"
          :class="{ 'is-toggleable': currentTaskTotalTokens >= 10_000, 'is-exact': showExact.taskCur }"
          :title="tokenTitle('当前任务累计', currentTaskTotalTokens)"
          @click="toggleExact('taskCur', currentTaskTotalTokens)"
        >
          <span class="sv-supreme pink" />
          <div>
            <b class="sv-tnum">{{ displayTokens('taskCur', currentTaskTotalTokens) }}</b>
            <span>当前任务累计</span>
          </div>
        </div>
        <div
          class="sv-token-cell"
          :class="{ 'is-toggleable': globalTaskTotalTokens >= 10_000, 'is-exact': showExact.taskAll }"
          :title="tokenTitle('全部任务累计', globalTaskTotalTokens)"
          @click="toggleExact('taskAll', globalTaskTotalTokens)"
        >
          <span class="sv-supreme pink-deep" />
          <div>
            <b class="sv-tnum">{{ displayTokens('taskAll', globalTaskTotalTokens) }}</b>
            <span>全部任务累计</span>
          </div>
        </div>
      </template>
      <template v-else>
        <div
          class="sv-token-cell"
          :class="{ 'is-toggleable': sessionTotalTokens >= 10_000, 'is-exact': showExact.rpCur }"
          :title="tokenTitle('本会话累计', sessionTotalTokens)"
          @click="toggleExact('rpCur', sessionTotalTokens)"
        >
          <span class="sv-supreme pink" />
          <div>
            <b class="sv-tnum">{{ displayTokens('rpCur', sessionTotalTokens) }}</b>
            <span>本会话累计</span>
          </div>
        </div>
        <div
          class="sv-token-cell"
          :class="{ 'is-toggleable': globalTotalTokens >= 10_000, 'is-exact': showExact.rpAll }"
          :title="tokenTitle('全局累计', globalTotalTokens)"
          @click="toggleExact('rpAll', globalTotalTokens)"
        >
          <span class="sv-supreme pink-deep" />
          <div>
            <b class="sv-tnum">{{ displayTokens('rpAll', globalTotalTokens) }}</b>
            <span>全局累计</span>
          </div>
        </div>
      </template>
    </div>
  </div>

  <!-- 顶层模式切换:角色扮演 / 任务（带平滑滑移指示块） -->
  <div ref="appModeRef" class="sv-appmode" :class="{ 'has-thumb': appModeHasThumb }">
    <span class="sv-seg-thumb" :style="appModeThumbStyle" aria-hidden="true" />
    <button
      :class="{ active: appMode === 'roleplay' }"
      title="角色扮演模式:与角色进行沉浸式对话与文学创作"
      @click="switchMainAppMode('roleplay')"
    >
      <span class="sv-appmode-idx sv-tnum">01</span>角色扮演
    </button>
    <button
      :class="{ active: appMode === 'task' }"
      title="任务模式：下达目标，自动拆解计划并派子智能体执行"
      @click="switchMainAppMode('task')"
    >
      <span class="sv-appmode-idx sv-tnum">02</span>任务
      <span
        v-if="activeTaskBadgeCount > 0"
        class="sv-appmode-badge sv-tnum"
        :title="`有 ${activeTaskBadgeCount} 个运行中或待处理任务`"
      >{{ activeTaskBadgeCount }}</span>
    </button>
  </div>
</template>

<style scoped>
.sv-brand { gap: var(--space-1-5); min-width: 0; }
.sv-brand h1 { font-size: var(--text-sm); letter-spacing: 0.04em; white-space: nowrap; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.sv-conn { padding: 2px var(--space-1-5); font-size: 11px; }
.sv-appmode { position: relative; }
.sv-appmode button { position: relative; z-index: 1; gap: 5px; }
.sv-appmode-idx { margin-right: 3px; opacity: 0.75; }
.sv-appmode.has-thumb button.active { background: transparent; box-shadow: none; }
.sv-conn-action {
  border: 0;
  background: transparent;
  padding: 0;
  font: inherit;
  cursor: pointer;
  text-decoration: underline;
  text-underline-offset: 2px;
}
.sv-conn-action:hover {
  color: var(--sv-red);
}
.sv-appmode-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 16px;
  height: 16px;
  margin-left: var(--space-1);
  padding: 0 var(--space-1);
  background: var(--sv-red);
  color: var(--sv-white);
  font-size: var(--text-2xs);
  font-weight: 800;
  line-height: 1;
}
.sv-token-cell.is-toggleable {
  cursor: pointer;
  user-select: none;
}
.sv-token-cell.is-exact b {
  font-size: var(--text-xs);
  white-space: normal;
  overflow: visible;
  text-overflow: clip;
  word-break: break-all;
}
</style>
