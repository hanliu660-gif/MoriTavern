<script setup lang="ts">
import ScriptPanelIcon from './ScriptPanelIcon.vue';
// 独立可见酒馆脚本控制面板弹窗（Route B）：
// 在隔离沙箱（/resource-frame.html，无 allow-same-origin、无宿主 token）的真实可见视口中运行
// 含悬浮球 / Shadow DOM / 设置面板的酒馆助手脚本，接通持久化 localStorage 桥与 TavernHelper
// 预设读写（getPreset / updatePresetWith / getPresetManager）RPC，绝不穿透修改宿主主页面 DOM。
import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';
import type { CharacterRecord, RegexScript } from '../api/types';
import { useDialogFocus } from '../composables/useDialogFocus';
import { savePanelSwitches } from '../composables/presetSwitches';
import { showToast } from '../composables/useFeedback';
import type { ScriptPanelTarget } from '../composables/useGlobalTavernScripts';
import {
  characterGreetingsOf,
  sanitizePlaneObject,
  type MvuVarsSnapshot,
  type ResourceEntry,
} from '../composables/resourceFrameUtils';
import type { TavernRuntimeHub } from '../composables/useTavernRuntimeHub';
import { unwrapStatTree } from '../mvu/unwrap';
import { applyResourceSync, flushResourceStore, loadResourceSnapshot, type ResourceSyncMessage } from '../resourceStore';
import { applyScriptLocalStorageOp, readScriptLocalStorage } from '../sandbox/dom-rpc';
import {
  requestSandboxReload,
  syncSandboxLocalStorage,
} from '../utils/sandboxOutboundBridge';
import {
  analyzeTavernScriptCapabilities,
  buildScriptPanelDocument,
} from '../utils/tavernScriptDetect';
import type { TavernRuntimeSnapshot } from '../utils/tavernRuntimeTypes';

const props = defineProps<{
  target: ScriptPanelTarget | null;
  runtimeHub: TavernRuntimeHub;
  buildCompatScript: (snapshot: TavernRuntimeSnapshot, nonce: string) => Promise<string> | string;
  currentCharacter: CharacterRecord | null;
  currentCharacterId: string | null;
  sessionId: string | null;
  messages: Array<{ id: string | number; role: string; content: string }>;
  mvuVariables: MvuVarsSnapshot | null;
  userName: string;
  onMvuReplace?: (data: MvuVarsSnapshot) => void;
  onCardSend?: (text: string) => void;
  onCardFill?: (text: string) => void;
  onSwitchGreeting?: (idx: number) => void | Promise<void>;
  onUpdateMessage?: (messageId: number, content: string) => void | Promise<void>;
  onContinue?: () => void | Promise<void>;
  onSaveGlobalRegex?: (scripts: RegexScript[]) => Promise<void> | void;
  onPresetChanged?: () => Promise<void> | void;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

const modalMask = ref<HTMLElement | null>(null);
const frameRef = ref<HTMLIFrameElement | null>(null);
const reloadSeq = ref(0);
const frameError = ref('');
const shortcut = computed(() => props.target?.fromShortcut === true);
const frameButtons = ref<Array<{ name: string }> | null>(null);
const declared = computed(() => props.target?.buttons?.filter(b => b.visible !== false) ?? []);
const buttons = computed(() => frameButtons.value ?? declared.value);
const selected = computed(() => declared.value.find(b => b.name.trim() === props.target?.initialButton?.trim()));
const stage = ref<'waiting' | 'open' | 'manual'>('waiting');
const waiting = computed(() => shortcut.value && stage.value === 'waiting');
const manual = computed(() => shortcut.value && stage.value === 'manual');
let fallbackTimer = 0;
let mounted = false;
let failed = false;

function panelFailed(message: string): void {
  if (failed) return;
  failed = true;
  window.clearTimeout(fallbackTimer);
  frameError.value = message;
  if (shortcut.value) {
    close();
    showToast(message, 'error');
  }
}

function offerManual(delay: number): void {
  window.clearTimeout(fallbackTimer);
  if (!waiting.value) return;
  fallbackTimer = window.setTimeout(() => {
    if (waiting.value) stage.value = 'manual';
  }, delay);
}

watch(frameRef, frame => {
  stage.value = 'waiting';
  mounted = false;
  failed = false;
  frameButtons.value = null;
  frameError.value = '';
  // 资源加载失败时仍可关闭或重试，保留同一帧以兼容慢启动脚本。
  if (frame) offerManual(4000);
});

const storeKey = computed(() => {
  const target = props.target;
  if (!target) return 'script-panel:none';
  const namespace = target.scope === 'global' ? '' : target.scope + ':';
  return 'script-panel:' + namespace + target.id;
});

let storageDirty = false;
let reloadDebounceTimer: number | null = null;

function flushSandboxReload(immediate = false): void {
  if (reloadDebounceTimer !== null) {
    window.clearTimeout(reloadDebounceTimer);
    reloadDebounceTimer = null;
  }
  if (!storageDirty) return;
  if (immediate) {
    storageDirty = false;
    requestSandboxReload();
    return;
  }
  reloadDebounceTimer = window.setTimeout(() => {
    reloadDebounceTimer = null;
    if (!storageDirty) return;
    storageDirty = false;
    requestSandboxReload();
  }, 1200);
}

const close = (): void => {
  window.clearTimeout(fallbackTimer);
  flushResourceStore(storeKey.value);
  flushSandboxReload(true);
  emit('close');
};
useDialogFocus(modalMask, close);

const capabilities = computed(() =>
  props.target
    ? analyzeTavernScriptCapabilities(props.target.content, props.target.buttons?.length ?? 0)
    : null,
);

const hasPresetSwitches = computed(() => props.target?.scope === 'preset' &&
  props.target.content.includes('chatCompletionSettings') && props.target.content.includes('saveSettingsDebounced'));
function explainSwitches() {
  showToast('点击预设条目并确认后，所有共用角色的下一次回复都会使用新开关。面板里的缓存、思考、总结设置和小纸条由脚本处理，森屿不会自动把它们加入请求。', 'info', 8000);
}

const scopeLabel = computed(() => {
  if (!props.target) return '';
  if (props.target.scope === 'global') return '全局脚本';
  if (props.target.scope === 'preset') return '预设脚本';
  return '角色卡脚本';
});

const nonce = computed(() =>
  props.target ? `sp_${props.target.id.replace(/[^a-zA-Z0-9_-]/g, '_').slice(0, 32)}_${reloadSeq.value}` : '',
);

const frameSrc = computed(() =>
  nonce.value ? `/resource-frame.html#${encodeURIComponent(nonce.value)}` : 'about:blank',
);

const dummyScrollArea: Ref<HTMLElement | null> = ref(null);
const charRef = computed(() => props.currentCharacter);
const charIdRef = computed(() => props.currentCharacterId);
const sessionIdRef = computed(() => props.sessionId);
const messagesRef = computed(() => props.messages);
const mvuRef = computed(() => props.mvuVariables);
const userNameRef = computed(() => props.userName);

type TavernRpcInstance = ReturnType<typeof import('../composables/useTavernFrameRpc').createTavernFrameRpc>;
let rpcInst: TavernRpcInstance | null = null;
let rpcPromise: Promise<TavernRpcInstance> | null = null;
let currentEntry: ResourceEntry | null = null;
let savingSwitches = false;

function ensureRpc(): Promise<TavernRpcInstance> {
  if (!rpcPromise) {
    rpcPromise = import('../composables/useTavernFrameRpc').then(async (m) => {
      await m.preloadTavernSlashBridge?.();
      rpcInst = m.createTavernFrameRpc({
        scrollArea: dummyScrollArea,
        currentCharacter: charRef,
        currentCharacterId: charIdRef,
        sessionId: sessionIdRef,
        messages: messagesRef,
        mvuVariables: mvuRef,
        userName: userNameRef,
        runtimeHub: props.runtimeHub,
        buildCompatScript: props.buildCompatScript,
        onMvuReplace: props.onMvuReplace,
        onCardSend: props.onCardSend,
        onCardFill: props.onCardFill,
        onSwitchGreeting: props.onSwitchGreeting,
        onUpdateMessage: props.onUpdateMessage,
        onContinue: props.onContinue,
        onSaveGlobalRegex: props.onSaveGlobalRegex,
        onPresetChanged: props.onPresetChanged,
        onPresetSwitches: async (entry, request) => {
          const target = props.target;
          const character = props.currentCharacterId;
          if (target?.scope !== 'preset' || savingSwitches) return false;
          const current = () => currentEntry === entry && entry.frame.isConnected &&
            props.target === target && props.currentCharacterId === character && !failed
            ? props.runtimeHub.currentScriptPreset() : null;
          savingSwitches = true;
          try {
            return await savePanelSwitches(request, current, character ?? '', props.onPresetChanged);
          } finally {
            savingSwitches = false;
          }
        },
      });
      return rpcInst;
    });
  }
  return rpcPromise;
}

function unregisterCurrent(): void {
  if (currentEntry) {
    props.runtimeHub.unregisterFrame('kedai-resource-frame-v1', currentEntry.nonce);
    currentEntry = null;
  }
  window.clearTimeout(fallbackTimer);
}

async function bootPanelFrame(): Promise<void> {
  const target = props.target;
  const frame = frameRef.value;
  const win = frame?.contentWindow;
  if (!target || !frame || !win) return;

  const activeNonce = nonce.value;
  const key = storeKey.value;
  frameError.value = '';
  try {
    const isDark =
      typeof document !== 'undefined' && document.documentElement.getAttribute('data-theme') === 'dark';
    const html = buildScriptPanelDocument({
      name: target.name,
      content: target.content,
      info: target.info,
      dark: isDark,
      shortcut: shortcut.value,
      buttons: target.buttons,
      actionButton: target.actionOnly && shortcut.value ? selected.value?.name : undefined,
      autoOpen: shortcut.value && !target.buttons?.length && !target.initialButton,
    });
    const rawSnapshot = await loadResourceSnapshot(key);
    const sharedLocal = readScriptLocalStorage();
    const snapshot = {
      ...rawSnapshot,
      local: { ...sharedLocal, ...(rawSnapshot.local ?? {}) },
    };
    const list = props.messages ?? [];
    const lastId = Math.max(0, list.length - 1);
    const ch = props.currentCharacter;
    const greetings = characterGreetingsOf(ch);
    const charData = ch
      ? sanitizePlaneObject({
          name: ch.chara_name || ch.name,
          creator: ch.creator ?? null,
          character_version: ch.character_version ?? null,
          creator_notes: ch.creator_notes ?? null,
        })
      : null;
    const rawMvu = props.mvuVariables;
    const mvuSnapshot = rawMvu
      ? {
          stat_data: sanitizePlaneObject(unwrapStatTree(rawMvu.stat_data ?? {})),
          display_data: sanitizePlaneObject(unwrapStatTree(rawMvu.display_data ?? rawMvu.stat_data ?? {})),
        }
      : null;

    const runtimeSnapshot = props.runtimeHub.buildSnapshot({
      currentMessageId: lastId,
      lastMessageId: lastId,
      iframeName: `TH-script-panel--${target.id}`,
      scriptId: target.id,
    });
    const compatScript = await props.buildCompatScript(runtimeSnapshot, activeNonce);

    if (nonce.value !== activeNonce || !frame.isConnected) return;

    currentEntry = {
      url: key,
      nonce: activeNonce,
      frame,
      booted: true,
      attempts: 0,
      repairs: 0,
      callStamps: [],
      callCount: 0,
    };

    win.postMessage(
      {
        channel: 'kedai-resource-frame-v1',
        nonce: activeNonce,
        type: 'boot',
        html,
        snapshot,
        charData,
        greetings,
        charName: ch?.chara_name || ch?.name || '',
        userName: props.userName || '用户',
        messageId: lastId,
        lastMessageId: lastId,
        mvu: mvuSnapshot,
        mvuUnwrapped: true,
        runtimeSnapshot,
        compatScript,
      },
      '*',
    );
    props.runtimeHub.registerFrame({
      win,
      nonce: activeNonce,
      channel: 'kedai-resource-frame-v1',
      kind: 'resource-frame',
      frame,
      messageId: lastId,
    });
  } catch {
    if (nonce.value !== activeNonce || !frame.isConnected) return;
    panelFailed('面板初始化失败，请关闭后重新打开。');
  }
}

function triggerButton(btnName: string): void {
  const evName = `script_button_${btnName}`;
  const scopedEv = props.target?.id ? `script_button_${props.target.id}_${btnName}` : '';
  const win = frameRef.value?.contentWindow;
  if (win && nonce.value) {
    if (scopedEv && scopedEv !== evName) {
      win.postMessage(
        {
          channel: 'kedai-resource-frame-v1',
          nonce: nonce.value,
          type: 'cross-event',
          name: scopedEv,
          args: [],
        },
        '*',
      );
    }
  }
  // 广播已包含当前注册帧，再单发一次会把开关型菜单立即关掉。
  props.runtimeHub.broadcastLifecycleEvent(evName);
}

function reloadPanel(): void {
  flushResourceStore(storeKey.value);
  unregisterCurrent();
  reloadSeq.value += 1;
}

function onWindowMessage(ev: MessageEvent): void {
  const frame = frameRef.value;
  if (!props.target || !frame || ev.source !== frame.contentWindow) return;
  const m = ev.data as Record<string, unknown> | null;
  if (!m || m.channel !== 'kedai-resource-frame-v1') return;
  if (failed) return;
  if (m.type === 'ready' && m.nonce === nonce.value) {
    void bootPanelFrame();
    return;
  }
  if (m.nonce !== nonce.value) return;
  if (m.type === 'kd-error' && m.kind === 'panel-module') {
    panelFailed('此脚本的依赖不可用或初始化失败，请检查脚本版本。');
    return;
  }
  if (m.type === 'script-buttons' && currentEntry?.frame === frame && Array.isArray(m.buttons)) {
    frameButtons.value = m.buttons.filter(b => b && b.visible !== false && typeof b.name === 'string' && b.name.trim())
      .map(b => ({ name: b.name }));
    return;
  }
  if (shortcut.value && currentEntry?.frame === frame) {
    if (m.type === 'panel-action-done' && props.target.actionOnly && mounted && selected.value && stage.value !== 'open') {
      close();
      return;
    }
    if (m.type === 'panel-mounted') {
      if (mounted) return;
      mounted = true;
      // 只有用户明确选择的可见按钮才触发。单个声明也可能是发送或删除。
      if (selected.value) triggerButton(selected.value.name);
      offerManual(!selected.value && buttons.value.length ? 160 : 1300);
      return;
    }
    if (m.type === 'panel-open') {
      window.clearTimeout(fallbackTimer);
      stage.value = 'open';
      return;
    }
    if (m.type === 'panel-close') {
      close();
      return;
    }
  }
  if (
    props.runtimeHub.handleFrameMessage(m, {
      channel: 'kedai-resource-frame-v1',
      nonce: nonce.value,
      win: frame.contentWindow,
    })
  ) {
    return;
  }
  if (m.type === 'store-sync') {
    const syncMsg = ev.data as ResourceSyncMessage;
    applyResourceSync(storeKey.value, syncMsg);
    if (syncMsg?.subtype === 'storage' && syncMsg.which === 'local') {
      applyScriptLocalStorageOp(syncMsg.op, syncMsg.key, syncMsg.value);
      syncSandboxLocalStorage(syncMsg.op, syncMsg.key, syncMsg.value);
      // 双马尾等酒馆插件只在 init() 读一次 localStorage（无 storage 事件监听）：
      // 防抖 + 关窗时重载后台 /sandbox.html，确保面板改完配置立刻对下一把发包生效。
      storageDirty = true;
      flushSandboxReload(false);
    }
    return;
  }
  if (m.type === 'tavern-call') {
    const entry = currentEntry;
    if (!entry) return;
    const callMsg = m as { callId?: string; method?: string; args?: unknown };
    if (rpcInst) {
      void rpcInst.handleTavernCall(entry, callMsg);
    } else {
      void ensureRpc().then((rpc) => rpc.handleTavernCall(entry, callMsg));
    }
    return;
  }
  if (m.type === 'mvu-replace') {
    const data = m.data;
    if (data && typeof data === 'object') props.onMvuReplace?.(data as MvuVarsSnapshot);
    return;
  }
  if (m.type === 'toast') {
    const text = typeof m.message === 'string' ? m.message.trim() : '';
    if (text) {
      const level = m.level === 'success' ? 'success' : m.level === 'error' ? 'error' : 'info';
      showToast(text.slice(0, 160), level);
    }
    return;
  }
  if (m.type === 'kd-error') {
    const text = typeof m.message === 'string' ? m.message.trim() : '';
    if (text && !frameError.value) {
      frameError.value = `脚本报错：${text.split(/\r?\n/)[0]?.slice(0, 180) ?? text.slice(0, 180)}`;
    }
  }
}

watch(
  storeKey,
  (_next, prevKey) => {
    if (prevKey) flushResourceStore(prevKey);
    unregisterCurrent();
    frameError.value = '';
    reloadSeq.value += 1;
  },
);

onMounted(() => window.addEventListener('message', onWindowMessage));
onBeforeUnmount(() => {
  flushResourceStore(storeKey.value);
  flushSandboxReload(true);
  window.removeEventListener('message', onWindowMessage);
  unregisterCurrent();
});
</script>

<template>
  <Teleport to="body">
    <div
      v-if="props.target"
      ref="modalMask"
      class="sv-modal-mask sv-script-panel-mask"
      :class="{ 'panel-shortcut': shortcut, 'panel-waiting': waiting }"
      role="dialog"
      aria-modal="true"
      :aria-busy="waiting"
      :aria-label="props.target.name"
      @click.self="close"
    >
      <div :class="shortcut ? 'panel-viewport' : 'sv-modal sv-script-panel-modal'">
        <div v-if="shortcut" class="panel-controls" @click.self="close">
          <template v-if="manual && !selected">
            <span v-if="!buttons.length" class="sv-script-panel-title">{{ props.target.name }}</span>
            <div v-else class="panel-choices">
              <button v-for="btn in buttons" :key="btn.name" type="button" class="sv-btn" @click="triggerButton(btn.name)">
                {{ btn.name }}
              </button>
            </div>
            <button type="button" class="sv-btn ghost" @click="reloadPanel">重载</button>
          </template>
          <span v-else-if="manual && selected && !frameError" class="panel-status" role="status">
            {{ mounted ? '已发送操作，尚未检测到界面。' : '正在等待脚本加载…' }}
          </span>
          <button v-if="hasPresetSwitches && !waiting && !manual" class="switch-help" type="button" @click="explainSwitches">预设开关需确认保存</button>
          <button type="button" class="panel-close" aria-label="关闭脚本控制面板" @click="close">✕</button>
        </div>
        <div v-else class="sv-modal-head sv-script-panel-head">
          <div class="sv-script-panel-title-wrap">
            <ScriptPanelIcon v-if="props.target.icon" :icon="props.target.icon" />
            <span v-else class="sv-supreme pink" aria-hidden="true" />
            <h3 class="sv-script-panel-title">{{ props.target.name }}</h3>
            <span class="sv-tag">{{ scopeLabel }}</span>
          </div>
          <div class="sv-script-panel-actions">
            <button
              v-for="btn in buttons"
              :key="btn.name"
              type="button"
              class="sv-btn ghost sv-btn-sm"
              :title="`触发脚本按钮「${btn.name}」`"
              @click="triggerButton(btn.name)"
            >
              {{ btn.name }}
            </button>
            <button type="button" class="sv-btn ghost sv-btn-sm" title="重载控制面板" @click="reloadPanel">
              重载
            </button>
            <button type="button" class="sv-icon-btn" aria-label="关闭脚本控制面板" @click="close">✕</button>
          </div>
        </div>

        <div v-if="!shortcut && hasPresetSwitches" class="sv-script-panel-notice">
          确认保存后，所有共用此预设的角色都会使用新开关。脚本的其他选项需由脚本自行应用。
        </div>
        <div v-else-if="!shortcut && capabilities?.hasFetchHook" class="sv-script-panel-notice">
          说明：本脚本包含 ST 浏览器发包劫持（拦截 chat-completions），已接入森屿「零密钥出站发包钩子桥」——仅在隔离沙箱内改写请求体与参数，脚本绝不接触 API Key 或直连外网；下方可正常调节面板配置并实时同步。
        </div>
        <div v-if="frameError && (!shortcut || manual)" class="sv-script-panel-error">{{ frameError }}</div>

        <div class="sv-script-panel-body">
          <iframe
            :key="nonce"
            ref="frameRef"
            class="sv-script-panel-frame"
            :src="frameSrc"
            sandbox="allow-scripts"
            :inert="waiting"
            :tabindex="waiting ? -1 : 0"
            referrerpolicy="no-referrer"
            :title="props.target.name"
          />
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.sv-script-panel-mask {
  z-index: 120;
}
.sv-script-panel-mask.panel-shortcut {
  padding: env(safe-area-inset-top, 0px) env(safe-area-inset-right, 0px)
           env(safe-area-inset-bottom, 0px) env(safe-area-inset-left, 0px);
  box-sizing: border-box;
}
.sv-script-panel-mask.panel-waiting {
  background: transparent;
  backdrop-filter: none;
}
.panel-viewport {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
}
.panel-viewport .sv-script-panel-body {
  background: transparent;
}
.panel-waiting .sv-script-panel-body {
  opacity: 0;
  pointer-events: none;
}
.panel-controls {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding: 2px 8px;
}
.panel-controls:has(.sv-btn, .panel-status) {
  background: var(--sv-surface);
  color: var(--sv-ink);
  padding-block: 6px;
}
.panel-controls .sv-script-panel-title,
.panel-status,
.panel-choices {
  flex: 1;
  min-width: 0;
}
.panel-choices {
  display: flex;
  gap: 6px;
  overflow-x: auto;
}
.panel-choices .sv-btn {
  white-space: nowrap;
  flex: none;
}
.switch-help {
  padding: 0 12px;
  min-height: 36px;
  border: 0;
  border-radius: 18px;
  color: var(--sv-ink);
  background: var(--sv-surface);
  font-size: 13px;
  cursor: pointer;
}
.panel-close {
  flex: none;
  width: 40px;
  height: 40px;
  border: 0;
  border-radius: 50%;
  color: var(--sv-ink);
  background: var(--sv-surface);
  cursor: pointer;
}
.panel-waiting .panel-close:not(:focus-visible) {
  animation: panel-cancel 350ms step-end;
}
@keyframes panel-cancel {
  from { opacity: 0 }
  to { opacity: 1 }
}
.sv-script-panel-modal {
  width: min(920px, 96vw);
  height: min(84dvh, 780px);
  max-width: none;
  max-height: 92dvh;
  display: flex;
  flex-direction: column;
  padding: 0;
  overflow: hidden;
}
.sv-script-panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding: var(--space-2-5) var(--space-3);
  border-bottom: var(--bw-thin) solid var(--sv-line);
}
.sv-script-panel-title-wrap {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}
.sv-script-panel-title {
  margin: 0;
  font-size: var(--text-sm);
  font-weight: 700;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.sv-script-panel-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
}
.sv-script-panel-notice {
  padding: var(--space-2) var(--space-3);
  font-size: var(--text-xs);
  line-height: 1.5;
  color: var(--sv-ink-soft);
  background: var(--sv-surface-subtle);
  border-bottom: var(--bw-thin) solid var(--sv-line);
}
.sv-script-panel-error {
  padding: var(--space-2) var(--space-3);
  font-size: var(--text-xs);
  color: var(--sv-red);
  background: var(--sv-surface-subtle);
  border-bottom: var(--bw-thin) solid var(--sv-line);
}
.sv-script-panel-body {
  flex: 1;
  min-height: 0;
  position: relative;
  background: var(--sv-surface);
}
.sv-script-panel-frame {
  display: block;
  width: 100%;
  height: 100%;
  border: 0;
  background: transparent;
}
@media (max-width: 720px) {
  .sv-script-panel-modal {
    width: 100vw;
    height: 92dvh;
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  }
}
</style>
