<script setup lang="ts">
// 可自定义快捷栏（Quick Bar / QR Bar）：
// - displayMode === 'always'      → 输入框正上方常驻单行横滑胶囊条
// - displayMode === 'collapsible' → 输入栏折叠按钮按需向上弹出的胶囊面板（对齐 ST QR 栏体验）
// 支持 4 类统一来源：内置高频功能、自定义快捷语/斜杠命令、扩展挂件（Widget）、SDK 运行期动作，
// 并可选并入当前角色卡已授权的 tavern_helper 脚本按钮。
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { toggleDarkMode } from '../theme';
import { showToast } from '../composables/useFeedback';
import { triggerCardScriptButton, useCardScriptButtons } from '../utils/cardScriptButtons';
import {
  useQuickBar,
  type BuiltinQuickBarActionId,
  type QuickBarItem,
  type QuickBarRuntimeAction,
} from '../utils/quickBar';

const props = withDefaults(defineProps<{
  /** 仅 displayMode === 'collapsible' 时控制展开态 */
  expanded?: boolean;
}>(), {
  expanded: false,
});

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'fill-prompt', payload: string, autoSend: boolean): void;
}>();

const store = useAppStore();
const { currentSessionId, currentCharacterId, currentScriptAuthorized } = storeToRefs(store);
const { config, visibleItems, runtimeActions, openManager } = useQuickBar();
const cardButtons = useCardScriptButtons();

const activeCardButtons = computed(() =>
  config.value.includeCardScripts && currentScriptAuthorized.value ? cardButtons.value : [],
);

const isAlways = computed(() => config.value.enabled && config.value.displayMode === 'always');
const isCollapsibleOpen = computed(
  () => config.value.enabled && config.value.displayMode === 'collapsible' && props.expanded,
);

const totalCount = computed(
  () => visibleItems.value.length + runtimeActions.value.length + activeCardButtons.value.length,
);

function dispatchModal(flag: 'worldBooksOpen' | 'scriptsOpen' | 'quickRepliesOpen' | 'assetsOpen'): void {
  window.dispatchEvent(new CustomEvent('kedai:open-modal', { detail: flag }));
}

function runBuiltin(action: BuiltinQuickBarActionId): void {
  switch (action) {
    case 'phoneSim':
      if (!currentSessionId.value) {
        showToast('请先进入一个会话再打开剧情小手机', 'info');
        return;
      }
      store.openPhoneSim();
      return;
    case 'worldBooks':
      dispatchModal('worldBooksOpen');
      return;
    case 'memory':
      store.openMemory();
      return;
    case 'authorNote':
      if (!currentSessionId.value) {
        showToast('请先进入一个会话再配置作者注', 'info');
        return;
      }
      window.dispatchEvent(new Event('kedai:open-author-note'));
      return;
    case 'imageGallery':
      store.openImageGallery();
      return;
    case 'imageGen':
      store.openSettingsAt('imageGen');
      return;
    case 'scripts':
      dispatchModal('scriptsOpen');
      return;
    case 'promptInspector':
      if (!currentSessionId.value) {
        showToast('请先进入一个会话再查看请求透视镜', 'info');
        return;
      }
      window.dispatchEvent(new Event('kedai:open-prompt-inspector'));
      return;
    case 'quickReplies':
      dispatchModal('quickRepliesOpen');
      return;
    case 'groupChat':
      store.openGroupChat();
      return;
    case 'branchTree':
      store.openBranchTree();
      return;
    case 'assets':
      dispatchModal('assetsOpen');
      return;
    case 'audio':
      window.dispatchEvent(new Event('kedai:toggle-audio'));
      return;
    case 'toggleTheme': {
      const dark = toggleDarkMode();
      showToast(dark ? '已切换为黑夜模式' : '已切换为浅色模式', 'info');
      return;
    }
    case 'newSession':
      if (!currentCharacterId.value) {
        showToast('请先选择一个角色卡', 'info');
        return;
      }
      void store.newSession();
      return;
    case 'settings':
      window.dispatchEvent(new Event('kedai:nav-settings'));
      return;
  }
}

function onItemClick(item: QuickBarItem): void {
  if (config.value.displayMode === 'collapsible') emit('close');
  if (item.kind === 'builtin' && item.builtinAction) {
    runBuiltin(item.builtinAction);
    return;
  }
  if (item.kind === 'prompt' && item.payload) {
    emit('fill-prompt', item.payload, Boolean(item.autoSend));
    return;
  }
  if (item.kind === 'widget' && item.widgetId) {
    window.dispatchEvent(new CustomEvent('kedai:open-widget', { detail: item.widgetId }));
  }
}

function onRuntimeClick(act: QuickBarRuntimeAction): void {
  if (config.value.displayMode === 'collapsible') emit('close');
  try {
    act.onClick();
  } catch (e: unknown) {
    showToast(`扩展按钮执行失败：${e instanceof Error ? e.message : String(e)}`, 'error');
  }
}

function onCardScriptClick(name: string): void {
  if (config.value.displayMode === 'collapsible') emit('close');
  triggerCardScriptButton(name);
}

function onOpenManager(): void {
  if (config.value.displayMode === 'collapsible') emit('close');
  openManager();
}
</script>

<template>
  <!-- 形态一：常驻单行横滑快捷条 -->
  <div v-if="isAlways" class="sv-qbar-strip" role="toolbar" aria-label="自定义快捷栏">
    <div class="sv-qbar-scroll">
      <button
        v-for="item in visibleItems"
        :key="item.id"
        type="button"
        class="sv-qbar-pill"
        :title="item.kind === 'prompt' ? `${item.autoSend ? '点击直发' : '点击填入'}：${item.payload}` : item.label"
        @click="onItemClick(item)"
      >
        <span v-if="item.icon" class="sv-qbar-ico" aria-hidden="true">{{ item.icon }}</span>
        <span>{{ item.label }}</span>
      </button>
      <button
        v-for="act in runtimeActions"
        :key="`sdk:${act.id}`"
        type="button"
        class="sv-qbar-pill is-sdk"
        :title="act.title || act.label"
        @click="onRuntimeClick(act)"
      >
        <span v-if="act.icon" class="sv-qbar-ico" aria-hidden="true">{{ act.icon }}</span>
        <span>{{ act.label }}</span>
      </button>
      <button
        v-for="btn in activeCardButtons"
        :key="`card:${btn.name}`"
        type="button"
        class="sv-qbar-pill is-card"
        :title="btn.scriptName ? `${btn.scriptName} · ${btn.name}` : btn.name"
        @click="onCardScriptClick(btn.name)"
      >
        <span>{{ btn.name }}</span>
      </button>
      <span v-if="totalCount === 0" class="sv-qbar-empty">暂无显示项，点右侧管理添加</span>
    </div>
    <button
      type="button"
      class="sv-qbar-cfg-btn"
      aria-label="自定义快捷栏"
      title="自定义快捷栏（增删/排序/显隐）"
      @click="onOpenManager"
    >
      <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M12 20h9" />
        <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4 12.5-12.5z" />
      </svg>
    </button>
  </div>

  <!-- 形态二：折叠按需弹出胶囊面板 -->
  <Transition name="sv-pop">
    <div v-if="isCollapsibleOpen" class="sv-qbar-panel" role="region" aria-label="快捷栏面板">
      <div class="sv-qbar-panel-head">
        <span class="sv-qbar-panel-title">快捷栏 <b class="sv-tnum">{{ totalCount }}</b></span>
        <div class="sv-qbar-panel-ops">
          <button type="button" class="sv-qbar-panel-link" @click="onOpenManager">管理…</button>
          <button type="button" class="sv-qbar-panel-close" aria-label="收起快捷栏" @click="emit('close')">✕</button>
        </div>
      </div>
      <div v-if="totalCount > 0" class="sv-qbar-panel-grid">
        <button
          v-for="item in visibleItems"
          :key="item.id"
          type="button"
          class="sv-qbar-pill is-panel"
          :title="item.kind === 'prompt' ? `${item.autoSend ? '点击直发' : '点击填入'}：${item.payload}` : item.label"
          @click="onItemClick(item)"
        >
          <span v-if="item.icon" class="sv-qbar-ico" aria-hidden="true">{{ item.icon }}</span>
          <span>{{ item.label }}</span>
        </button>
        <button
          v-for="act in runtimeActions"
          :key="`sdk:${act.id}`"
          type="button"
          class="sv-qbar-pill is-panel is-sdk"
          :title="act.title || act.label"
          @click="onRuntimeClick(act)"
        >
          <span v-if="act.icon" class="sv-qbar-ico" aria-hidden="true">{{ act.icon }}</span>
          <span>{{ act.label }}</span>
        </button>
        <button
          v-for="btn in activeCardButtons"
          :key="`card:${btn.name}`"
          type="button"
          class="sv-qbar-pill is-panel is-card"
          :title="btn.scriptName ? `${btn.scriptName} · ${btn.name}` : btn.name"
          @click="onCardScriptClick(btn.name)"
        >
          <span>{{ btn.name }}</span>
        </button>
      </div>
      <div v-else class="sv-qbar-panel-empty">
        暂无可见按钮，点右上角「管理…」自由挑选常用功能、挂件或快捷指令
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.sv-qbar-strip {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 6px;
}
.sv-qbar-scroll {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  overflow-x: auto;
  scrollbar-width: none;
  -webkit-overflow-scrolling: touch;
  padding: 1px 0;
}
.sv-qbar-scroll::-webkit-scrollbar {
  display: none;
}
.sv-qbar-pill {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid var(--sv-line-strong);
  border-radius: 999px;
  background: var(--sv-white);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-weight: 600;
  white-space: nowrap;
  cursor: pointer;
  transition: border-color var(--dur-fast) var(--ease-standard), background var(--dur-fast) var(--ease-standard);
}
.sv-qbar-pill:hover,
.sv-qbar-pill:active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.sv-qbar-pill.is-card {
  border-style: dashed;
}
.sv-qbar-pill.is-panel {
  height: 32px;
  padding: 0 12px;
  border-radius: 10px;
}
.sv-qbar-ico {
  font-size: 13px;
  line-height: 1;
}
.sv-qbar-empty {
  font-size: 11px;
  color: var(--sv-ink-faint);
  padding: 0 4px;
}
.sv-qbar-cfg-btn {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border: 1px solid var(--sv-line);
  border-radius: 999px;
  background: var(--sv-surface);
  color: var(--sv-ink-faint);
  cursor: pointer;
}
.sv-qbar-cfg-btn:hover,
.sv-qbar-cfg-btn:active {
  border-color: var(--sv-pink-deep);
  color: var(--sv-pink-deep);
}

/* 折叠弹出式快捷胶囊面板 */
.sv-qbar-panel {
  margin-bottom: 8px;
  padding: 10px 12px 12px;
  border: 1px solid var(--sv-line-strong);
  border-radius: 16px;
  background: var(--sv-white);
  box-shadow: var(--shadow-lg);
}
.sv-qbar-panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
}
.sv-qbar-panel-title {
  font-size: var(--text-xs);
  font-weight: 700;
  color: var(--sv-ink-soft);
}
.sv-qbar-panel-title b {
  margin-left: 4px;
  color: var(--sv-ink-faint);
  font-weight: 600;
}
.sv-qbar-panel-ops {
  display: flex;
  align-items: center;
  gap: 8px;
}
.sv-qbar-panel-link {
  border: 0;
  background: transparent;
  padding: 2px 6px;
  border-radius: 6px;
  color: var(--sv-pink-deep);
  font-size: var(--text-xs);
  font-weight: 700;
  cursor: pointer;
}
.sv-qbar-panel-link:hover,
.sv-qbar-panel-link:active {
  background: var(--sv-pink-light);
}
.sv-qbar-panel-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border: 0;
  border-radius: 999px;
  background: var(--sv-surface);
  color: var(--sv-ink-dim);
  font-size: 12px;
  cursor: pointer;
}
.sv-qbar-panel-grid {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
}
.sv-qbar-panel-empty {
  padding: 10px 4px;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
</style>
