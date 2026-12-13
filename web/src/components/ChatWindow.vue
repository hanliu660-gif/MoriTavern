<script setup lang="ts">
// 聊天窗口:顶栏(ChatTopbar)+ 消息列表(编辑/删除,画布容器 RenderPanelHost)+ 底部输入区
import { ref, nextTick, watch, computed, onMounted, onBeforeUnmount, defineAsyncComponent } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../store';
import { hasStatusPlaceholderScript, buildMessageRenderText } from '../render';
import { installMvuGlobals } from '../mvu/host';
import { ScriptRunner, type SandboxRpcExtensions } from '../scriptRunner';
import { executeCurrentMessageScripts as scheduleCurrentMessageScripts } from '../chatMessageScriptScheduler';
import {
  enabledCardScriptsOf,
  globalScriptsOf,
  mergeEnabledCardScripts,
  presetScriptsOf,
  worldbookBoundScriptsOf,
} from '../cardScripts';
import { useVirtualMessages } from '../composables/useVirtualMessages';
import { useResourceFrames } from '../composables/useResourceFrames';
import { useTavernRuntimeHub } from '../composables/useTavernRuntimeHub';
import { characterGreetingsOf } from '../composables/resourceFrameUtils';
import { useUserPersona } from '../composables/useUserPersona';
import {
  activeScriptPanel,
  closeScriptPanel,
  enabledGlobalScripts,
  ensureGlobalScriptsLoaded,
  globalScriptsSig,
  type ScriptPanelTarget,
} from '../composables/useGlobalTavernScripts';
import { analyzeTavernScriptCapabilities } from '../utils/tavernScriptDetect';
import { useComposerDraftsStore } from '../stores/composerDrafts';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import {
  registerSandboxReloadSink,
  unregisterSandboxReloadSink,
} from '../utils/sandboxOutboundBridge';
import { showToast } from '../composables/useFeedback';
import { useChatImageGen } from '../composables/useChatImageGen';
import { useHtmlRenderDepth } from '../composables/useHtmlRenderDepth';
import { safeModeActive } from '../composables/useSafeMode';
import { createScriptBlocksRender } from '../scriptBlocksRender';
import { mergedRegexScripts } from '../utils/regexMerge';
import {
  EMPTY_RENDER_TEMPLATES,
  extractRenderTemplates,
  type CharacterRenderTemplates,
} from '../utils/renderTemplates';
import { getCharacterWorldEntries } from '../api/worldbooks';
import type { UiMessage } from '../sseReducer';
import ChatInput from './ChatInput.vue';
import ChatMessageItem from './ChatMessageItem.vue';
const DeferredHtmlBar = defineAsyncComponent(() => import('./DeferredHtmlBar.vue'));
import ChatTopbar from './ChatTopbar.vue';
import ChatEmptyStage from './ChatEmptyStage.vue';
import RenderPanelHost from './RenderPanelHost.vue';
const CardScriptButtonsBar = defineAsyncComponent(() => import('./CardScriptButtonsBar.vue'));
const ScriptPanelModal = defineAsyncComponent(() => import('./ScriptPanelModal.vue'));
const GreetingPickerModal = defineAsyncComponent(() => import('./GreetingPickerModal.vue'));
const ChatErrorBanner = defineAsyncComponent(() => import('./ChatErrorBanner.vue'));
import TitleText from './TitleText.vue';

const store = useAppStore();
const { userName } = useUserPersona();
const {
  messages, loadingHistory, generating, currentSessionId, currentCharacterId, currentCharacter, currentCharacterName,
  renderHtml, htmlRenderDepth, currentScriptHash, currentScriptAuthorized, renderScriptVersion, mvuVariables, initVarEntries, lastError,
  regexScripts, presetRegexScripts, sessions, worldBooks, promptInject, model,
} = storeToRefs(store);
const activePresetDoc = computed(() => promptInject.value?.st_preset ?? null);
const activePresetScriptSig = computed(() =>
  presetScriptsOf(activePresetDoc.value)
    .map((s) => `${s.id}:${s.enabled ? 1 : 0}:${s.content.length}`)
    .join('|'),
);
useChatImageGen(generating, currentSessionId, messages);
const depthGate = useHtmlRenderDepth(currentSessionId);
const messageDepths = computed(() => depthGate.computeDepths(messages.value));
const renderScriptHash = computed(() => `${currentScriptHash.value}:${renderScriptVersion.value}`);

/** 角色卡 [RENDER:BEFORE]/[RENDER:AFTER] 展示层 EJS 界面模板（对齐 ST-Prompt-Template） */
const renderTemplates = ref<CharacterRenderTemplates>(EMPTY_RENDER_TEMPLATES);
const mvuRev = ref(0);
watch(mvuVariables, () => {
  mvuRev.value += 1;
});

async function loadCharacterRenderTemplates(): Promise<void> {
  const id = currentCharacterId.value;
  if (!id) {
    renderTemplates.value = EMPTY_RENDER_TEMPLATES;
    return;
  }
  try {
    const live = await getCharacterWorldEntries(id);
    if (currentCharacterId.value !== id) return;
    if (live.length > 0) {
      renderTemplates.value = extractRenderTemplates(live);
      return;
    }
  } catch {
    /* 实时条目拉取失败时回退 data_raw.character_book */
  }
  try {
    const detail = await store.fetchCharacterDetail(id);
    if (currentCharacterId.value !== id) return;
    const rawEntries = (detail?.data_raw as { character_book?: { entries?: unknown } } | undefined)
      ?.character_book?.entries;
    renderTemplates.value = extractRenderTemplates(rawEntries);
  } catch {
    if (currentCharacterId.value === id) renderTemplates.value = EMPTY_RENDER_TEMPLATES;
  }
}

watch([currentCharacterId, renderScriptHash], () => {
  void loadCharacterRenderTemplates();
}, { immediate: true });

watch([currentCharacterId, () => promptInject.value?.active_preset_id ?? ''], ([cid]) => {
  void store.loadPresetRegexScripts(cid);
}, { immediate: true });

/** 会话标题放在正文页眉，不与顶栏的角色名混排。 */
const currentSessionTitle = computed(
  () => sessions.value.find((s) => s.id === currentSessionId.value)?.title || '当前会话',
);

/** 回顶/回底浮钮与智能吸底态:离底 ≤80px 自动跟滚,用户上滚自动松手 */
const showScrollButton = ref(false);
const showScrollTopButton = ref(false);
const isPinnedToBottom = ref(true);
const SCROLL_BOTTOM_THRESHOLD = 400;

function updateScrollButton(): void {
  const el = scrollArea.value;
  if (!el) {
    showScrollButton.value = false;
    showScrollTopButton.value = false;
    isPinnedToBottom.value = true;
    return;
  }
  const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
  isPinnedToBottom.value = dist <= 80;
  showScrollButton.value = dist > SCROLL_BOTTOM_THRESHOLD;
  showScrollTopButton.value = el.scrollTop > SCROLL_BOTTOM_THRESHOLD;
}

function prefersReducedMotion(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function scrollToLatest(): void {
  const el = scrollArea.value;
  if (!el) return;
  isPinnedToBottom.value = true;
  const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
  if (prefersReducedMotion() || dist > 3000) {
    el.scrollTop = el.scrollHeight;
    requestAnimationFrame(() => { if (scrollArea.value && isPinnedToBottom.value) { scrollArea.value.scrollTop = scrollArea.value.scrollHeight; updateScrollButton(); } });
  } else {
    el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
  }
  showScrollButton.value = false;
}

function scrollToTop(): void {
  const el = scrollArea.value;
  if (!el) return;
  isPinnedToBottom.value = false;
  // 虚拟列表跨百楼直达顶部并在首屏挂载后的两帧锁 0，防 scroll anchoring 顶回中途
  el.scrollTop = 0;
  showScrollTopButton.value = false;
  requestAnimationFrame(() => {
    if (!scrollArea.value) return;
    scrollArea.value.scrollTop = 0;
    requestAnimationFrame(() => { if (scrollArea.value) { scrollArea.value.scrollTop = 0; updateScrollButton(); } });
  });
}

/** 错误条「重试」锚点:最后一条**已落库**用户消息(与服务端重发校验口径一致,见 resendMessage) */
const retryTarget = computed<number | null>(() => {
  for (let i = messages.value.length - 1; i >= 0; i--) {
    const m = messages.value[i];
    if (m.role === 'user' && m.id > 0) return m.id;
  }
  return null;
});

/** 重试上一次失败的生成:重发锚点消息(成功 finish 会清掉错误条) */
function retryLastError(): void {
  if (retryTarget.value === null) return;
  void store.resendMessage(retryTarget.value);
}

/** 消息画布宿主(渲染面板折叠切换与水合的实现组件;el 为原 scrollArea 容器) */
const panelHost = ref<InstanceType<typeof RenderPanelHost> | null>(null);
const scrollArea = computed<HTMLElement | null>(() => panelHost.value?.el ?? null);
/** 脚本执行器(内部含 [InitVar] 解析缓存;角色切换/条目变化自动失效) */
const scriptRunner = new ScriptRunner();

/** 滚动容器挂载/换会话后接线「回到底部」判定;监听在卸载时显式摘除。 */
watch(scrollArea, (el, old) => {
  old?.removeEventListener('scroll', updateScrollButton);
  el?.addEventListener('scroll', updateScrollButton, { passive: true });
  updateScrollButton();
}, { flush: 'post' });

/** 当前角色正则脚本 + 全局正则库(显示层生效;合并顺序:全局在前、卡级在后,
 *  见 utils/regexMerge.ts。全局库变化会同时改 currentScriptHash 使渲染缓存失效) */
const currentScripts = computed(() =>
  mergedRegexScripts(
    regexScripts.value,
    currentCharacter.value?.regex_scripts ?? [],
    presetRegexScripts.value,
  ),
);

/** 角色卡是否含渲染 HTML 状态栏的脚本(命中 <StatusPlaceHolderImpl/> 占位符) */
const hasStatusScript = computed(() => hasStatusPlaceholderScript(currentScripts.value));

/** 消息显示文本:优先服务端宏展开后的 content_display({{char}}/{{getvar}} 等已展开),
 *  缺省回退原文。编辑消息时仍用 content(原文),避免污染存储。 */
function displayText(m: { content: string; content_display?: string }): string {
  return m.content_display ?? m.content;
}

/** 消息状态栏文本(两步生成落库 extra.status_bar;无则 null) */
function statusBar(m: { extra?: Record<string, unknown> }): string | null {
  const bar = m.extra?.status_bar;
  return typeof bar === 'string' && bar.trim() ? bar : null;
}

/** 消息渲染文本:正文 + 状态栏占位符(供渲染与脚本执行共用) */
function renderTextFor(m: { id: number; content: string; content_display?: string; extra?: Record<string, unknown> }): string {
  return buildMessageRenderText(displayText(m), statusBar(m), hasStatusScript.value);
}

const renderScriptsCached = createScriptBlocksRender({
  scriptHash: () => renderScriptHash.value,
  charName: () => currentCharacter.value?.chara_name ?? currentCharacter.value?.name ?? '',
  userName: () => userName.value,
});

type CardScriptHostModule = typeof import('../cardScriptHost');
let cardScriptHostMod: CardScriptHostModule | null = null;
let cardScriptHostPromise: Promise<CardScriptHostModule> | null = null;
function loadCardScriptHost(): Promise<CardScriptHostModule> {
  if (!cardScriptHostPromise) {
    cardScriptHostPromise = import('../cardScriptHost').then((m) => {
      cardScriptHostMod = m;
      return m;
    });
  }
  return cardScriptHostPromise;
}
function cleanupCardScriptSandboxIfLoaded(): void {
  cardScriptHostMod?.cleanupCardScriptSandbox();
}

// 消息级沙箱只读 RPC 扩展(世界书读取 / 聊天消息读取)
async function messageRpcExtensions(): Promise<SandboxRpcExtensions | undefined> {
  const id = currentCharacter.value?.id;
  if (!id) return undefined;
  const { makeCardScriptRpcExtensions } = await loadCardScriptHost();
  const book = (currentCharacter.value?.data_raw as Record<string, unknown> | undefined)
    ?.character_book as { name?: unknown } | undefined;
  const lorebookName =
    typeof book?.name === 'string' && book.name.trim() ? book.name : null;
  return makeCardScriptRpcExtensions({
    characterId: id, characterName: currentCharacter.value?.name ?? '', readUserName: () => userName.value,
    lorebookName, readMessages: () => messages.value,
  });
}

// 脚本执行:非流式 assistant 消息渲染完成后,按 scopeId 定位容器并执行脚本
async function executeCurrentMessageScripts(): Promise<void> {
  const canRun = renderHtml.value && !safeModeActive.value && currentScriptAuthorized.value;
  await scheduleCurrentMessageScripts({
    renderHtml: renderHtml.value && !safeModeActive.value,
    authorized: currentScriptAuthorized.value && !safeModeActive.value,
    scripts: currentScripts.value,
    messages: messages.value,
    characterId: currentCharacter.value?.id ?? '',
    scriptHash: currentScriptHash.value,
    initVarEntries: initVarEntries.value,
    mvuVariables: mvuVariables.value,
    charName: currentCharacter.value?.chara_name ?? currentCharacter.value?.name ?? '',
    userName: userName.value,
    rpcExtensions: canRun ? await messageRpcExtensions() : undefined,
    runtimeHub,
    isAuthorized: store.isCharacterScriptAuthorized,
    getScrollArea: () => scrollArea.value,
    afterRender: nextTick,
    renderText: renderTextFor,
    depthOf: (_m, i) => messageDepths.value[i] ?? 0,
    renderScripts: renderScriptsCached,
    runMessageScripts: (...args) => scriptRunner.runMessageScripts(...args),
  });
}

function handleCardSend(text: string): void {
  void store.sendMessage(text || '开始游戏');
}
function handleCardFill(text: string): void {
  const drafts = useComposerDraftsStore();
  drafts.setChatText(drafts.chatDraft(currentCharacterId.value, currentSessionId.value), text);
}
function handleCardSwitchGreeting(greetingIndex: number): Promise<void> {
  return store.switchGreeting(greetingIndex);
}
function handleCardContinue(): void {
  const lastAssistant = [...messages.value].reverse().find((m) => m.role === 'assistant' && m.id > 0);
  if (lastAssistant) void store.continueMessage(lastAssistant.id);
}
async function handleScriptSetChatMessages(patches: Array<Record<string, unknown>>): Promise<void> {
  const list = messages.value;
  for (const p of patches) {
    const mid = Number(p.message_id ?? p.id);
    const target = Number.isInteger(mid) && mid >= 0 && mid < list.length ? list[mid] : undefined;
    const text = typeof p.message === 'string' ? p.message : typeof p.content === 'string' ? p.content : null;
    if (target && target.id > 0 && text !== null) await store.updateMessage(target.id, text);
  }
}
async function handleScriptCreateChatMessages(items: Array<Record<string, unknown>>): Promise<void> {
  for (const it of items) {
    const text = typeof it.message === 'string' ? it.message : typeof it.content === 'string' ? it.content : '';
    if (text.trim()) await store.sendMessage(text.trim());
  }
}
async function handleScriptDeleteChatMessages(ids: number[]): Promise<void> {
  const list = messages.value;
  for (const idx of ids) {
    const target = list[idx];
    if (target && target.id > 0) await store.removeMessage(target.id);
  }
}

let slashBridgePromise: Promise<ReturnType<typeof import('../composables/useTavernSlashBridge').useTavernSlashBridge>> | null = null;
function getSlashBridge() {
  if (!slashBridgePromise) {
    slashBridgePromise = import('../composables/useTavernSlashBridge').then(({ useTavernSlashBridge }) =>
      useTavernSlashBridge({
        getSessionId: () => currentSessionId.value,
        getMessages: () => messages.value,
        getGreetings: () => characterGreetingsOf(currentCharacter.value),
        onCardSend: handleCardSend,
        onCardFill: handleCardFill,
        onSwitchGreeting: handleCardSwitchGreeting,
        onContinue: handleCardContinue,
        onEmitEvent: (name, args) => runtimeHub.broadcastLifecycleEvent(name, ...args),
        onVariablesChanged: (vars) => runtimeHub.applySlashVarUpdates(vars),
      }),
    );
  }
  return slashBridgePromise;
}

const runtimeHub = useTavernRuntimeHub({
  scrollArea,
  sessionId: currentSessionId,
  currentCharacter,
  currentCharacterId,
  userName,
  messages,
  mvuVariables,
  generating,
  worldBooks,
  activePreset: activePresetDoc,
  modelName: model,
  globalRegexScripts: regexScripts,
  presetRegexScripts,
  executeSlash: async (cmd) => (await getSlashBridge()).executeTavernSlash(cmd),
  onMvuReplace: (data) => void store.replaceMvuVariables(data),
  onRefreshMessage: () => {
    listEpoch.value += 1;
  },
});

async function buildResourceCompatScript(
  snapshot: Parameters<typeof import('../sandbox/th-runtime').buildUnifiedCompatScript>[0]['snapshot'],
  nonce: string,
): Promise<string> {
  const { buildUnifiedCompatScript } = await import('../sandbox/th-runtime');
  return buildUnifiedCompatScript({
    mode: 'resource-frame',
    channel: 'kedai-resource-frame-v1',
    nonce,
    snapshot,
  });
}

async function handlePresetChanged(): Promise<void> {
  if (typeof store.loadPromptInject === 'function') {
    await store.loadPromptInject().catch(() => {});
  }
  if (typeof store.loadPresetRegexScripts === 'function') {
    await store.loadPresetRegexScripts(currentCharacterId.value).catch(() => {});
  }
}

/** 带控制面板的已启用全局/预设酒馆脚本（在输入区上方呈现轻量一键唤出按钮） */
const panelCapableScripts = computed<ScriptPanelTarget[]>(() => {
  const out: ScriptPanelTarget[] = [];
  const seen = new Set<string>();
  const pushFrom = (list: ReturnType<typeof presetScriptsOf>, scope: 'global' | 'preset') => {
    for (const s of list) {
      if (!s.enabled || !s.content.trim() || seen.has(s.id)) continue;
      if (!analyzeTavernScriptCapabilities(s.content, s.buttons?.length ?? 0).hasPanelUi) continue;
      seen.add(s.id);
      out.push({
        id: s.id,
        name: s.name,
        content: s.content,
        buttons: s.buttons,
        scope,
      });
    }
  };
  pushFrom(enabledGlobalScripts.value, 'global');
  pushFrom(presetScriptsOf(activePresetDoc.value), 'preset');
  return out;
});

// 远程资源与整页脚本卡宿主(扫描/投递/存储同步/MVU 同步/TavernHelper RPC 桥,实现见 composable)
const frames = useResourceFrames({
  scrollArea,
  currentCharacter,
  currentCharacterId,
  sessionId: currentSessionId,
  mvuVariables,
  messages,
  userName,
  runtimeHub,
  buildCompatScript: buildResourceCompatScript,
  onMvuReplace: (data) => void store.replaceMvuVariables(data),
  onCardSend: handleCardSend,
  onCardFill: handleCardFill,
  onSwitchGreeting: handleCardSwitchGreeting,
  onUpdateMessage: (messageId, content) => store.updateMessage(messageId, content),
  onContinue: handleCardContinue,
  onSaveGlobalRegex: async (scripts) => {
    await store.saveRegexScripts(scripts);
  },
  onPresetChanged: handlePresetChanged,
});

async function hydrateRenderPanels(): Promise<void> { await panelHost.value?.hydrate(); }
function onRevealDeferred(id: number): void {
  depthGate.reveal(id);
  void nextTick(async () => { await executeCurrentMessageScripts(); await frames.hydrate(); await hydrateRenderPanels(); });
}
watch(htmlRenderDepth, () => {
  void nextTick(async () => { await executeCurrentMessageScripts(); await frames.hydrate(); await hydrateRenderPanels(); });
});

const reloadCardSandboxNow = (): void => {
  void syncCardScriptSandbox(true);
};

onMounted(async () => {
  registerSandboxReloadSink(reloadCardSandboxNow);
  installMvuGlobals();
  void store.ensureRegexScriptsLoaded();
  if (typeof store.loadPromptInject === 'function' && !promptInject.value) {
    void store.loadPromptInject().catch(() => {});
  }
  void ensureGlobalScriptsLoaded();
  window.addEventListener('message', frames.handleMessage);
  await executeCurrentMessageScripts();
  await frames.hydrate();
  await hydrateRenderPanels();
  await scrollToBottom();
  void syncCardScriptSandbox();
});

onBeforeUnmount(() => {
  unregisterSandboxReloadSink(reloadCardSandboxNow);
  window.removeEventListener('message', frames.handleMessage);
  scrollArea.value?.removeEventListener('scroll', updateScrollButton);
  scriptRunner.cleanup();
  cleanupCardScriptSandboxIfLoaded();
});

/**
 * 消息列表变更纪元:中部消息被编辑保存 / swipe 切换(经子组件 mutated 事件)时 +1。
 * O(1) 签名只跟踪尾部消息,中部内容变更借纪元显式触发脚本重跑与滚动,语义与原全量签名一致。
 */
const listEpoch = ref(0);

/** 编辑中的消息 id(单编辑语义;编辑文本由子组件本地管理,击键不触发列表重渲染) */
const editingId = ref<number | null>(null);

async function scrollToBottom(force = false): Promise<void> {
  await nextTick();
  const el = scrollArea.value;
  if (!el) return;
  if (messages.value.length === 0) {
    el.scrollTop = 0;
    showScrollButton.value = false;
    showScrollTopButton.value = false;
    isPinnedToBottom.value = true;
    return;
  }
  if (!force && !isPinnedToBottom.value) return;
  el.scrollTop = el.scrollHeight;
  showScrollButton.value = false;
  showScrollTopButton.value = el.scrollTop > SCROLL_BOTTOM_THRESHOLD;
  requestAnimationFrame(() => {
    if (scrollArea.value && (force || isPinnedToBottom.value)) {
      scrollArea.value.scrollTop = scrollArea.value.scrollHeight;
      showScrollTopButton.value = scrollArea.value.scrollTop > SCROLL_BOTTOM_THRESHOLD;
    }
  });
}

// 智能吸底:仅在贴近底部或刚发送新用户消息时跟滚;剔除 editingId/listEpoch 防编辑历史楼弹飞到底
watch(
  () => {
    const arr = messages.value;
    const last = arr[arr.length - 1];
    return [
      arr.length,
      last?.id ?? 0,
      last?.role ?? '',
      last?.streaming ? 1 : 0,
      typeof last?.extra?.swipe_id === 'number' ? last.extra.swipe_id : -1,
      last ? displayText(last) : '',
      generating.value,
    ].join('\u0001');
  },
  async () => {
    const last = messages.value[messages.value.length - 1];
    if (last?.role === 'user' && last.id < 0) isPinnedToBottom.value = true;
    await scrollToBottom();
  },
);

watch(currentSessionId, async () => {
  isPinnedToBottom.value = true;
  scriptRunner.cleanup();
  await scrollToBottom(true);
});

// 渲染后副作用:流式进行中跳过逐 token 全量脚本扫描,终态/切换后再统一执行
watch(
  () => {
    const arr = messages.value;
    const last = arr[arr.length - 1];
    return [
      arr.length,
      last?.id ?? 0,
      last?.streaming ? 1 : 0,
      last?.streaming ? '' : (last ? renderTextFor(last) : ''),
      renderHtml.value,
      currentScripts.value.length,
      renderScriptHash.value,
      renderTemplates.value.hash,
      mvuRev.value,
      currentScriptAuthorized.value,
      editingId.value ?? 0,
      listEpoch.value,
    ].join('\u0001');
  },
  async () => {
    const last = messages.value[messages.value.length - 1];
    if (last?.streaming) return;
    await nextTick();
    await Promise.allSettled([executeCurrentMessageScripts(), frames.hydrate(), hydrateRenderPanels()]);
    if (last && messages.value.length > 0) {
      const idx = messages.value.length - 1;
      if (last.role === 'user') broadcastCardEvent('user_message_rendered', idx);
      else if (last.role === 'assistant') broadcastCardEvent('character_message_rendered', idx, 'normal');
    }
  },
  { flush: 'post', immediate: true },
);

watch([currentCharacterId, renderHtml, currentScriptAuthorized], ([_cid, htmlOn, authed], [prevCid]) => {
  if (_cid !== prevCid || !htmlOn || !authed) scriptRunner.cleanup();
});

// 卡级/全局/预设脚本(tavern_helper)长驻沙箱:按 characterId:scriptHash 幂等管理生命周期
// 用户主动导入并启用的全局脚本（如双马尾/卢克）与预设脚本（如呼噜呼噜）即使当前卡未单独点「授权脚本」
// 也可在隔离沙箱运行；角色卡与世界书内嵌脚本仍严格受逐卡授权门禁（currentScriptAuthorized）控制。
async function syncCardScriptSandbox(force = false): Promise<void> {
  const id = currentCharacterId.value;
  const authorized = currentScriptAuthorized.value;
  const hash = currentScriptHash.value;
  const trustedHostScripts = mergeEnabledCardScripts(
    enabledGlobalScripts.value,
    globalScriptsOf(),
    presetScriptsOf(activePresetDoc.value),
  );
  const canRunCardScripts = Boolean(authorized && hash);
  if (!id || (!canRunCardScripts && trustedHostScripts.length === 0)) {
    cleanupCardScriptSandboxIfLoaded();
    return;
  }
  const effectiveHash = canRunCardScripts
    ? `${hash}:${globalScriptsSig.value}:${activePresetScriptSig.value}`
    : `host:${globalScriptsSig.value}:${activePresetScriptSig.value}`;
  // 会话历史仍在加载且尚无消息时延后首次启动，避免空历史先启沙箱 #1 再被强杀重建 #2 造成跨帧握手竞态
  if ((loadingHistory.value || !currentSessionId.value) && messages.value.length === 0 && !force) {
    return;
  }
  // 列表项无 data_raw(体积大):卡级脚本与主世界书名必须读详情缓存
  const detail = await store.fetchCharacterDetail(id);
  // await 期间可能已切卡/撤授权/哈希升级:以最新值为准,失效则放弃本次启动
  if (currentCharacterId.value !== id || (canRunCardScripts && (!currentScriptAuthorized.value || currentScriptHash.value !== hash))) return;
  const rawBookEntries =
    (detail?.data_raw as { character_book?: { entries?: unknown }; data?: { character_book?: { entries?: unknown } } } | undefined)?.character_book?.entries ??
    (detail?.data_raw as { data?: { character_book?: { entries?: unknown } } } | undefined)?.data?.character_book?.entries;
  const boundBookScripts = canRunCardScripts
    ? [
        ...worldbookBoundScriptsOf(rawBookEntries),
        ...worldBooks.value.flatMap((wb) => (wb.enabled !== false && wb.data_raw ? worldbookBoundScriptsOf(wb.data_raw) : [])),
      ]
    : [];
  const scripts = mergeEnabledCardScripts(
    trustedHostScripts,
    boundBookScripts,
    canRunCardScripts ? enabledCardScriptsOf(detail) : [],
  );
  if (scripts.length === 0 || !scrollArea.value) {
    cleanupCardScriptSandboxIfLoaded();
    return;
  }
  const { ensureCardScriptSandbox } = await loadCardScriptHost();
  if (currentCharacterId.value !== id || (canRunCardScripts && (!currentScriptAuthorized.value || currentScriptHash.value !== hash)) || !scrollArea.value) return;
  const book = (detail?.data_raw as Record<string, unknown> | undefined)?.character_book as
    | { name?: unknown }
    | undefined;
  await ensureCardScriptSandbox({
    characterId: id, characterName: detail?.name ?? currentCharacter.value?.name ?? '', readUserName: () => userName.value,
    scriptHash: effectiveHash,
    scripts,
    container: scrollArea.value,
    lorebookName: typeof book?.name === 'string' && book.name.trim() ? book.name : null,
    readMessages: () => messages.value,
    mvuVariables: mvuVariables.value,
    sessionId: currentSessionId.value,
    onMvuReplace: (data) => void store.replaceMvuVariables(data),
    onSetChatMessages: handleScriptSetChatMessages,
    onCreateChatMessages: handleScriptCreateChatMessages,
    onDeleteChatMessages: handleScriptDeleteChatMessages,
    onSaveGlobalRegex: async (next) => {
      await store.saveRegexScripts(next);
    },
    onPresetChanged: handlePresetChanged,
    runtimeHub,
    force,
  });
}
watch([currentCharacterId, currentScriptAuthorized, currentScriptHash, activePresetScriptSig, globalScriptsSig], (_next, prev) => {
  const scriptSourceChanged = prev !== undefined && (_next[3] !== prev[3] || _next[4] !== prev[4]);
  void syncCardScriptSandbox(scriptSourceChanged);
});

// 历史加载就绪后确保卡级脚本沙箱干净启动一次（避免空消息预启动后强杀重建）
let cardSandboxHistoryReady = false;
watch(
  () => `${currentSessionId.value ?? ''}\u0001${messages.value.length}\u0001${loadingHistory.value ? 1 : 0}`,
  () => {
    if (loadingHistory.value || !currentSessionId.value) return;
    const hasHistory = messages.value.length > 0;
    if (!hasHistory) {
      cardSandboxHistoryReady = false;
      void syncCardScriptSandbox();
      return;
    }
    if (cardSandboxHistoryReady) return;
    cardSandboxHistoryReady = true;
    void syncCardScriptSandbox(true);
  },
);

// ===== 多开场切换 =====
/** 开场选择器:null=关闭;mode='new'=新建会话时选择开场,'switch'=当前会话内重置开场 */
const greetingPickerOpen = ref(false);
const greetingPickerMode = ref<'new' | 'switch'>('new');

/** 打开开场选择器(调用方已保证 currentGreetings.length > 1) */
function openGreetingPicker(mode: 'new' | 'switch'): void {
  if (generating.value) return;
  greetingPickerMode.value = mode;
  greetingPickerOpen.value = true;
}

/** 头像来源(优先角色头像) */
const avatarUrl = computed(() => {
  const c = currentCharacter.value;
  if (!c?.avatar_path) return null;
  return `/api/avatars/${c.avatar_path.split(/[\\/]/).pop()}`;
});

// assistant 消息 HTML 渲染逻辑已迁入 ChatMessageItem(按消息 computed 缓存);
// 本组件仅保留列表编排、脚本调度与滚动行为。

/** 进入编辑态(编辑文本在 ChatMessageItem 本地维护,进入时用消息原文初始化) */
function startEdit(m: UiMessage): void {
  editingId.value = m.id;
}

/** 保存编辑:resend=true 时保存并丢弃其后所有消息重新生成;成功后推进列表纪元(触发脚本重跑) */
async function saveEdit(payload: { id: number; text: string; resend: boolean }): Promise<void> {
  if (!currentSessionId.value) return;
  try {
    if (payload.resend) {
      await store.resendMessage(payload.id, payload.text);
    } else {
      await store.updateMessage(payload.id, payload.text);
    }
  } catch (err) {
    showToast(`编辑失败：${(err as Error).message}`, 'error');
    return;
  }
  editingId.value = null;
  listEpoch.value += 1;
}

// 切换会话/角色时清空消息编辑草稿:ChatWindow 常驻挂载,若不清除,
// 旧草稿会残留到新会话并误保存到别的角色/会话(「草稿未正确削除」)。
watch(
  [currentSessionId, currentCharacterId],
  () => {
    editingId.value = null;
  },
);

// 轻量虚拟滚动(>80 条启,尾部 30 条常驻);行切换后补跑脚本与资源/面板水合
const vm = useVirtualMessages({
  messages,
  scrollArea,
  pinnedId: editingId,
  resetKey: currentSessionId,
  onRowsChanged: () => {
    void Promise.allSettled([executeCurrentMessageScripts(), frames.hydrate(), hydrateRenderPanels()]);
  },
});

type VmRowTarget = Parameters<typeof vm.bindRow>[1];
function bindRowRef(id: number, target: unknown): void {
  vm.bindRow(id, target as VmRowTarget);
}
</script>

<template>
  <section class="sv-roleplay-view flex min-h-0 min-w-0 flex-1 flex-col">
    <!-- 顶栏(含渲染引导条):会话/开场/渲染开关/JS 授权/Agent 面板/token 统计 -->
    <ChatTopbar @open-greeting-picker="openGreetingPicker" />

    <!-- 舞台:消息/空态在墨石暖白纸面上(z-index 1) -->
    <div class="sv-stage">
      <RenderPanelHost
        ref="panelHost"
        transparent
        :runtime-hub="runtimeHub"
        @fill-input="handleCardFill"
        @send-message="handleCardSend"
        @switch-greeting="handleCardSwitchGreeting"
        @mvu-replace="(data) => void store.replaceMvuVariables(data)"
      >
        <div id="chat" class="sv-chat-host">
          <ChatEmptyStage v-if="messages.length === 0 && !loadingHistory" />

        <!-- 有消息时只展示会话与条数；角色留在顶栏，模型留在输入区。 -->
        <div v-else class="sv-chat-masthead">
          <div class="sv-chat-masthead-main">
            <span class="sv-chat-masthead-kicker">角色扮演 / 当前会话</span>
            <h2 class="sv-chat-masthead-title"><TitleText :text="currentSessionTitle" /></h2>
          </div>
          <div class="sv-chat-masthead-meta">
            <span>{{ messages.length }} 条消息</span>
          </div>
        </div>

        <!-- 消息列表(渲染缓存:每条消息独立子组件,流式仅重算当前消息;
             props 未变的子组件在父重渲染时自动跳过;长会话虚拟滚动:缓冲区外渲染等高占位) -->
        <template v-for="(m, i) in messages" :key="m.id">
          <div
            v-if="!vm.isActive(m.id, i)"
            :ref="(el) => bindRowRef(m.id, el)"
            :style="vm.placeholderStyle(m)"
          ></div>
          <template v-else>
            <ChatMessageItem
              :ref="(inst) => bindRowRef(m.id, inst)"
              :m="m"
              :editing="editingId === m.id"
              :avatar-url="avatarUrl"
              :character-name="currentCharacterName"
              :render-html="renderHtml && !safeModeActive"
              :defer-heavy-html="safeModeActive || depthGate.isDeferred(m, messageDepths[i] ?? 0, renderHtml, htmlRenderDepth)"
              :scripts="currentScripts"
              :script-hash="renderScriptHash"
              :script-authorized="currentScriptAuthorized && !safeModeActive"
              :render-templates="renderTemplates"
              :mvu-rev="mvuRev"
              :depth="messageDepths[i] ?? 0"
              @start-edit="startEdit"
              @save-edit="saveEdit"
              @cancel-edit="editingId = null"
              @mutated="listEpoch += 1"
            />
            <DeferredHtmlBar v-if="depthGate.showBar(m, messageDepths[i] ?? 0, renderHtml, htmlRenderDepth, currentScripts.length)" :depth="htmlRenderDepth" @reveal="onRevealDeferred(m.id)" />
          </template>
        </template>

        <!-- 思考中占位:流式 assistant 气泡已出现时隐藏,避免出现双气泡 -->
        <div
          v-if="generating && !(messages.length && messages[messages.length - 1].role === 'assistant' && messages[messages.length - 1].streaming)"
          class="sv-msg assistant sv-chat-thinking"
        >
          <span class="sv-avatar char">
            <template v-if="avatarUrl"><img :src="avatarUrl" alt="" /></template>
            <template v-else>{{ currentCharacterName.charAt(0) }}</template>
          </span>
          <div>
            <div class="sv-msg-name">{{ currentCharacterName }}</div>
            <div class="sv-msg-bubble thinking">
              <span class="sv-thinking"><i /><i /><i /></span>
            </div>
          </div>
        </div>
        </div>
      </RenderPanelHost>

      <Transition name="sv-pop"><button v-if="showScrollTopButton && messages.length" type="button" class="sv-scroll-bottom sv-scroll-top" aria-label="回到顶部" title="回到顶部" @click="scrollToTop">
        <span aria-hidden="true">↑</span><span class="sv-scroll-label">顶部</span>
      </button></Transition>
      <Transition name="sv-pop"><button v-if="showScrollButton && messages.length" type="button" class="sv-scroll-bottom" aria-label="回到最新消息" title="回到最新消息" @click="scrollToLatest">
        <span aria-hidden="true">↓</span><span class="sv-scroll-label">最新</span>
      </button></Transition>
    </div>

    <!-- 发送/生成失败条 + 公益站/PG 报错人话智能诊断 -->
    <ChatErrorBanner
      v-if="lastError"
      :error="lastError"
      :can-retry="retryTarget !== null"
      :generating="generating"
      :has-session="Boolean(currentSessionId)"
      @retry="retryLastError()"
      @dismiss="store.dismissLastError()"
    />

    <!-- 卡级/全局脚本按钮区(C9 + Route B) & 底部输入区 -->
    <CardScriptButtonsBar
      v-if="currentScriptAuthorized || panelCapableScripts.length > 0"
      :show-card-buttons="currentScriptAuthorized"
      :panel-scripts="panelCapableScripts"
    />
    <ChatInput />

    <!-- 独立可见酒馆脚本控制面板弹窗（Route B：隔离沙箱视口运行带面板脚本） -->
    <ScriptPanelModal
      v-if="activeScriptPanel"
      :target="activeScriptPanel"
      :runtime-hub="runtimeHub"
      :build-compat-script="buildResourceCompatScript"
      :current-character="currentCharacter"
      :current-character-id="currentCharacterId"
      :session-id="currentSessionId"
      :messages="messages"
      :mvu-variables="mvuVariables"
      :user-name="userName"
      :on-mvu-replace="(data) => void store.replaceMvuVariables(data)"
      :on-card-send="handleCardSend"
      :on-card-fill="handleCardFill"
      :on-switch-greeting="handleCardSwitchGreeting"
      :on-update-message="(messageId, content) => store.updateMessage(messageId, content)"
      :on-continue="handleCardContinue"
      :on-save-global-regex="async (next) => { await store.saveRegexScripts(next); }"
      :on-preset-changed="handlePresetChanged"
      @close="closeScriptPanel"
    />

    <!-- 开场选择器(多开场角色:新建会话选择 / 会话内切换) -->
    <GreetingPickerModal v-if="greetingPickerOpen" :mode="greetingPickerMode" @close="greetingPickerOpen = false" />
  </section>
</template>

<style scoped>
/* ===== 舞台与环境层 ===== */
.sv-stage {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  overflow: hidden;
  background-color: var(--sv-paper);
  background-image:
    radial-gradient(72% 56% at 80% 10%, color-mix(in srgb, var(--sv-pink) 12%, transparent), transparent 72%),
    radial-gradient(58% 48% at 14% 92%, color-mix(in srgb, var(--sv-blue) 4%, transparent), transparent 76%);
}
.sv-stage :deep(.sv-canvas) { position: relative; z-index: 1; }
.sv-roleplay-view { --chat-avatar-size: var(--space-8); --chat-avatar-gap: var(--space-3); }
.sv-chat-thinking { gap: var(--chat-avatar-gap); }
.sv-chat-thinking > .sv-avatar { width: var(--chat-avatar-size); height: var(--chat-avatar-size); }

/* 回到顶部/底部:离顶或离底 >400px 才出现;右上角「↑ 顶部」与右下角「↓ 最新」对称 */
.sv-scroll-bottom { position: absolute; right: clamp(16px, 3vw, 32px); bottom: var(--space-4); z-index: 3; display: inline-flex; align-items: center; gap: var(--space-1-5); min-height: var(--control-h-sm); padding: 0 var(--space-3); border: var(--bw) solid var(--sv-ink); background: var(--sv-white); color: var(--sv-ink); box-shadow: var(--shadow-card); font-size: var(--text-xs); font-weight: 800; letter-spacing: 0.06em; cursor: pointer; }
.sv-scroll-top { top: var(--space-4); bottom: auto; }
.sv-scroll-bottom:hover { background: var(--sv-pink-light); box-shadow: var(--shadow-hover); }
.sv-scroll-bottom:active { box-shadow: var(--shadow-press); transform: translate(2px, 2px); }

/* 页眉与角色正文共用左侧槽位；计数留在右边，长题名可完整折行。 */
.sv-chat-masthead {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: end;
  gap: var(--space-2);
  max-width: var(--measure-chat);
  margin: 0 auto var(--space-6);
  padding-inline-start: calc(var(--chat-avatar-size) + var(--chat-avatar-gap));
  padding-block-end: var(--space-4);
  border-bottom: var(--bw-hair) solid var(--sv-line);
}
.sv-chat-masthead-kicker, .sv-chat-masthead-meta {
  color: var(--sv-ink-faint);
  font: 500 var(--text-sm)/var(--lh-ui) var(--font-reading-body);
}
.sv-chat-masthead-kicker {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: var(--text-xs);
  letter-spacing: .045em;
}
.sv-chat-masthead-kicker::before {
  content: '';
  width: var(--space-5);
  height: var(--bw-hair);
  background: var(--sv-accent);
}
.sv-chat-masthead-title {
  margin: var(--space-1-5) 0 0;
  font: 620 var(--text-2xl)/var(--lh-tight) var(--font-reading-title);
  line-break: strict;
  overflow-wrap: anywhere;
  text-wrap: balance;
}
.sv-chat-masthead-meta { white-space: nowrap; font-variant-numeric: tabular-nums; }

@media (max-width: 767px) {
  .sv-roleplay-view { --chat-avatar-size: var(--space-6); --chat-avatar-gap: var(--space-2); }
  .sv-stage :deep(.sv-canvas) { padding: var(--space-3) var(--space-3-5) var(--space-6); }
  .sv-chat-masthead { margin-bottom: var(--space-4); padding-inline-start: 0; padding-block-end: var(--space-2); }
  .sv-chat-masthead-title { font-size: var(--text-xl); }
  .sv-chat-masthead-meta { font-size: var(--text-xs); }
}
</style>
