<script setup lang="ts">
// 设置区:界面(主题/配色/默认模式/任务工作日志默认档/Agent 面板/安全 HTML 渲染/角色卡 JS 授权管理)。
import { useAppStore } from '../../store';
import { storeToRefs } from 'pinia';
import type { useDataManager } from '../../composables/useDataManager';
import {
  setThemeMode,
  themeMode,
  setPalette,
  selectPalette,
  clearAutoDarkMode,
  paletteId,
  motionMode,
  setMotionMode,
  systemPrefersDark,
  type ThemeMode,
  type MotionMode,
} from '../../theme';
import { PALETTES, paletteById } from '../../theme/palettes';
import { TRANSCRIPT_MODE_LABELS, TRANSCRIPT_MODES, TRANSCRIPT_MODE_TITLES } from '../../utils/taskTranscript';
import { useQuickBar } from '../../utils/quickBar';
import type { ChatLayoutStyle, HtmlRenderDepth } from '../../stores/uiPrefs';

const CHAT_LAYOUT_OPTIONS: Array<{ value: ChatLayoutStyle; label: string }> = [
  { value: 'theater', label: '剧场书卷（去气泡）' },
  { value: 'bubble', label: '经典气泡' },
];

const HTML_DEPTH_OPTIONS: Array<{ value: HtmlRenderDepth; label: string }> = [
  { value: 3, label: '最近 3 楼' },
  { value: 5, label: '最近 5 楼（推荐）' },
  { value: 10, label: '最近 10 楼' },
  { value: 0, label: '全部楼层' },
];

const props = withDefaults(defineProps<{
  /** useDataManager 的返回对象(壳共享实例,本区仅用 characterLabel / 撤销授权) */
  state: ReturnType<typeof useDataManager>;
  /** 是否显示(embedded 模式按 activeSection 切换;standalone 恒 true) */
  show?: boolean;
}>(), {
  show: true,
});

const { characterLabel, confirmRevokeScriptAuthorization } = props.state;

const store = useAppStore();
const { scriptAuthorizations } = storeToRefs(store);
const quickBar = useQuickBar();

/** 主题三档(NIGHT-1)。'system' 是默认值,与 web/public/theme-boot.js 的 DEFAULT_MODE 一致。 */
const THEME_OPTIONS: Array<{ value: ThemeMode; label: string }> = [
  { value: 'system', label: '跟随系统' },
  { value: 'light', label: '浅色' },
  { value: 'dark', label: '深色' },
];

/** 切明暗档:若当前配色是"只做深色"的(曜石暗房),切到浅色时先回落默认配色 */
function onThemeMode(next: ThemeMode): void {
  clearAutoDarkMode();
  const willBeLight = next === 'light' || (next === 'system' && !systemPrefersDark());
  if (willBeLight && paletteById(paletteId.value).darkOnly) setPalette('default');
  setThemeMode(next);
}

function onPalette(id: string): void {
  selectPalette(id);
}

const MOTION_OPTIONS: Array<{ value: MotionMode; label: string }> = [
  { value: 'full', label: '完整专属动效' },
  { value: 'reduced', label: '减弱动效' },
];
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme yellow" /> 界面</div>
    <div class="sv-datalist">
      <div class="sv-data-row">
        <div class="info">
          <b>默认模式</b>
          <span>决定每次启动 MoriTavern 后默认进入的模式（未设置时按上次使用过的模式进入）。点击即切换并保存，首次启动的引导里选的也是这一项。</span>
        </div>
        <div class="flex items-center gap-2 shrink-0 whitespace-nowrap">
          <button
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': store.defaultAppMode === 'roleplay' }"
            :aria-pressed="store.defaultAppMode === 'roleplay'"
            @click="store.setDefaultAppMode('roleplay')"
          >
            角色扮演
          </button>
          <button
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': store.defaultAppMode === 'task' }"
            :aria-pressed="store.defaultAppMode === 'task'"
            @click="store.setDefaultAppMode('task')"
          >
            任务
          </button>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>主题</b>
          <span>跟随系统时按系统明暗自动切换；各套配色的对比度均有机器门禁守卫。只影响界面显示，不改任何数据。</span>
        </div>
        <div class="flex items-center gap-2 flex-wrap justify-end min-w-0">
          <button
            v-for="opt in THEME_OPTIONS"
            :key="opt.value"
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': themeMode === opt.value }"
            :aria-pressed="themeMode === opt.value"
            @click="onThemeMode(opt.value)"
          >
            {{ opt.label }}
          </button>
        </div>
      </div>
      <div class="sv-data-row sv-palette-row">
        <div class="info">
          <b>主题世界观</b>
          <span>五套精选世界观（森屿木屋 / 实体合成器 / 重浮雕陶瓷 / 晨露晶透 / 深海液态玻璃），每套均精调日光浅色与护眼黑夜模式。</span>
        </div>
        <div class="sv-palette-grid">
          <button
            v-for="p in PALETTES"
            :key="p.id"
            type="button"
            class="sv-palette-card"
            :class="{ 'sv-btn-on': paletteId === p.id }"
            :aria-pressed="paletteId === p.id"
            :title="p.hint"
            @click="onPalette(p.id)"
          >
            <span class="sv-palette-top">
              <span class="sv-palette-swatches" aria-hidden="true">
                <i :style="{ background: p.swatch[0] }" />
                <i :style="{ background: p.swatch[1] }" />
                <i :style="{ background: p.swatch[2] }" />
              </span>
              <span class="sv-palette-tag">{{ p.tag }}</span>
            </span>
            <span class="sv-palette-meta">
              <span class="sv-palette-name">{{ p.name }} <small class="sv-palette-motion">{{ p.motionLabel }}</small></span>
              <span class="sv-palette-hint">{{ p.hint }}</span>
            </span>
          </button>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>对话阅读排版</b>
          <span>剧场书卷模式隐去 AI 聊天气泡框、呈现实体轻小说般的清爽通栏阅读感；偏爱传统对话气泡可随时切回经典气泡。</span>
        </div>
        <div class="flex items-center gap-2 shrink-0 whitespace-nowrap">
          <button
            v-for="opt in CHAT_LAYOUT_OPTIONS"
            :key="opt.value"
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': store.chatLayoutStyle === opt.value }"
            :aria-pressed="store.chatLayoutStyle === opt.value"
            @click="store.setChatLayoutStyle(opt.value)"
          >
            {{ opt.label }}
          </button>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>界面动效</b>
          <span>为不同世界观启用专属 60fps 物理入场与按压反馈；老旧设备或偏爱静止阅读时可切为减弱动效。</span>
        </div>
        <div class="flex items-center gap-2 shrink-0 whitespace-nowrap">
          <button
            v-for="opt in MOTION_OPTIONS"
            :key="opt.value"
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': motionMode === opt.value }"
            :aria-pressed="motionMode === opt.value"
            @click="setMotionMode(opt.value)"
          >
            {{ opt.label }}
          </button>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>自定义快捷栏（Quick Bar）</b>
          <span>在聊天输入框上方自由钉入常用功能（小手机、世界书、记忆表等）、扩展挂件或自定义快捷指令；支持常驻横滑或折叠按需弹出，默认关闭不占阅读空间。</span>
        </div>
        <div class="flex items-center gap-2 shrink-0 whitespace-nowrap">
          <button
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': quickBar.config.value.enabled }"
            :aria-pressed="quickBar.config.value.enabled"
            @click="quickBar.setEnabled(!quickBar.config.value.enabled)"
          >
            {{ quickBar.config.value.enabled ? '已启用' : '已关闭' }}
          </button>
          <button
            type="button"
            class="sv-btn ghost"
            @click="quickBar.openManager()"
          >
            配置按钮…
          </button>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>Agent 面板</b>
          <span>角色扮演与任务模式共用：生成或执行时自动展开，展示步骤、推理链、调用记录与工具授权</span>
        </div>
        <button class="sv-btn ghost" @click="store.toggleAgentPanel()">
          {{ store.agentPanelOpen ? '展开中' : '已折叠' }}
        </button>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>任务执行过程显示 <span class="sv-tag sv-mode-badge">任务模式</span></b>
          <span>没单独设过档位的任务按这里的默认值显示；任务详情顶栏可以只改当前任务，互不影响。</span>
        </div>
        <div class="flex items-center gap-2 shrink-0 whitespace-nowrap">
          <button
            v-for="m in TRANSCRIPT_MODES"
            :key="m"
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': store.taskTranscriptMode === m }"
            :aria-pressed="store.taskTranscriptMode === m"
            :title="TRANSCRIPT_MODE_TITLES[m]"
            @click="store.setDefaultTaskTranscriptMode(m)"
          >
            {{ TRANSCRIPT_MODE_LABELS[m] }}
          </button>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>安全 HTML 渲染 <span class="sv-tag sv-mode-badge">角色扮演</span></b>
          <span>应用角色卡正则替换并清理 script/style 属性、事件处理器、javascript URL 与外部资源；不代表允许 JavaScript。开关按角色卡记忆，未设置的角色卡回退全局默认</span>
        </div>
        <button type="button" class="sv-btn ghost" :aria-pressed="store.renderHtml" @click="store.toggleRenderHtml()">
          {{ store.renderHtml ? '已开启' : '已关闭' }}
        </button>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>前端渲染深度 <span class="sv-tag sv-mode-badge">角色扮演</span></b>
          <span>仅对最近 N 条消息渲染重型 HTML 与角色卡 iframe 界面，更早楼层保留正文并可按需点开单楼界面，显著缓解手机端长聊卡顿与发热。</span>
        </div>
        <div class="flex items-center gap-2 flex-wrap justify-end min-w-0">
          <button
            v-for="opt in HTML_DEPTH_OPTIONS"
            :key="opt.value"
            type="button"
            class="sv-btn ghost"
            :class="{ 'sv-btn-on': store.htmlRenderDepth === opt.value }"
            :aria-pressed="store.htmlRenderDepth === opt.value"
            @click="store.setHtmlRenderDepth(opt.value)"
          >
            {{ opt.label }}
          </button>
        </div>
      </div>
      <div class="sv-data-row" style="align-items: flex-start">
        <div class="info">
          <b>角色卡 JavaScript 授权 <span class="sv-tag sv-mode-badge">角色扮演</span></b>
          <span>默认禁用；按角色 ID 与脚本哈希授权，内容变化后自动失效。授权记录仅保存在当前浏览器配置中。</span>
          <div v-if="scriptAuthorizations.length" style="display: grid; gap: var(--space-2); margin-top: var(--space-2-5)">
            <div v-for="grant in scriptAuthorizations" :key="grant.characterId" class="flex items-center gap-2">
              <span>{{ characterLabel(grant.characterId) }} · {{ new Date(grant.authorizedAt).toLocaleString('zh-CN', { hour12: false }) }}</span>
              <button type="button" class="sv-btn ghost sv-btn-sm" @click="confirmRevokeScriptAuthorization(grant.characterId)">撤销</button>
            </div>
          </div>
          <span v-else>暂无已授权角色卡。</span>
        </div>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>后台生成完成通知</b>
          <span>切到后台或锁屏等长回复时，生成结束自动发送系统通知（Android 原生通知 / Windows 任务栏提醒），防止烧屏且不错过回复。</span>
        </div>
        <button
          type="button"
          class="sv-btn ghost"
          :class="{ 'sv-btn-on': store.notifyOnBackgroundReply }"
          :aria-pressed="store.notifyOnBackgroundReply"
          @click="store.setNotifyOnBackgroundReply(!store.notifyOnBackgroundReply)"
        >
          {{ store.notifyOnBackgroundReply ? '已开启' : '已关闭' }}
        </button>
      </div>
      <div class="sv-data-row">
        <div class="info">
          <b>退出应用</b>
          <span>结束 MoriTavern 进程（正在生成或执行中的任务会被中断）。Android 上也可连按两次返回键退出。</span>
        </div>
        <button type="button" class="sv-btn danger" @click="store.exitConfirmOpen = true">退出 MoriTavern</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sv-mode-badge {
  margin-left: var(--space-1-5);
  vertical-align: middle;
}
.sv-palette-row {
  flex-direction: column;
  align-items: stretch;
}
.sv-palette-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
  gap: var(--space-2);
  width: 100%;
}
.sv-palette-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
  padding: var(--space-2-5);
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  text-align: left;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background-color var(--dur-fast) var(--ease-standard), box-shadow var(--dur-fast) var(--ease-standard);
}
.sv-palette-card:hover {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
}
.sv-palette-card.sv-btn-on {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  box-shadow: inset 3px 0 0 var(--sv-pink-deep);
}
.sv-palette-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  width: 100%;
}
.sv-palette-swatches {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  flex-shrink: 0;
}
.sv-palette-swatches i {
  width: 14px;
  height: 14px;
  border-radius: 999px;
  border: 1px solid var(--sv-line-strong);
  display: block;
}
.sv-palette-tag {
  font-size: var(--text-2xs);
  padding: 0 var(--space-1-5);
  border-radius: var(--radius);
  background: var(--sv-surface);
  color: var(--sv-ink-dim);
  line-height: 1.5;
  white-space: nowrap;
}
.sv-palette-meta {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  min-width: 0;
}
.sv-palette-name {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-1-5);
  font-size: var(--text-sm);
  font-weight: 700;
  color: var(--sv-ink);
  line-height: 1.3;
}
.sv-palette-motion {
  font-size: var(--text-2xs);
  font-weight: 500;
  color: var(--sv-ink-faint);
}
.sv-palette-card.sv-btn-on .sv-palette-name {
  color: var(--sv-pink-deep);
}
.sv-palette-hint {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
  line-height: 1.4;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
</style>
